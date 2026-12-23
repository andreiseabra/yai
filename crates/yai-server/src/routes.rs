//! The routes under `/api`: one for each method of `CoreClient`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use axum::extract::rejection::JsonRejection;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{DefaultBodyLimit, FromRequest, Path, RawQuery, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use futures_util::StreamExt;
use futures_util::stream::BoxStream;
use sha2::{Digest, Sha256};
use yai_core::audit::{self, AuditError, Filter};
use yai_core::{Attachment, Core, CoreClient, CoreError, InProcess, SessionError, Task};
use yai_protocol::*;
use yai_runtime::profiles::Catalog;
use yai_tools::{FileError, Folder, Terminals};

use crate::models::{ModelSource, Refused};
use crate::terminal;
use crate::token::{Token, well_formed};

/// The one route without the token: it is how a client learns whether it may
/// show it.
const HANDSHAKE: &str = "/api/handshake";
/// Enough for any command, note or set of rules.
const BODY: usize = 256 * 1024;
/// A message may carry the 10 MB of standard input, escaped.
const MESSAGE_BODY: usize = 24 * 1024 * 1024;
/// A file of the editor's largest size, escaped.
const FILE_BODY: usize = 32 * 1024 * 1024;
/// Folders kept open at once; opening one more forgets the oldest.
const OPEN_FOLDERS: usize = 8;
/// Clients only listen on the event stream.
const FROM_CLIENT: usize = 4 * 1024;
/// Actions of the audit log in one answer.
const AUDIT_LIMIT: u32 = 500;

pub(crate) struct App {
    core: Core,
    client: InProcess,
    token: Token,
    port: u16,
    hosts: [String; 2],
    /// Replaced by their short names in what goes to clients.
    folders: Vec<(PathBuf, &'static str)>,
    requests: AtomicU64,
    terminals: Arc<Terminals>,
    /// Folders open in the editor, the oldest first.
    opened: Mutex<Opened>,
    /// Yai's own folder.
    pub(crate) home: PathBuf,
    /// Event streams open for each session.
    watching: Mutex<HashMap<SessionId, usize>>,
    models: crate::models::Models,
    /// Skills put aside, waiting for a yes.
    pub(crate) staged: Mutex<crate::ext::Staging>,
}

pub(crate) type Shared = Arc<App>;

#[derive(Default)]
struct Opened {
    last: u32,
    folders: Vec<(u32, Arc<Folder>)>,
}

#[allow(clippy::too_many_arguments)] // Each is one thing the routes hold.
pub(crate) fn router(
    core: Core,
    terminals: Arc<Terminals>,
    token: Token,
    port: u16,
    folders: Vec<(PathBuf, &'static str)>,
    home: PathBuf,
    stop: Option<Arc<tokio::sync::Notify>>,
    models: ModelSource,
) -> Router {
    let app = Arc::new(App {
        client: InProcess(core.clone()),
        core,
        token,
        port,
        hosts: [format!("127.0.0.1:{port}"), format!("localhost:{port}")],
        folders,
        requests: AtomicU64::new(0),
        terminals,
        opened: Mutex::default(),
        home,
        watching: Mutex::default(),
        models: crate::models::Models::new(models),
        staged: Mutex::default(),
    });
    let fs = Router::new()
        .route("/open", post(fs_open))
        .route("/list", post(fs_list))
        .route("/read", post(fs_read))
        .route(
            "/write",
            post(fs_write).layer(DefaultBodyLimit::max(FILE_BODY)),
        )
        .route("/search", post(fs_search))
        .route("/close", post(fs_close));
    let session = Router::new()
        .route("/resume", post(resume))
        .route(
            "/messages",
            post(send).layer(DefaultBodyLimit::max(MESSAGE_BODY)),
        )
        .route("/events", get(events))
        .route("/approvals", post(respond_approval))
        .route("/questions", post(respond_question))
        .route("/mode", put(set_mode))
        .route("/suggest", post(suggest))
        .route("/compact", post(compact))
        .route("/context", get(context_use))
        .route("/files", get(files))
        .route("/shell", post(shell))
        .route("/memory", get(memory).post(remember))
        .route("/agents", get(agents))
        .route("/mcp", get(mcp))
        .route("/turns", get(turns))
        .route("/history", get(history))
        .route("/rewind", post(rewind))
        .route("/interrupt", post(interrupt))
        .route("/", delete(delete_session))
        .route("/rename", post(rename_session))
        .route("/pin", put(pin_session))
        .route("/archive", post(archive_session))
        .route("/fork", post(fork_session));
    let routes = Router::new()
        .route(HANDSHAKE, get(handshake))
        .route("/api/health", get(health))
        .route("/api/sessions", get(sessions).post(start))
        .nest("/api/sessions/{id}", session)
        .nest("/api/fs", fs)
        .route("/api/workspaces", get(recent_workspaces))
        .route("/api/workspaces/open", post(open_recent))
        .merge(crate::ext::routes())
        .route("/api/models", get(list_models))
        .route("/api/models/pull", post(pull_model))
        .route("/api/models/cancel", post(cancel_download))
        .route("/api/models/use", post(use_model))
        .route("/api/models/bench", post(bench_model))
        .route("/api/runtime/install", post(install_runtime))
        .route("/api/activity", post(activity))
        .route("/api/audit", post(audit_list))
        .route("/api/audit/undo", post(audit_undo))
        .route("/api/terminal", get(open_terminal));
    // Only a server left in the background can be ended from outside.
    let routes = match stop {
        Some(stop) => routes.route(
            "/api/shutdown",
            post(move || async move {
                // Kept until the server looks, if it is not looking yet.
                stop.notify_one();
                StatusCode::NO_CONTENT
            }),
        ),
        None => routes,
    };
    routes
        .fallback(|| async { refuse(StatusCode::NOT_FOUND, "not_found", "no such route") })
        .method_not_allowed_fallback(|| async {
            refuse(
                StatusCode::METHOD_NOT_ALLOWED,
                "method_not_allowed",
                "this route does not take this method",
            )
        })
        .layer(DefaultBodyLimit::max(BODY))
        // Outermost: the fallbacks are behind it too.
        .layer(middleware::from_fn_with_state(app.clone(), guard))
        .with_state(app)
}

pub(crate) fn refuse(status: StatusCode, code: &str, message: impl Into<String>) -> Response {
    let body = ApiError {
        code: code.into(),
        message: message.into(),
    };
    (status, Json(body)).into_response()
}

/// Why a request may not be answered at all.
fn refused(app: &App, request: &Request) -> Option<Response> {
    let headers: &HeaderMap = request.headers();
    // Only browsers send it, and no page is a client of this server.
    if headers.contains_key(header::ORIGIN) {
        return Some(refuse(
            StatusCode::FORBIDDEN,
            "forbidden",
            "requests from web pages are not accepted",
        ));
    }
    // A name that was made to resolve here (DNS rebinding) is not ours.
    let ours = |host: &[u8]| {
        app.hosts
            .iter()
            .any(|h| h.as_bytes().eq_ignore_ascii_case(host))
    };
    let mut hosts = headers.get_all(header::HOST).iter();
    let one = hosts.next().is_some_and(|host| ours(host.as_bytes())) && hosts.next().is_none();
    let target = request.uri().authority();
    if !one || target.is_some_and(|a| !ours(a.as_str().as_bytes())) {
        return Some(refuse(
            StatusCode::FORBIDDEN,
            "forbidden",
            "this is not the address of this server",
        ));
    }
    if request.method() == Method::GET && request.uri().path() == HANDSHAKE {
        return None;
    }
    let shown = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.as_bytes().strip_prefix(b"Bearer "));
    if !shown.is_some_and(|given| app.token.matches(given)) {
        return Some(refuse(
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            "a valid session token is required",
        ));
    }
    None
}

async fn guard(State(app): State<Shared>, request: Request, next: Next) -> Response {
    let id = app.requests.fetch_add(1, Ordering::Relaxed) + 1;
    let started = Instant::now();
    let method = request.method().clone();
    // The path alone: never headers, bodies or what follows `?`.
    let path = request.uri().path().to_owned();
    let mut response = match refused(&app, &request) {
        Some(response) => response,
        None => next.run(request).await,
    };
    let status = response.status().as_u16();
    let ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    tracing::info!(request = id, %method, ?path, status, ms, "request");
    response
        .headers_mut()
        .insert("x-request-id", HeaderValue::from(id));
    response
}

/// A JSON body, refused in the same shape as every other error.
pub(crate) struct Body<T>(pub(crate) T);

impl<S, T> FromRequest<S> for Body<T>
where
    S: Send + Sync,
    Json<T>: FromRequest<S, Rejection = JsonRejection>,
{
    type Rejection = Response;

    async fn from_request(request: Request, state: &S) -> Result<Self, Self::Rejection> {
        match Json::<T>::from_request(request, state).await {
            Ok(Json(value)) => Ok(Self(value)),
            Err(rejection) if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE => Err(refuse(
                StatusCode::PAYLOAD_TOO_LARGE,
                "too_large",
                "the request is too large",
            )),
            Err(_) => Err(refuse(
                StatusCode::BAD_REQUEST,
                "bad_request",
                "the body is not the expected JSON",
            )),
        }
    }
}

impl App {
    pub(crate) fn redact(&self, text: &str) -> String {
        self.folders
            .iter()
            .fold(text.to_owned(), |text, (folder, name)| {
                text.replace(&*folder.to_string_lossy(), name)
            })
    }

    /// The answer to a failed call. The codes are the client's contract.
    fn failed(&self, error: CoreError) -> Response {
        use StatusCode as S;
        let (status, code, message) = match &error {
            CoreError::ModelLoading => (S::SERVICE_UNAVAILABLE, "model_loading", error.to_string()),
            CoreError::TooLarge { .. } | CoreError::Attachments(_) => (
                S::PAYLOAD_TOO_LARGE,
                "attachments_too_large",
                error.to_string(),
            ),
            CoreError::UnknownSession | CoreError::Session(SessionError::Unknown) => {
                (S::NOT_FOUND, "unknown_session", error.to_string())
            }
            CoreError::Busy => (S::CONFLICT, "busy", error.to_string()),
            CoreError::Session(SessionError::InUse) => (S::CONFLICT, "in_use", error.to_string()),
            CoreError::NoSuchApproval => (S::NOT_FOUND, "no_such_approval", error.to_string()),
            CoreError::NoSuchQuestion => (S::NOT_FOUND, "no_such_question", error.to_string()),
            CoreError::InvalidAnswer(why) => {
                (S::UNPROCESSABLE_ENTITY, "invalid_answer", why.clone())
            }
            CoreError::FullAccessDisabled => {
                (S::FORBIDDEN, "full_access_disabled", error.to_string())
            }
            CoreError::Rule(why) => (S::UNPROCESSABLE_ENTITY, "invalid_rule", why.clone()),
            CoreError::Project(why) => (S::UNPROCESSABLE_ENTITY, "project", self.redact(why)),
            CoreError::Turn(why) => (S::BAD_GATEWAY, "turn", self.redact(why)),
            CoreError::NoModel { .. } | CoreError::NoServer | CoreError::NotSwitchable => (
                S::SERVICE_UNAVAILABLE,
                "unavailable",
                self.redact(&error.to_string()),
            ),
            // These carry paths and internals: the log has them.
            CoreError::Session(_)
            | CoreError::Remote(_)
            | CoreError::Hardware(_)
            | CoreError::Catalog(_)
            | CoreError::Store(_)
            | CoreError::Server(_) => {
                tracing::error!(%error, "request failed");
                (
                    S::INTERNAL_SERVER_ERROR,
                    "internal",
                    "the server failed; see its log".to_owned(),
                )
            }
        };
        refuse(status, code, message)
    }

    fn reply<T>(
        &self,
        outcome: Result<T, CoreError>,
        done: impl FnOnce(T) -> Response,
    ) -> Response {
        match outcome {
            Ok(value) => done(value),
            Err(error) => self.failed(error),
        }
    }

    fn done(&self, outcome: Result<(), CoreError>) -> Response {
        self.reply(outcome, |()| StatusCode::NO_CONTENT.into_response())
    }

    fn text(&self, outcome: Result<String, CoreError>) -> Response {
        self.reply(outcome, |text| Json(TextBody { text }).into_response())
    }

    fn session(&self, outcome: Result<SessionId, CoreError>) -> Response {
        self.reply(outcome, |id| Json(SessionRef { id }).into_response())
    }
}

async fn handshake(State(app): State<Shared>, RawQuery(query): RawQuery) -> Response {
    let nonce = query.as_deref().and_then(|q| q.strip_prefix("nonce="));
    let proof = nonce
        .filter(|nonce| well_formed(nonce))
        .and_then(|nonce| app.token.proof(app.port, nonce));
    match proof {
        Some(proof) => Json(HandshakeResponse { proof }).into_response(),
        None => refuse(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "a nonce is required",
        ),
    }
}

async fn health(State(app): State<Shared>) -> Json<Health> {
    let model = app.core.model().map(|model| ModelStatus {
        ready: model.url().is_some(),
        context: model.context,
        id: model.id.clone(),
        // The name users see (`docs/plano/18-nomes-dos-modelos.md`).
        name: Catalog::builtin()
            .ok()
            .and_then(|catalog| catalog.model(&model.id).map(|m| m.display_name.clone()))
            .unwrap_or_else(|| model.id.clone()),
    });
    let error = app.core.load_error().map(|error| app.redact(&error));
    Json(Health {
        version: env!("CARGO_PKG_VERSION").into(),
        loading: model.is_none() && error.is_none(),
        model,
        error,
    })
}

async fn sessions(State(app): State<Shared>) -> Response {
    app.reply(app.client.sessions().await, |all| Json(all).into_response())
}

async fn start(State(app): State<Shared>, Body(opts): Body<SessionOpts>) -> Response {
    app.session(app.client.start_session(opts).await)
}

async fn resume(
    State(app): State<Shared>,
    Path(id): Path<String>,
    Body(opts): Body<SessionOpts>,
) -> Response {
    app.session(app.client.resume_session(SessionId(id), opts).await)
}

async fn send(
    State(app): State<Shared>,
    Path(id): Path<String>,
    Body(body): Body<SendRequest>,
) -> Response {
    let id = SessionId(id);
    let input = UserInput { text: body.text };
    let files: Vec<Attachment> = body
        .attachments
        .into_iter()
        .map(|file| Attachment::Upload {
            name: file.name,
            body: file.body,
        })
        .collect();
    if body.queue {
        let sent = match app.core.connect_mcp(&id).await {
            Ok(()) => app.core.send_or_queue(id, input, &files),
            Err(error) => Err(error),
        };
        return app.reply(sent, |queued| {
            (StatusCode::ACCEPTED, Json(SendReply { queued })).into_response()
        });
    }
    let sent = match files.is_empty() {
        true => app.client.send(id, input).await,
        false => match app.core.connect_mcp(&id).await {
            Ok(()) => app.core.send_attached(id, input, &files),
            Err(error) => Err(error),
        },
    };
    app.reply(sent, |()| StatusCode::ACCEPTED.into_response())
}

async fn activity(State(app): State<Shared>, Body(body): Body<ActivityRequest>) -> Response {
    let selected = match (&body.session, body.workspace) {
        (None, Some(workspace)) => match app.folder(workspace) {
            Some(folder) => Some(folder.root().to_owned()),
            None => return unknown_workspace(),
        },
        _ => None,
    };
    let core = app.core.clone();
    let session = body.session.map(SessionId);
    // It reads files and databases.
    let found =
        tokio::task::spawn_blocking(move || core.activity(session.as_ref(), selected.as_deref()));
    match found.await {
        Ok(found) => app.reply(found, |activity| Json(activity).into_response()),
        Err(error) => {
            tracing::error!(%error, "activity request failed");
            refuse(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                "the server failed; see its log",
            )
        }
    }
}

/// One open event stream. The last one to go stops what nobody can see.
struct Watching {
    app: Shared,
    id: SessionId,
}

impl Watching {
    fn new(app: Shared, id: SessionId) -> Self {
        *app.watching
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(id.clone())
            .or_default() += 1;
        Self { app, id }
    }
}

impl Drop for Watching {
    fn drop(&mut self) {
        let mut watching = self
            .app
            .watching
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let Some(count) = watching.get_mut(&self.id) else {
            return;
        };
        *count -= 1;
        if *count == 0 {
            watching.remove(&self.id);
            // Under the lock, so that a new watcher comes after.
            self.app.core.abandon(&self.id);
        }
    }
}

async fn events(
    State(app): State<Shared>,
    Path(id): Path<String>,
    upgrade: WebSocketUpgrade,
) -> Response {
    let id = SessionId(id);
    // Subscribed before the client hears that the stream is open.
    let watching = Watching::new(app.clone(), id.clone());
    let events = app.client.events(id);
    upgrade
        .max_message_size(FROM_CLIENT)
        .max_frame_size(FROM_CLIENT)
        .on_upgrade(move |socket| stream(socket, events, watching))
}

async fn stream(mut socket: WebSocket, mut events: BoxStream<'static, Event>, watching: Watching) {
    loop {
        tokio::select! {
            event = events.next() => {
                let Some(mut event) = event else { break };
                if let Event::Error { message, .. } = &mut event {
                    *message = watching.app.redact(message);
                }
                let Ok(text) = serde_json::to_string(&event) else { continue };
                if socket.send(Message::Text(text.into())).await.is_err() {
                    return;
                }
            }
            received = socket.recv() => match received {
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => return,
                Some(Ok(_)) => {}
            }
        }
    }
    // Nothing more will come: close properly, which tells it from a lost server.
    let _ = socket.send(Message::Close(None)).await;
}

async fn respond_approval(
    State(app): State<Shared>,
    Path(id): Path<String>,
    Body(body): Body<ApprovalResponse>,
) -> Response {
    let outcome = app
        .client
        .respond_approval(SessionId(id), body.request_id, body.decision)
        .await;
    app.done(outcome)
}

async fn respond_question(
    State(app): State<Shared>,
    Path(id): Path<String>,
    Body(body): Body<QuestionResponse>,
) -> Response {
    let outcome = app
        .client
        .respond_question(SessionId(id), body.question_id, body.answers)
        .await;
    app.done(outcome)
}

async fn set_mode(
    State(app): State<Shared>,
    Path(id): Path<String>,
    Body(body): Body<SetModeRequest>,
) -> Response {
    app.done(app.client.set_mode(SessionId(id), body.mode).await)
}

// Suggestions, compaction and commands stop when the client hangs up: the
// server then drops the handler, and with it the work.

async fn suggest(
    State(app): State<Shared>,
    Path(id): Path<String>,
    Body(body): Body<SuggestRequest>,
) -> Response {
    let outcome = app
        .client
        .suggest(SessionId(id), body.max_tokens, body.forced)
        .await;
    app.reply(outcome, |suggestion| {
        Json(SuggestResponse { suggestion }).into_response()
    })
}

async fn compact(State(app): State<Shared>, Path(id): Path<String>) -> Response {
    app.reply(app.client.compact(SessionId(id)).await, |sizes| {
        let sizes = sizes.map(|(before_tokens, after_tokens)| CompactedSizes {
            before_tokens,
            after_tokens,
        });
        Json(CompactResponse { sizes }).into_response()
    })
}

async fn context_use(State(app): State<Shared>, Path(id): Path<String>) -> Response {
    app.reply(app.client.context_use(SessionId(id)).await, |used| {
        Json(used).into_response()
    })
}

async fn files(State(app): State<Shared>, Path(id): Path<String>) -> Response {
    app.reply(app.client.files(SessionId(id)).await, |files| {
        Json(FilesResponse { files }).into_response()
    })
}

async fn shell(
    State(app): State<Shared>,
    Path(id): Path<String>,
    Body(body): Body<ShellRequest>,
) -> Response {
    app.reply(
        app.client.shell(SessionId(id), body.command).await,
        |result| Json(result).into_response(),
    )
}

async fn memory(State(app): State<Shared>, Path(id): Path<String>) -> Response {
    app.text(app.client.memory(SessionId(id)).await)
}

async fn remember(
    State(app): State<Shared>,
    Path(id): Path<String>,
    Body(body): Body<TextBody>,
) -> Response {
    app.done(app.client.remember(SessionId(id), body.text).await)
}

async fn agents(State(app): State<Shared>, Path(id): Path<String>) -> Response {
    app.text(app.client.agents(SessionId(id)).await)
}

async fn mcp(State(app): State<Shared>, Path(id): Path<String>) -> Response {
    app.text(app.client.mcp(SessionId(id)).await)
}

async fn history(State(app): State<Shared>, Path(id): Path<String>) -> Response {
    app.reply(app.client.history(SessionId(id)).await, |messages| {
        Json(messages).into_response()
    })
}

async fn turns(State(app): State<Shared>, Path(id): Path<String>) -> Response {
    app.reply(app.client.turns(SessionId(id)).await, |turns| {
        Json(turns).into_response()
    })
}

async fn rewind(
    State(app): State<Shared>,
    Path(id): Path<String>,
    Body(body): Body<RewindRequest>,
) -> Response {
    let index = usize::try_from(body.index).unwrap_or(usize::MAX);
    app.text(app.client.rewind(SessionId(id), index, body.restore).await)
}

async fn interrupt(State(app): State<Shared>, Path(id): Path<String>) -> Response {
    app.done(app.client.interrupt(SessionId(id)).await)
}

/// The answer to a refused file operation.
fn refused_file(app: &App, error: FileError) -> Response {
    let status = match error.code {
        "not_found" | "unknown_workspace" => StatusCode::NOT_FOUND,
        "conflict" => StatusCode::CONFLICT,
        "too_large" => StatusCode::PAYLOAD_TOO_LARGE,
        "outside" | "private" | "protected" | "read_only" => StatusCode::FORBIDDEN,
        "bad_request" => StatusCode::BAD_REQUEST,
        "io" => StatusCode::INTERNAL_SERVER_ERROR,
        _ => StatusCode::UNPROCESSABLE_ENTITY,
    };
    refuse(status, error.code, app.redact(&error.message))
}

/// Disks may be slow and trees large: all of it runs off the async threads.
async fn blocking<T: serde::Serialize + Send + 'static>(
    app: &App,
    work: impl FnOnce() -> Result<T, FileError> + Send + 'static,
) -> Response {
    match tokio::task::spawn_blocking(work).await {
        Ok(Ok(value)) => Json(value).into_response(),
        Ok(Err(error)) => refused_file(app, error),
        Err(error) => {
            tracing::error!(%error, "file request failed");
            refuse(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                "the server failed; see its log",
            )
        }
    }
}

impl App {
    /// A folder open in the editor.
    pub(crate) fn folder(&self, workspace: u32) -> Option<Arc<Folder>> {
        self.opened
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .folders
            .iter()
            .find(|(id, _)| *id == workspace)
            .map(|(_, folder)| folder.clone())
    }
}

pub(crate) fn unknown_workspace() -> Response {
    refuse(
        StatusCode::NOT_FOUND,
        "unknown_workspace",
        "open the folder again",
    )
}

/// The user's shell starts in a folder they opened; no client names a path.
async fn open_terminal(
    State(app): State<Shared>,
    RawQuery(query): RawQuery,
    upgrade: WebSocketUpgrade,
) -> Response {
    let Some((workspace, cols, rows)) = terminal::asked(query.as_deref()) else {
        return refuse(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "a folder and a size are required",
        );
    };
    let Some(folder) = app.folder(workspace) else {
        return unknown_workspace();
    };
    let root = folder.root().to_owned();
    terminal::open(app.terminals.clone(), root, (cols, rows), upgrade).await
}

async fn in_folder<T: serde::Serialize + Send + 'static>(
    app: &App,
    workspace: u32,
    work: impl FnOnce(&Folder) -> Result<T, FileError> + Send + 'static,
) -> Response {
    let Some(folder) = app.folder(workspace) else {
        return unknown_workspace();
    };
    blocking(app, move || work(&folder)).await
}

impl App {
    /// Opens a folder for the file routes, confined to it.
    fn open_folder(&self, path: &std::path::Path) -> Result<FsOpened, FileError> {
        let folder = Folder::open(path, self.home.clone())?;
        let name = folder.name();
        let mut opened = self.opened.lock().unwrap_or_else(PoisonError::into_inner);
        opened.last += 1;
        let workspace = opened.last;
        if opened.folders.len() == OPEN_FOLDERS {
            opened.folders.remove(0);
        }
        opened.folders.push((workspace, Arc::new(folder)));
        Ok(FsOpened { workspace, name })
    }
}

async fn fs_open(State(app): State<Shared>, Body(body): Body<FsOpenRequest>) -> Response {
    let shared = app.clone();
    blocking(&app, move || {
        shared.open_folder(std::path::Path::new(&body.path))
    })
    .await
}

async fn fs_close(State(app): State<Shared>, Body(body): Body<FsCloseRequest>) -> Response {
    let mut opened = app.opened.lock().unwrap_or_else(PoisonError::into_inner);
    opened.folders.retain(|(id, _)| *id != body.workspace);
    Json(FsClosed {}).into_response()
}

async fn fs_list(State(app): State<Shared>, Body(body): Body<FsListRequest>) -> Response {
    in_folder(&app, body.workspace, move |folder| folder.list(&body.dir)).await
}

async fn fs_read(State(app): State<Shared>, Body(body): Body<FsReadRequest>) -> Response {
    in_folder(&app, body.workspace, move |folder| folder.read(&body.path)).await
}

async fn fs_write(State(app): State<Shared>, Body(body): Body<FsWriteRequest>) -> Response {
    in_folder(&app, body.workspace, move |folder| {
        let version = match &body.version {
            Some(seen) => folder.write(&body.path, &body.text, seen)?,
            None => folder.recreate(&body.path, &body.text, body.line_ending, body.bom)?,
        };
        Ok(FsWritten { version })
    })
    .await
}

async fn fs_search(State(app): State<Shared>, Body(body): Body<FsSearchRequest>) -> Response {
    in_folder(&app, body.workspace, move |folder| {
        folder.search(&body.query)
    })
    .await
}

/// What the models screen shows, after whatever was just asked.
async fn overview(app: Shared) -> Response {
    let shared = app.clone();
    let work = move || {
        let core = &shared.core;
        let (profile, models) = shared.models.listed(&shared.home)?;
        let (machine, runtime) = shared.models.machine(&shared.home)?;
        let calibration = core.last_calibration().map(|outcome| {
            let mut report = crate::models::report(outcome);
            report.error = report.error.map(|error| shared.redact(&error));
            report
        });
        let download = shared.models.download().map(|mut download| {
            download.error = download.error.map(|error| shared.redact(&error));
            download
        });
        Ok::<_, CoreError>(ModelsOverview {
            profile,
            machine,
            runtime,
            models,
            current: core.model().map(|model| model.id),
            task: core.model_task().map(|task| match task {
                Task::Loading => ModelTask::Loading,
                Task::Calibrating => ModelTask::Calibrating,
            }),
            download,
            calibration,
            error: core.load_error().map(|error| shared.redact(&error)),
        })
    };
    match tokio::task::spawn_blocking(work).await {
        Ok(outcome) => app.reply(outcome, |all| Json(all).into_response()),
        Err(error) => {
            tracing::error!(%error, "listing the models failed");
            refuse(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                "the server failed; see its log",
            )
        }
    }
}

async fn list_models(State(app): State<Shared>) -> Response {
    overview(app).await
}

async fn pull_model(State(app): State<Shared>, Body(body): Body<ModelRef>) -> Response {
    match app.models.pull(&app.home, &body.id) {
        Ok(()) => overview(app).await,
        Err(Refused::Unknown) => unknown_model(),
        Err(Refused::Busy) => refuse(StatusCode::CONFLICT, "busy", "another download is running"),
    }
}

async fn install_runtime(State(app): State<Shared>) -> Response {
    match app.models.install_runtime(&app.home) {
        Ok(()) => overview(app).await,
        Err(Refused::Unknown) => refuse(
            StatusCode::NOT_FOUND,
            "no_build",
            "there is no llama-server build for this platform",
        ),
        Err(Refused::Busy) => refuse(StatusCode::CONFLICT, "busy", "another download is running"),
    }
}

async fn cancel_download(State(app): State<Shared>) -> Response {
    app.models.cancel();
    overview(app).await
}

fn unknown_model() -> Response {
    refuse(
        StatusCode::NOT_FOUND,
        "unknown_model",
        "there is no model with this id",
    )
}

/// Only an installed model is loaded or calibrated, and never during a turn.
async fn exchange(app: Shared, id: String, calibrate: bool) -> Response {
    let (home, wanted) = (app.home.clone(), id.clone());
    let installed = tokio::task::spawn_blocking(move || yai_core::has_model(&home, Some(&wanted)));
    if !installed.await.unwrap_or(false) {
        return unknown_model();
    }
    if app.core.answering() || app.core.model_task().is_some() {
        return app.failed(CoreError::Busy);
    }
    // What the conversation on screen had computed is kept.
    app.core.save_cache().await;
    let outcome = match calibrate {
        true => app.core.calibrate_model(&id),
        false => app.core.switch_model(&id),
    };
    match outcome {
        Ok(()) => overview(app).await,
        Err(error) => app.failed(error),
    }
}

async fn use_model(State(app): State<Shared>, Body(body): Body<ModelRef>) -> Response {
    exchange(app, body.id, false).await
}

async fn bench_model(State(app): State<Shared>, Body(body): Body<ModelRef>) -> Response {
    exchange(app, body.id, true).await
}

/// The answer to a refused audit operation.
fn refused_audit(app: &App, error: AuditError) -> Response {
    let (status, code) = match &error {
        AuditError::Unknown(_) => (StatusCode::NOT_FOUND, "unknown_action"),
        AuditError::Nothing(_) => (StatusCode::CONFLICT, "nothing_to_undo"),
        AuditError::Undo(_) => (StatusCode::CONFLICT, "undo"),
        AuditError::File(_) | AuditError::Database(_) => {
            (StatusCode::INTERNAL_SERVER_ERROR, "internal")
        }
    };
    refuse(
        status,
        code,
        app.redact(&audit::printable(&error.to_string())),
    )
}

async fn audit_list(State(app): State<Shared>, Body(query): Body<AuditQuery>) -> Response {
    let workspace = match query.workspace {
        None => None,
        Some(workspace) => match app.folder(workspace) {
            Some(folder) => Some(folder.root().to_string_lossy().into_owned()),
            None => return unknown_workspace(),
        },
    };
    let filter = Filter {
        session: query.session,
        workspace,
        tool: query.tool,
        outcome: query.outcome,
        limit: usize::try_from(query.limit.clamp(1, AUDIT_LIMIT)).unwrap_or(1),
    };
    let home = app.home.clone();
    match tokio::task::spawn_blocking(move || audit::list(&home, &filter)).await {
        Ok(Ok(entries)) => {
            let entries: Vec<yai_protocol::AuditEntry> = entries
                .into_iter()
                .map(|entry| yai_protocol::AuditEntry {
                    id: entry.id,
                    at: entry.at,
                    session: entry.session,
                    workspace: audit::printable(&entry.workspace),
                    mode: entry.mode,
                    tool: audit::printable(&entry.tool),
                    subject: entry.subject,
                    allowed: entry.allowed,
                    rule: entry.rule,
                    flagged: entry.flagged,
                    outcome: entry.outcome,
                    undoable: entry.checkpoint.is_some(),
                })
                .collect();
            Json(entries).into_response()
        }
        Ok(Err(error)) => refused_audit(&app, error),
        Err(error) => refused_audit(&app, AuditError::Undo(error.to_string())),
    }
}

/// What `yai audit undo` does, but never while a turn may be editing.
async fn audit_undo(State(app): State<Shared>, Body(body): Body<AuditUndo>) -> Response {
    if app.core.answering() {
        return app.failed(CoreError::Busy);
    }
    let home = app.home.clone();
    match tokio::task::spawn_blocking(move || audit::undo(&home, body.id)).await {
        Ok(Ok(restored)) => {
            let files = restored.iter().map(|file| audit::printable(file)).collect();
            Json(AuditRestored { files }).into_response()
        }
        Ok(Err(error)) => refused_audit(&app, error),
        Err(error) => refused_audit(&app, AuditError::Undo(error.to_string())),
    }
}

/// Stable for a path, and no way back to it without the list.
fn folder_id(path: &str) -> String {
    Sha256::digest(path.as_bytes())
        .iter()
        .take(12)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn recent(app: &App) -> Result<Vec<RecentWorkspace>, CoreError> {
    let folders = app.core.recent_folders()?;
    Ok(folders
        .iter()
        .filter_map(|folder| {
            let path = folder.to_str()?;
            let name = folder.file_name().unwrap_or(folder.as_os_str());
            Some(RecentWorkspace {
                id: folder_id(path),
                name: name.to_string_lossy().into_owned(),
                path: path.to_owned(),
                current: false,
            })
        })
        .collect())
}

async fn recent_workspaces(State(app): State<Shared>) -> Response {
    let shared = app.clone();
    match tokio::task::spawn_blocking(move || recent(&shared)).await {
        Ok(outcome) => app.reply(outcome, |all| Json(all).into_response()),
        Err(error) => app.failed(CoreError::Remote(error.to_string())),
    }
}

async fn open_recent(State(app): State<Shared>, Body(body): Body<RecentRef>) -> Response {
    let shared = app.clone();
    let work = move || {
        let found = recent(&shared)?.into_iter().find(|w| w.id == body.id);
        Ok::<_, CoreError>(found.map(|found| {
            let path = std::path::Path::new(&found.path);
            shared.open_folder(path).map(|opened| RecentOpened {
                workspace: opened.workspace,
                name: opened.name,
                path: found.path,
            })
        }))
    };
    match tokio::task::spawn_blocking(work).await {
        Ok(Ok(Some(Ok(opened)))) => Json(opened).into_response(),
        Ok(Ok(Some(Err(error)))) => refused_file(&app, error),
        Ok(Ok(None)) => unknown_workspace(),
        Ok(Err(error)) => app.failed(error),
        Err(error) => app.failed(CoreError::Remote(error.to_string())),
    }
}

async fn rename_session(
    State(app): State<Shared>,
    Path(id): Path<String>,
    Body(body): Body<TitleRequest>,
) -> Response {
    match app.core.rename_session(&SessionId(id), &body.title) {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => refuse(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "a name has 1 to 80 characters and no control characters",
        ),
        Err(error) => app.failed(error),
    }
}

async fn delete_session(State(app): State<Shared>, Path(id): Path<String>) -> Response {
    app.done(app.core.delete_session(&SessionId(id)))
}

async fn pin_session(
    State(app): State<Shared>,
    Path(id): Path<String>,
    Body(body): Body<PinRequest>,
) -> Response {
    app.done(app.core.pin_session(&SessionId(id), body.pinned))
}

async fn archive_session(State(app): State<Shared>, Path(id): Path<String>) -> Response {
    app.done(app.core.archive_session(&SessionId(id)))
}

async fn fork_session(State(app): State<Shared>, Path(id): Path<String>) -> Response {
    app.reply(app.core.fork_session(&SessionId(id)), |session| {
        Json(session).into_response()
    })
}
