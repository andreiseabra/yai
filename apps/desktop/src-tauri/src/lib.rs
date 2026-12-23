//! The desktop app's Rust side. It alone talks to `yai-server`: the server
//! refuses requests from a browser, and the token stays out of the webview.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::PoisonError;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;
use serde::de::DeserializeOwned;
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::webview::PageLoadEvent;
use tauri::{Manager, RunEvent, Runtime, WindowEvent, plugin::TauriPlugin};
use tokio::sync::Mutex;
use yai_core::CoreClient;
use yai_core::config::{Config, complete_onboarding, set};
use yai_protocol::*;
use yai_server::app::{
    ServerStatus, State, of_health, own_page, refusal, suggestion_settings, words,
};
use yai_server::attach::Attachments;
use yai_server::client::{Remote, TerminalMessage};
use yai_server::feed::{Feed, Latest};
use yai_server::host::{Hosted, default_home, server_beside};
use yai_server::relay::Relays;

/// The server, once it is up. The lock is held while it starts, so that
/// leaving waits for it.
struct Server {
    host: Mutex<Option<Result<Hosted, String>>>,
    /// The user's language is English: the guide can change it while running.
    english: AtomicBool,
    /// Yai's folder, for the user's own settings.
    home: Option<PathBuf>,
    /// The editor holds changes that leaving would lose.
    unsaved: AtomicBool,
    /// The question about them is on screen.
    asking: AtomicBool,
    terminals: Relays,
    /// The events of the conversation on screen.
    feed: Feed,
    /// The guess of the next prompt on its way.
    guess: Latest,
    /// The folders picked in the dialog, by the number the server gave each:
    /// the webview names a folder only by it.
    folders: std::sync::Mutex<HashMap<u32, String>>,
    /// The folder open last, to mark it among the recent ones.
    current: std::sync::Mutex<Option<u32>>,
    /// The files picked to go with the next message.
    attachments: std::sync::Arc<Attachments>,
}

#[tauri::command]
async fn server_status(server: tauri::State<'_, Server>) -> Result<ServerStatus, ()> {
    let language = server.language();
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
                let model = health.model.as_ref().map(|m| (m.name.clone(), m.context));
                let (state, detail) = of_health(health);
                let mut status = ServerStatus::new(state, language, detail);
                if let Some((name, context)) = model {
                    status.model = Some(name);
                    status.context = Some(context);
                }
                Ok(status)
            }
            Err(why) => say(State::Lost, Some(why)),
        },
    }
}

impl Server {
    fn opened(&self, workspace: u32, path: String) {
        self.folders
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(workspace, path);
        *self.current.lock().unwrap_or_else(PoisonError::into_inner) = Some(workspace);
    }

    fn current_path(&self) -> Option<String> {
        let current = *self.current.lock().unwrap_or_else(PoisonError::into_inner);
        self.folders
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&current?)
            .cloned()
    }

    fn language(&self) -> Language {
        match self.english.load(Ordering::SeqCst) {
            true => Language::En,
            false => Language::PtBr,
        }
    }
}

/// The server, after it proved again that it has the token.
async fn remote(server: &Server) -> Result<Remote, ApiError> {
    let unavailable = |message: String| ApiError {
        code: "unavailable".into(),
        message,
    };
    let mut host = server.host.lock().await;
    match host.as_mut() {
        Some(Ok(hosted)) => {
            hosted.health().await.map_err(unavailable)?;
            hosted
                .remote()
                .ok_or_else(|| unavailable("the server stopped".into()))
        }
        Some(Err(error)) => Err(unavailable(error.clone())),
        None => Err(unavailable("the server is starting".into())),
    }
}

async fn files<T: DeserializeOwned>(
    server: &Server,
    route: &str,
    body: &impl Serialize,
) -> Result<T, ApiError> {
    remote(server).await?.fs(route, body).await
}

/// The folder is chosen here, in the system's dialog: the webview cannot name one.
#[tauri::command]
async fn open_folder(
    window: tauri::Window,
    server: tauri::State<'_, Server>,
) -> Result<Option<FsOpened>, ApiError> {
    let picked = rfd::AsyncFileDialog::new()
        .set_title(words(server.language()).open_folder)
        .set_parent(&window)
        .pick_folder()
        .await;
    let Some(picked) = picked else {
        return Ok(None);
    };
    let Some(path) = picked.path().to_str().map(str::to_owned) else {
        return Err(ApiError {
            code: "bad_request".into(),
            message: "the folder's name is not Unicode".into(),
        });
    };
    let request = FsOpenRequest { path };
    let opened: FsOpened = files(&server, "open", &request).await?;
    server.opened(opened.workspace, request.path);
    Ok(Some(opened))
}

/// The files are chosen here, in the system's dialog, and read here: the
/// webview gets an id, a name and a size for each.
#[tauri::command]
async fn attach_pick(
    window: tauri::Window,
    server: tauri::State<'_, Server>,
) -> Result<AttachPicked, ApiError> {
    let picked = rfd::AsyncFileDialog::new()
        .set_title(words(server.language()).attach)
        .set_parent(&window)
        .pick_files()
        .await;
    let Some(picked) = picked else {
        return Ok(AttachPicked::default());
    };
    let paths: Vec<PathBuf> = picked.iter().map(|file| file.path().to_owned()).collect();
    // Without a server the smallest window is assumed.
    let window = match remote(&server).await {
        Ok(remote) => remote.health().await.ok().and_then(|health| health.model),
        Err(_) => None,
    };
    let window = window.map(|model| model.context);
    let store = server.attachments.clone();
    tauri::async_runtime::spawn_blocking(move || store.add(&paths, window))
        .await
        .map_err(unwritten)
}

#[tauri::command]
fn attach_remove(server: tauri::State<'_, Server>, id: String) {
    server.attachments.remove(&id);
}

/// For the activity panel: of the session, or else of the folder selected.
#[tauri::command]
async fn session_activity(
    server: tauri::State<'_, Server>,
    session: Option<String>,
) -> Result<SessionActivity, ApiError> {
    let current = *server
        .current
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let asked = ActivityRequest {
        workspace: current.filter(|_| session.is_none()),
        session,
    };
    remote(&server).await?.activity(&asked).await
}

/// Folders sessions worked in, to open one again without the dialog.
#[tauri::command]
async fn recent_workspaces(
    server: tauri::State<'_, Server>,
) -> Result<Vec<RecentWorkspace>, ApiError> {
    let mut all = remote(&server).await?.recent_workspaces().await?;
    let current = server.current_path();
    for folder in &mut all {
        folder.current = current.as_deref() == Some(folder.path.as_str());
    }
    Ok(all)
}

/// Named by id alone: the server knows which path it is, and only for the
/// folders it listed.
#[tauri::command]
async fn workspace_select(
    server: tauri::State<'_, Server>,
    id: String,
) -> Result<FsOpened, ApiError> {
    let opened = remote(&server).await?.open_recent(&id).await?;
    server.opened(opened.workspace, opened.path);
    Ok(FsOpened {
        workspace: opened.workspace,
        name: opened.name,
    })
}

#[tauri::command]
fn workspace_clear(server: tauri::State<'_, Server>) {
    *server
        .current
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = None;
}

#[tauri::command]
async fn agent_session_rename(
    server: tauri::State<'_, Server>,
    session: String,
    title: String,
) -> Result<(), ApiError> {
    let id = SessionId(session);
    remote(&server).await?.rename_session(&id, &title).await
}

#[tauri::command]
async fn agent_session_delete(
    server: tauri::State<'_, Server>,
    session: String,
) -> Result<(), ApiError> {
    let id = SessionId(session);
    remote(&server).await?.delete_session(&id).await
}

#[tauri::command]
async fn agent_session_pin(
    server: tauri::State<'_, Server>,
    session: String,
    pinned: bool,
) -> Result<(), ApiError> {
    let id = SessionId(session);
    remote(&server).await?.pin_session(&id, pinned).await
}

#[tauri::command]
async fn agent_session_archive(
    server: tauri::State<'_, Server>,
    session: String,
) -> Result<(), ApiError> {
    let id = SessionId(session);
    remote(&server).await?.archive_session(&id).await
}

#[tauri::command]
async fn agent_session_fork(
    server: tauri::State<'_, Server>,
    session: String,
) -> Result<Session, ApiError> {
    let id = SessionId(session);
    remote(&server).await?.fork_session(&id).await
}

/// The text of a message, as blocks to draw. Off the main thread: it may be long.
#[tauri::command]
async fn markdown_blocks(text: String) -> Vec<Block> {
    yai_server::markdown::blocks(&text)
}

#[tauri::command]
async fn fs_list(
    server: tauri::State<'_, Server>,
    request: FsListRequest,
) -> Result<FsListing, ApiError> {
    files(&server, "list", &request).await
}

#[tauri::command]
async fn fs_read(
    server: tauri::State<'_, Server>,
    request: FsReadRequest,
) -> Result<FsFile, ApiError> {
    files(&server, "read", &request).await
}

#[tauri::command]
async fn fs_write(
    server: tauri::State<'_, Server>,
    request: FsWriteRequest,
) -> Result<FsWritten, ApiError> {
    files(&server, "write", &request).await
}

#[tauri::command]
async fn fs_search(
    server: tauri::State<'_, Server>,
    request: FsSearchRequest,
) -> Result<FsSearchResult, ApiError> {
    files(&server, "search", &request).await
}

#[tauri::command]
async fn fs_close(
    server: tauri::State<'_, Server>,
    request: FsCloseRequest,
) -> Result<FsClosed, ApiError> {
    server
        .current
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take_if(|current| *current == request.workspace);
    files(&server, "close", &request).await
}

#[tauri::command]
fn set_unsaved(server: tauri::State<'_, Server>, unsaved: bool) {
    server.unsaved.store(unsaved, Ordering::SeqCst);
}

/// How the app opens a session: the folder is one the user picked, or none, and
/// the webview sends no rules.
fn session_opts(server: &Server, workspace: String, mode: PermissionMode) -> SessionOpts {
    SessionOpts {
        workspace,
        mode,
        language: server.language(),
        ..SessionOpts::default()
    }
}

#[tauri::command]
async fn agent_sessions(server: tauri::State<'_, Server>) -> Result<Vec<Session>, ApiError> {
    remote(&server).await?.sessions().await.map_err(refusal)
}

#[tauri::command]
async fn agent_start(
    server: tauri::State<'_, Server>,
    workspace: Option<u32>,
    mode: PermissionMode,
) -> Result<SessionId, ApiError> {
    let path = match workspace {
        None => String::new(),
        Some(workspace) => server
            .folders
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&workspace)
            .cloned()
            .ok_or_else(|| ApiError {
                code: "unknown_workspace".into(),
                message: "open the folder again".into(),
            })?,
    };
    let opts = session_opts(&server, path, mode);
    remote(&server)
        .await?
        .start_session(opts)
        .await
        .map_err(refusal)
}

/// Picks up a saved session and says what was said in it.
#[tauri::command]
async fn agent_resume(
    server: tauri::State<'_, Server>,
    session: String,
    mode: PermissionMode,
) -> Result<Vec<Message>, ApiError> {
    let remote = remote(&server).await?;
    // The folder and the language are the session's own.
    let opts = session_opts(&server, String::new(), mode);
    let id = remote
        .resume_session(SessionId(session), opts)
        .await
        .map_err(refusal)?;
    remote.history(id).await.map_err(refusal)
}

/// What the model and its tools say is not trusted: the webview only draws it.
#[tauri::command]
async fn agent_watch(
    server: tauri::State<'_, Server>,
    session: String,
    events: Channel<Event>,
) -> Result<(), ApiError> {
    let generation = server.feed.generation();
    let remote = remote(&server).await?;
    server
        .feed
        .watch(&remote, SessionId(session), generation, move |event| {
            events.send(event).is_ok()
        });
    Ok(())
}

#[tauri::command]
async fn agent_send(
    server: tauri::State<'_, Server>,
    session: String,
    text: String,
    attachments: Option<Vec<String>>,
) -> Result<SendReply, ApiError> {
    // The turn comes first.
    server.guess.cancel();
    let ids = attachments.unwrap_or_default();
    let body = SendRequest {
        text,
        attachments: server.attachments.get(&ids)?,
        queue: true,
    };
    let queued = remote(&server)
        .await?
        .send_queued(SessionId(session), body)
        .await
        .map_err(refusal)?;
    // Gone once sent; a refused message keeps them for another try.
    for id in &ids {
        server.attachments.remove(id);
    }
    Ok(SendReply { queued })
}

#[tauri::command]
async fn agent_interrupt(
    server: tauri::State<'_, Server>,
    session: String,
) -> Result<(), ApiError> {
    remote(&server)
        .await?
        .interrupt(SessionId(session))
        .await
        .map_err(refusal)
}

#[tauri::command]
async fn agent_approve(
    server: tauri::State<'_, Server>,
    session: String,
    request: String,
    decision: Decision,
) -> Result<(), ApiError> {
    remote(&server)
        .await?
        .respond_approval(SessionId(session), ApprovalId(request), decision)
        .await
        .map_err(refusal)
}

#[tauri::command]
async fn agent_answer(
    server: tauri::State<'_, Server>,
    session: String,
    question: String,
    answers: BTreeMap<String, Answer>,
) -> Result<(), ApiError> {
    remote(&server)
        .await?
        .respond_question(SessionId(session), QuestionId(question), answers)
        .await
        .map_err(refusal)
}

#[tauri::command]
async fn agent_mode(
    server: tauri::State<'_, Server>,
    session: String,
    mode: PermissionMode,
) -> Result<(), ApiError> {
    remote(&server)
        .await?
        .set_mode(SessionId(session), mode)
        .await
        .map_err(refusal)
}

/// What the box shows as ghost text, and whether Enter alone may send it.
#[derive(Serialize)]
struct Guess {
    suggestion: Option<String>,
    tab_enter: bool,
}

#[tauri::command]
async fn agent_suggest(
    server: tauri::State<'_, Server>,
    session: String,
) -> Result<Guess, ApiError> {
    let ticket = server.guess.ticket();
    let remote = remote(&server).await?;
    let id = SessionId(session);
    let sessions = remote.sessions().await.map_err(refusal)?;
    let workspace = sessions.into_iter().find(|s| s.id == id);
    let workspace = workspace.map(|s| s.workspace).unwrap_or_default();
    let settings = suggestion_settings(server.home.as_deref(), &workspace, |name| {
        std::env::var(name).ok()
    });
    let mut guess = Guess {
        suggestion: None,
        tab_enter: settings.tab_enter,
    };
    if settings.enabled != Some(false) {
        let max_tokens = settings.max_tokens.unwrap_or(24);
        // Asked for in so many words, it runs even on a small machine.
        let forced = settings.enabled == Some(true);
        let work = async move { remote.suggest(id, max_tokens, forced).await };
        // A guess that failed, or was given up on, is just none.
        let answer = server.guess.run(ticket, work).await;
        guess.suggestion = answer.and_then(Result::ok).flatten();
    }
    Ok(guess)
}

#[tauri::command]
fn agent_suggest_cancel(server: tauri::State<'_, Server>) {
    server.guess.cancel();
}

#[tauri::command]
async fn agent_context(
    server: tauri::State<'_, Server>,
    session: String,
) -> Result<ContextUse, ApiError> {
    remote(&server)
        .await?
        .context_use(SessionId(session))
        .await
        .map_err(refusal)
}

// Skills, agents, MCP servers and hooks. A folder is named by the number the
// server gave it; the source of a skill comes from the system's dialog only.

async fn ext<T: DeserializeOwned>(
    server: &Server,
    route: &str,
    body: &impl Serialize,
) -> Result<T, ApiError> {
    remote(server).await?.ext(route, body).await
}

#[tauri::command]
async fn ext_overview(
    server: tauri::State<'_, Server>,
    workspace: Option<u32>,
) -> Result<ExtOverview, ApiError> {
    ext(&server, "", &ExtRequest { workspace }).await
}

/// Picks a folder or a `.zip` and puts its skills aside to be reviewed.
#[tauri::command]
async fn skill_pick(
    window: tauri::Window,
    server: tauri::State<'_, Server>,
    zip: bool,
) -> Result<Option<SkillStaged>, ApiError> {
    let dialog = rfd::AsyncFileDialog::new()
        .set_title(words(server.language()).choose_skill)
        .set_parent(&window);
    let picked = match zip {
        true => dialog.add_filter("zip", &["zip"]).pick_file().await,
        false => dialog.pick_folder().await,
    };
    let Some(picked) = picked else {
        return Ok(None);
    };
    let Some(path) = picked.path().to_str().map(str::to_owned) else {
        return Err(ApiError {
            code: "bad_request".into(),
            message: "the name is not Unicode".into(),
        });
    };
    ext(&server, "skills/stage", &SkillStageRequest { path })
        .await
        .map(Some)
}

#[tauri::command]
async fn skill_install(
    server: tauri::State<'_, Server>,
    stage: u32,
    unseen: bool,
) -> Result<SkillInstalled, ApiError> {
    ext(&server, "skills/install", &SkillInstall { stage, unseen }).await
}

#[tauri::command]
async fn skill_discard(server: tauri::State<'_, Server>, stage: u32) -> Result<ExtDone, ApiError> {
    ext(&server, "skills/discard", &SkillStageRef { stage }).await
}

#[tauri::command]
async fn skill_remove(server: tauri::State<'_, Server>, name: String) -> Result<ExtDone, ApiError> {
    ext(&server, "skills/remove", &ExtName { name }).await
}

#[tauri::command]
async fn mcp_remove(server: tauri::State<'_, Server>, name: String) -> Result<ExtDone, ApiError> {
    ext(&server, "mcp/remove", &ExtName { name }).await
}

#[tauri::command]
async fn ext_accept(
    server: tauri::State<'_, Server>,
    workspace: u32,
    id: String,
) -> Result<ExtDone, ApiError> {
    ext(&server, "accept", &ExtAccept { workspace, id }).await
}

// Models are named by id alone: the server takes no path and no address.

#[tauri::command]
async fn models_overview(server: tauri::State<'_, Server>) -> Result<ModelsOverview, ApiError> {
    remote(&server).await?.models().await
}

#[tauri::command]
async fn models_pull(
    server: tauri::State<'_, Server>,
    id: String,
) -> Result<ModelsOverview, ApiError> {
    remote(&server).await?.model("pull", id).await
}

#[tauri::command]
async fn models_cancel(server: tauri::State<'_, Server>) -> Result<ModelsOverview, ApiError> {
    remote(&server).await?.cancel_download().await
}

#[tauri::command]
async fn models_use(
    server: tauri::State<'_, Server>,
    id: String,
) -> Result<ModelsOverview, ApiError> {
    remote(&server).await?.model("use", id).await
}

#[tauri::command]
async fn models_bench(
    server: tauri::State<'_, Server>,
    id: String,
) -> Result<ModelsOverview, ApiError> {
    remote(&server).await?.model("bench", id).await
}

#[tauri::command]
async fn audit_list(
    server: tauri::State<'_, Server>,
    query: AuditQuery,
) -> Result<Vec<AuditEntry>, ApiError> {
    remote(&server).await?.audit(&query).await
}

#[tauri::command]
async fn audit_undo(server: tauri::State<'_, Server>, id: i64) -> Result<AuditRestored, ApiError> {
    remote(&server).await?.audit_undo(id).await
}

#[tauri::command]
async fn runtime_install(server: tauri::State<'_, Server>) -> Result<ModelsOverview, ApiError> {
    remote(&server).await?.install_runtime().await
}

/// The first-run guide and the language are the user's own settings file: no
/// server is needed, and the webview names no file.
fn home(server: &Server) -> Result<&std::path::Path, ApiError> {
    server.home.as_deref().ok_or_else(|| ApiError {
        code: "unavailable".into(),
        message: "there is no home directory".into(),
    })
}

fn unwritten(error: impl std::fmt::Display) -> ApiError {
    ApiError {
        code: "failed".into(),
        message: error.to_string(),
    }
}

#[tauri::command]
fn onboarding_done(server: tauri::State<'_, Server>) -> Result<bool, ApiError> {
    let home = home(&server)?;
    let config = Config::load(Some(home), home, |_| None, Config::default()).map_err(unwritten)?;
    Ok(config.onboarded)
}

#[tauri::command]
fn onboarding_finish(server: tauri::State<'_, Server>) -> Result<(), ApiError> {
    complete_onboarding(home(&server)?).map_err(unwritten)
}

#[tauri::command]
fn set_language(server: tauri::State<'_, Server>, language: Language) -> Result<(), ApiError> {
    let path = home(&server)?.join("config.toml");
    let value = match language {
        Language::PtBr => "pt-BR",
        Language::En => "en",
    };
    set(None, &path, "language", value, false).map_err(unwritten)?;
    server
        .english
        .store(language == Language::En, Ordering::SeqCst);
    Ok(())
}

/// The user's shell, in a folder they picked. Its output goes to `events` as
/// bytes, and `{"exit": code}` when it ends. What it prints is not trusted: the
/// webview only draws it.
#[tauri::command]
async fn terminal_open(
    server: tauri::State<'_, Server>,
    workspace: u32,
    cols: u16,
    rows: u16,
    events: Channel<InvokeResponseBody>,
) -> Result<u32, ApiError> {
    let remote = remote(&server).await?;
    server
        .terminals
        .open(&remote, workspace, cols, rows, move |message| {
            let body = match message {
                TerminalMessage::Output(bytes) => InvokeResponseBody::Raw(bytes),
                TerminalMessage::Exit(code) => {
                    InvokeResponseBody::Json(format!("{{\"exit\":{code}}}"))
                }
            };
            events.send(body).is_ok()
        })
        .await
}

// Not `async`: what is typed must arrive in the order it was typed.
#[tauri::command]
fn terminal_write(server: tauri::State<'_, Server>, terminal: u32, data: String) {
    server.terminals.write(terminal, data.into_bytes());
}

#[tauri::command]
fn terminal_resize(server: tauri::State<'_, Server>, terminal: u32, cols: u16, rows: u16) {
    server.terminals.resize(terminal, cols, rows);
}

#[tauri::command]
fn terminal_ack(server: tauri::State<'_, Server>, terminal: u32, bytes: u32) {
    server
        .terminals
        .ack(terminal, usize::try_from(bytes).unwrap_or(usize::MAX));
}

#[tauri::command]
fn terminal_close(server: tauri::State<'_, Server>, terminal: u32) {
    server.terminals.close(terminal);
}

/// Asks before a window with unsaved changes goes.
fn ask_before_closing<R: Runtime>(window: &tauri::Window<R>, event: &WindowEvent) {
    let WindowEvent::CloseRequested { api, .. } = event else {
        return;
    };
    let server = window.state::<Server>();
    if !server.unsaved.load(Ordering::SeqCst) {
        return;
    }
    api.prevent_close();
    if server.asking.swap(true, Ordering::SeqCst) {
        return;
    }
    let words = words(server.language());
    let dialog = rfd::AsyncMessageDialog::new()
        .set_title("Yai")
        .set_description(words.unsaved)
        .set_level(rfd::MessageLevel::Warning)
        .set_buttons(rfd::MessageButtons::OkCancelCustom(
            words.discard.into(),
            words.cancel.into(),
        ))
        .set_parent(window);
    let window = window.clone();
    tauri::async_runtime::spawn(async move {
        let answer = dialog.show().await;
        let server = window.state::<Server>();
        server.asking.store(false, Ordering::SeqCst);
        let discard = match answer {
            rfd::MessageDialogResult::Custom(chosen) => chosen == words.discard,
            answer => answer == rfd::MessageDialogResult::Ok,
        };
        if discard {
            server.unsaved.store(false, Ordering::SeqCst);
            if let Err(error) = window.destroy() {
                eprintln!("could not close the window: {error}");
            }
        }
    });
}

/// The system's Quit ends the process without asking the window: ours closes the
/// window, which asks. (Quitting from the Dock still does not ask.)
#[cfg(target_os = "macos")]
fn quit_through_the_window(app: &tauri::App, language: Language) -> tauri::Result<()> {
    use tauri::menu::{Menu, MenuItem, MenuItemKind};
    const QUIT: &str = "quit-asking";
    let menu = Menu::default(app.handle())?;
    if let Some(MenuItemKind::Submenu(first)) = menu.items()?.first() {
        // The last one is the system's Quit.
        if let Some(last) = first.items()?.len().checked_sub(1) {
            first.remove_at(last)?;
        }
        let quit = words(language).quit;
        first.append(&MenuItem::with_id(app, QUIT, quit, true, Some("Cmd+Q"))?)?;
    }
    app.set_menu(menu)?;
    app.on_menu_event(|app, event| {
        if event.id() == QUIT {
            match app.get_webview_window("main") {
                Some(window) => {
                    if let Err(error) = window.close() {
                        eprintln!("could not close the window: {error}");
                    }
                }
                None => app.exit(0),
            }
        }
    });
    Ok(())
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
            english: AtomicBool::new(language == Language::En),
            home: home.clone(),
            unsaved: AtomicBool::new(false),
            asking: AtomicBool::new(false),
            terminals: Relays::default(),
            feed: Feed::default(),
            guess: Latest::default(),
            folders: std::sync::Mutex::default(),
            current: std::sync::Mutex::default(),
            attachments: std::sync::Arc::default(),
        })
        // A page loaded again has lost its terminals.
        .on_page_load(|webview, payload| {
            if payload.event() == PageLoadEvent::Started {
                let server = webview.state::<Server>();
                server.terminals.close_all();
                server.feed.close();
                server.guess.cancel();
                server.attachments.clear();
            }
        })
        .on_window_event(ask_before_closing)
        .invoke_handler(tauri::generate_handler![
            server_status,
            open_folder,
            fs_list,
            fs_read,
            fs_write,
            fs_search,
            fs_close,
            set_unsaved,
            terminal_open,
            terminal_write,
            terminal_resize,
            terminal_ack,
            terminal_close,
            agent_sessions,
            agent_start,
            agent_resume,
            agent_watch,
            agent_send,
            agent_interrupt,
            agent_approve,
            agent_answer,
            agent_mode,
            agent_context,
            agent_suggest,
            agent_suggest_cancel,
            models_overview,
            models_pull,
            models_cancel,
            models_use,
            models_bench,
            audit_list,
            audit_undo,
            ext_overview,
            skill_pick,
            skill_install,
            skill_discard,
            skill_remove,
            mcp_remove,
            ext_accept,
            runtime_install,
            onboarding_done,
            onboarding_finish,
            set_language,
            agent_session_rename,
            agent_session_delete,
            agent_session_pin,
            agent_session_archive,
            agent_session_fork,
            recent_workspaces,
            workspace_select,
            workspace_clear,
            markdown_blocks,
            attach_pick,
            attach_remove,
            session_activity,
        ])
        .setup(move |app| {
            #[cfg(target_os = "macos")]
            quit_through_the_window(app, language)?;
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
            handle.state::<Server>().terminals.close_all();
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
