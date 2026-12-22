//! The desktop app's Rust side. It alone talks to `yai-server`: the server
//! refuses requests from a browser, and the token stays out of the webview.

use std::path::PathBuf;

use tauri::{Manager, RunEvent, Runtime, plugin::TauriPlugin};
use tokio::sync::Mutex;
use yai_core::config::Config;
use yai_protocol::Language;
use yai_server::app::{ServerStatus, State, of_health, own_page};
use yai_server::host::{Hosted, default_home, server_beside};

/// The server, once it is up. The lock is held while it starts, so that
/// leaving waits for it.
struct Server {
    host: Mutex<Option<Result<Hosted, String>>>,
    language: Language,
}

#[tauri::command]
async fn server_status(server: tauri::State<'_, Server>) -> Result<ServerStatus, ()> {
    let language = server.language;
    let say = |state, detail| Ok(ServerStatus::new(state, language, detail));
    // Busy only while starting or leaving.
    let Ok(mut host) = server.host.try_lock() else {
        return say(State::Starting, None);
    };
    match host.as_mut() {
        None => say(State::Starting, None),
        Some(Err(error)) => say(State::Failed, Some(error.clone())),
        Some(Ok(hosted)) => match hosted.health().await {
            Ok(health) => {
                let (state, detail) = of_health(health);
                say(state, detail)
            }
            Err(why) => say(State::Lost, Some(why)),
        },
    }
}

fn stay_put<R: Runtime>() -> TauriPlugin<R> {
    tauri::plugin::Builder::new("stay-put")
        // The window shows the app's own pages only.
        .on_navigation(|_, url| {
            own_page(
                url.scheme(),
                url.host_str(),
                url.port(),
                cfg!(debug_assertions),
                cfg!(windows),
            )
        })
        .build()
}

/// The user's language and whether the server stays. Only their own file is
/// read: there is no project open yet.
fn settings(home: &std::path::Path) -> (Language, bool) {
    let env = |name: &str| std::env::var(name).ok();
    let config = Config::load(Some(home), home, env, Config::default()).unwrap_or_default();
    (
        config.language.unwrap_or(Language::PtBr),
        config.keep_server,
    )
}

pub fn run() -> tauri::Result<()> {
    let home = default_home();
    let (language, keep) = home.as_deref().map_or((Language::PtBr, false), settings);
    let app = tauri::Builder::default()
        .plugin(stay_put())
        .manage(Server {
            host: Mutex::new(None),
            language,
        })
        .invoke_handler(tauri::generate_handler![server_status])
        .setup(move |app| {
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let server = handle.state::<Server>();
                let mut host = server.host.lock().await;
                *host = Some(start(home, keep).await);
            });
            Ok(())
        })
        .build(tauri::generate_context!())?;
    app.run(|handle, event| {
        if let RunEvent::Exit = event {
            // A kill or a crash never gets here: the server then sees its pipe
            // close (`yai_server::host`).
            tauri::async_runtime::block_on(async {
                let hosted = handle.state::<Server>().host.lock().await.take();
                if let Some(Ok(hosted)) = hosted {
                    hosted.stop().await;
                }
            });
        }
    });
    Ok(())
}

async fn start(home: Option<PathBuf>, keep: bool) -> Result<Hosted, String> {
    let home = home.ok_or("there is no home directory")?;
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    Hosted::start(&server_beside(&program), &home, keep)
        .await
        .map_err(|e| e.to_string())
}
