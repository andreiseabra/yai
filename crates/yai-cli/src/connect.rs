//! `--connect <url>`: the same interfaces over a running `yai-server`.

use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::runtime::Runtime;
use yai_cli::{exec, tui};
use yai_protocol::{Health, Language};
use yai_server::client::{ConnectError, Remote};

/// The client, or the exit code and what to tell the user.
pub async fn open(url: &str, home: &Path, language: Language) -> Result<Remote, (u8, String)> {
    Remote::connect(url, home).await.map_err(|error| {
        let pt = language == Language::PtBr;
        match error {
            ConnectError::Url => (
                exec::USAGE,
                match pt {
                    true => "--connect só aceita http://127.0.0.1:<porta> (o remoto vem em breve)",
                    false => "--connect only takes http://127.0.0.1:<port> (remote comes later)",
                }
                .to_owned(),
            ),
            ConnectError::NoToken => (
                exec::UNAVAILABLE,
                match pt {
                    true => "não há token deste usuário para essa porta: o `yai serve` está rodando, com o mesmo YAI_HOME?",
                    false => "no token of this user for that port: is `yai serve` running, with the same YAI_HOME?",
                }
                .to_owned(),
            ),
            ConnectError::Untrusted => (
                exec::UNAVAILABLE,
                match pt {
                    true => "quem responde nessa porta não é o seu `yai serve`; o token não foi enviado. Rode `yai serve` de novo",
                    false => "what answers on that port is not your `yai serve`; the token was not sent. Run `yai serve` again",
                }
                .to_owned(),
            ),
            ConnectError::Unreachable(why) => (
                exec::UNAVAILABLE,
                match pt {
                    true => format!("o servidor não respondeu (`yai serve` está rodando?): {why}"),
                    false => format!("the server did not answer (is `yai serve` running?): {why}"),
                }
                .replace(char::is_control, "?"),
            ),
        }
    })
}

fn status(health: &Health) -> tui::run::Status {
    let model = health.model.as_ref();
    tui::run::Status {
        name: model.map(|m| m.name.clone()).unwrap_or_default(),
        window: model.map(|m| m.context),
        ready: model.is_some_and(|m| m.ready),
        loading: health.loading,
        failed: health.error.clone(),
    }
}

/// The status bar asks without waiting: the server's health is read on the side.
pub fn watch(runtime: &Runtime, remote: Remote) -> (Remote, impl Fn() -> tui::run::Status) {
    let seen: Arc<Mutex<Option<Health>>> = Arc::default();
    let (asking, kept) = (remote.clone(), seen.clone());
    runtime.spawn(async move {
        loop {
            let health = asking.health().await.ok();
            *kept.lock().unwrap_or_else(PoisonError::into_inner) = health;
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    });
    let read = move || {
        let health = seen.lock().unwrap_or_else(PoisonError::into_inner);
        // Not asked yet, or gone: nothing is ready.
        health.as_ref().map(status).unwrap_or_default()
    };
    (remote, read)
}
