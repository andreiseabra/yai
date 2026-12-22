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
use axum::routing::{get, post, put};
use axum::{Json, Router};
use futures_util::StreamExt;
use futures_util::stream::BoxStream;
use yai_core::{Core, CoreClient, CoreError, InProcess, SessionError};
use yai_protocol::*;
use yai_runtime::profiles::Catalog;

use crate::token::{Token, well_formed};

/// The one route without the token: it is how a client learns whether it may
/// show it.
const HANDSHAKE: &str = "/api/handshake";
/// Enough for any command, note or set of rules.
const BODY: usize = 256 * 1024;
/// A message may carry the 10 MB of standard input, escaped.
const MESSAGE_BODY: usize = 24 * 1024 * 1024;
/// Clients only listen on the event stream.
const FROM_CLIENT: usize = 4 * 1024;

struct App {
    core: Core,
    client: InProcess,
    token: Token,
    port: u16,
    hosts: [String; 2],
    /// Replaced by their short names in what goes to clients.
    folders: Vec<(PathBuf, &'static str)>,
    requests: AtomicU64,
    /// Event streams open for each session.
    watching: Mutex<HashMap<SessionId, usize>>,
}

type Shared = Arc<App>;

pub(crate) fn router(
    core: Core,
    token: Token,
    port: u16,
    folders: Vec<(PathBuf, &'static str)>,
    stop: Option<Arc<tokio::sync::Notify>>,
) -> Router {
    let app = Arc::new(App {
        client: InProcess(core.clone()),
        core,
        token,
        port,
        hosts: [format!("127.0.0.1:{port}"), format!("localhost:{port}")],
        folders,
        requests: AtomicU64::new(0),
        watching: Mutex::default(),
    });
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
        .route("/rewind", post(rewind))
        .route("/interrupt", post(interrupt));
    let routes = Router::new()
        .route(HANDSHAKE, get(handshake))
        .route("/api/health", get(health))
        .route("/api/sessions", get(sessions).post(start))
        .nest("/api/sessions/{id}", session);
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

fn refuse(status: StatusCode, code: &str, message: impl Into<String>) -> Response {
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
struct Body<T>(T);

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
    fn redact(&self, text: &str) -> String {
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
            CoreError::NoModel { .. } | CoreError::NoServer => (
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
        id: model.id.clone(),
        // The name users see (`docs/plano/18-nomes-dos-modelos.md`).
        name: Catalog::builtin()
            .ok()
            .and_then(|catalog| catalog.model(&model.id).map(|m| m.display_name.clone()))
            .unwrap_or_else(|| model.id.clone()),
        context: model.context,
        ready: model.url().is_some(),
    });
    let error = app.core.load_error().map(|error| app.redact(error));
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
    Body(input): Body<UserInput>,
) -> Response {
    app.reply(app.client.send(SessionId(id), input).await, |()| {
        StatusCode::ACCEPTED.into_response()
    })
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
                if let Event::Error { message } = &mut event {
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
