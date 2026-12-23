//! [`CoreClient`] over the server's API: what `yai --connect` talks through.

use std::collections::{BTreeMap, HashMap};
use std::net::{Ipv4Addr, SocketAddr};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use futures_util::stream::{self, BoxStream, SplitStream};
use futures_util::{SinkExt, StreamExt};
use http_body_util::{BodyExt, Full};
use hyper::body::Bytes;
use hyper::{Method, Request, StatusCode, header};
use hyper_util::rt::TokioIo;
use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::net::TcpStream;
use tokio::sync::{mpsc, watch};
use tokio::task::AbortHandle;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::{Error as SocketError, Message};
use yai_core::{CoreClient, CoreError, SessionError};
use yai_protocol::*;

use crate::token::{Token, random};

/// How long the server may take to answer that it is there.
const HELLO: Duration = Duration::from_secs(10);

#[derive(Debug, thiserror::Error)]
pub enum ConnectError {
    #[error("the address must be http://127.0.0.1:<port>")]
    Url,
    #[error("there is no token for a server on this port")]
    NoToken,
    #[error("what answers on this port does not know the token")]
    Untrusted,
    #[error("the server did not answer: {0}")]
    Unreachable(String),
}

/// Cheap to clone; clones share the streams being opened.
#[derive(Clone)]
pub struct Remote {
    addr: SocketAddr,
    token: Token,
    /// Event streams still being opened, by session.
    opening: Arc<Mutex<HashMap<SessionId, Vec<watch::Receiver<bool>>>>>,
}

/// What a terminal says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TerminalMessage {
    Output(Vec<u8>),
    /// The shell ended: nothing follows.
    Exit(u32),
}

/// Types into a terminal. Once it and every clone are gone, the terminal is.
#[derive(Clone)]
pub struct TerminalSender(mpsc::Sender<Message>, AbortHandle);

impl TerminalSender {
    /// Drops the connection without waiting for what is still to be sent, which
    /// a server that stopped reading would hold for ever.
    pub fn hang_up(&self) -> AbortHandle {
        self.1.clone()
    }

    pub async fn input(&self, bytes: Vec<u8>) {
        // A terminal that ended takes no more.
        let _ = self.0.send(Message::Binary(bytes.into())).await;
    }

    pub async fn resize(&self, cols: u16, rows: u16) {
        if let Ok(text) = serde_json::to_string(&TerminalResize { cols, rows }) {
            let _ = self.0.send(Message::Text(text.into())).await;
        }
    }
}

pub struct TerminalOutput(SplitStream<WebSocketStream<TcpStream>>);

impl TerminalOutput {
    /// Absent once the terminal is gone.
    pub async fn next(&mut self) -> Option<TerminalMessage> {
        loop {
            match self.0.next().await? {
                Ok(Message::Binary(bytes)) => {
                    return Some(TerminalMessage::Output(bytes.to_vec()));
                }
                Ok(Message::Text(text)) => {
                    let exit = serde_json::from_str::<TerminalExit>(&text).ok()?;
                    return Some(TerminalMessage::Exit(exit.code));
                }
                Ok(Message::Close(_)) | Err(_) => return None,
                Ok(_) => {}
            }
        }
    }
}

/// The port of an address of this machine. The token goes nowhere else.
fn port_of(url: &str) -> Option<u16> {
    let rest = url.strip_prefix("http://")?;
    let rest = rest.strip_suffix('/').unwrap_or(rest);
    let (host, port) = rest.rsplit_once(':')?;
    let ours = host == "127.0.0.1" || host.eq_ignore_ascii_case("localhost");
    let digits = !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit());
    (ours && digits).then(|| port.parse().ok()).flatten()
}

/// A session id as one segment of a path, whatever it holds.
fn segment(id: &SessionId) -> String {
    id.0.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' => char::from(b).to_string(),
            b => format!("%{b:02X}"),
        })
        .collect()
}

fn lost(error: impl std::fmt::Display) -> CoreError {
    CoreError::Remote(format!("lost the server: {error}"))
}

/// The server's refusal as the error the core would have given.
fn error_of(refusal: ApiError) -> CoreError {
    let ApiError { code, message } = refusal;
    match code.as_str() {
        "unknown_session" => CoreError::UnknownSession,
        "busy" => CoreError::Busy,
        "in_use" => CoreError::Session(SessionError::InUse),
        "no_such_approval" => CoreError::NoSuchApproval,
        "no_such_question" => CoreError::NoSuchQuestion,
        "invalid_answer" => CoreError::InvalidAnswer(message),
        "full_access_disabled" => CoreError::FullAccessDisabled,
        "model_loading" => CoreError::ModelLoading,
        "attachments_too_large" => CoreError::Attachments(message),
        "invalid_rule" => CoreError::Rule(message),
        "project" => CoreError::Project(message),
        "turn" => CoreError::Turn(message),
        _ => CoreError::Remote(message),
    }
}

/// Ends the connection with the request: that is how the server learns that
/// nobody waits for the answer any more.
struct Hangup(AbortHandle);

impl Drop for Hangup {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl Remote {
    /// Finds the token of the server at `url` under `home` and checks that it
    /// answers.
    pub async fn connect(url: &str, home: &Path) -> Result<Self, ConnectError> {
        let port = port_of(url).ok_or(ConnectError::Url)?;
        let token = Token::read(home, port).map_err(|_| ConnectError::NoToken)?;
        let remote = Self {
            addr: (Ipv4Addr::LOCALHOST, port).into(),
            token,
            opening: Arc::default(),
        };
        let hello = async {
            remote.verify().await?;
            remote
                .health()
                .await
                .map_err(|e| ConnectError::Unreachable(e.to_string()))
        };
        match tokio::time::timeout(HELLO, hello).await {
            Ok(Ok(_)) => Ok(remote),
            Ok(Err(error)) => Err(error),
            Err(_) => Err(ConnectError::Unreachable("timed out".into())),
        }
    }

    /// The server proves it has the token before being shown it: after one was
    /// killed, its port may be anyone's.
    async fn verify(&self) -> Result<(), ConnectError> {
        let unreachable = |e: CoreError| ConnectError::Unreachable(e.to_string());
        let nonce = random().map_err(|e| ConnectError::Unreachable(e.to_string()))?;
        let path = format!("/api/handshake?nonce={nonce}");
        let bytes = self
            .exchange(Method::GET, path, Vec::new(), false)
            .await
            .map_err(unreachable)?;
        let answer = serde_json::from_slice::<HandshakeResponse>(&bytes);
        let proven = answer.is_ok_and(|a| self.token.proves(self.addr.port(), &nonce, &a.proof));
        proven.then_some(()).ok_or(ConnectError::Untrusted)
    }

    /// Health, only after what answers proves again that it has the token: the
    /// server may be gone and its port taken by another program.
    pub async fn check(&self) -> Result<Health, ConnectError> {
        let asked = async {
            self.verify().await?;
            self.health()
                .await
                .map_err(|e| ConnectError::Unreachable(e.to_string()))
        };
        tokio::time::timeout(HELLO, asked)
            .await
            .unwrap_or_else(|_| Err(ConnectError::Unreachable("timed out".into())))
    }

    pub async fn health(&self) -> Result<Health, CoreError> {
        self.get("/api/health".into()).await
    }

    /// Asks a server started for that (`--background`) to end.
    pub async fn stop_server(&self) -> Result<(), CoreError> {
        self.tell(Method::POST, "/api/shutdown".into(), &()).await
    }

    fn bearer(&self) -> String {
        format!("Bearer {}", self.token.reveal())
    }

    /// One request on a connection of its own; the body of a success.
    async fn call(&self, method: Method, path: String, body: Vec<u8>) -> Result<Bytes, CoreError> {
        self.exchange(method, path, body, true).await
    }

    async fn exchange(
        &self,
        method: Method,
        path: String,
        body: Vec<u8>,
        with_token: bool,
    ) -> Result<Bytes, CoreError> {
        let (status, bytes) = self.send_one(method, path, body, with_token).await?;
        if status.is_success() {
            return Ok(bytes);
        }
        Err(match serde_json::from_slice(&bytes) {
            Ok(refusal) => error_of(refusal),
            Err(_) => CoreError::Remote(format!("the server answered {status}")),
        })
    }

    /// A call to the file routes (`/api/fs`), keeping the server's own code for
    /// a refusal: the editor tells a conflict from a binary file by it.
    pub async fn fs<T: DeserializeOwned>(
        &self,
        route: &str,
        body: &impl Serialize,
    ) -> Result<T, ApiError> {
        self.request(Method::POST, format!("/api/fs/{route}"), body)
            .await
    }

    /// The models of this machine and what is being done to them.
    /// Skills, agents, MCP servers and hooks; an empty `route` lists them.
    pub async fn ext<T: DeserializeOwned>(
        &self,
        route: &str,
        body: &impl Serialize,
    ) -> Result<T, ApiError> {
        let slash = if route.is_empty() { "" } else { "/" };
        self.request(Method::POST, format!("/api/ext{slash}{route}"), body)
            .await
    }

    pub async fn models(&self) -> Result<ModelsOverview, ApiError> {
        self.request(Method::GET, "/api/models".into(), &()).await
    }

    /// `action` is `pull`, `use` or `bench`, on a model named by id.
    pub async fn model(&self, action: &str, id: String) -> Result<ModelsOverview, ApiError> {
        let path = format!("/api/models/{action}");
        self.request(Method::POST, path, &ModelRef { id }).await
    }

    pub async fn install_runtime(&self) -> Result<ModelsOverview, ApiError> {
        self.request(Method::POST, "/api/runtime/install".into(), &())
            .await
    }

    pub async fn cancel_download(&self) -> Result<ModelsOverview, ApiError> {
        self.request(Method::POST, "/api/models/cancel".into(), &())
            .await
    }

    pub async fn audit(&self, query: &AuditQuery) -> Result<Vec<AuditEntry>, ApiError> {
        self.request(Method::POST, "/api/audit".into(), query).await
    }

    /// One route of a saved session; `action` is empty for the session itself.
    async fn manage<T: DeserializeOwned>(
        &self,
        method: Method,
        id: &SessionId,
        action: &str,
        body: &impl Serialize,
    ) -> Result<T, ApiError> {
        if id.0.is_empty() {
            return Err(ApiError {
                code: "unknown_session".into(),
                message: "unknown session".into(),
            });
        }
        let path = Self::path(id, action);
        let path = path.trim_end_matches('/').to_owned();
        self.request(method, path, body).await
    }

    pub async fn rename_session(&self, id: &SessionId, title: &str) -> Result<(), ApiError> {
        let body = TitleRequest {
            title: title.into(),
        };
        self.manage(Method::POST, id, "rename", &body).await
    }

    pub async fn delete_session(&self, id: &SessionId) -> Result<(), ApiError> {
        self.manage(Method::DELETE, id, "", &()).await
    }

    pub async fn pin_session(&self, id: &SessionId, pinned: bool) -> Result<(), ApiError> {
        self.manage(Method::PUT, id, "pin", &PinRequest { pinned })
            .await
    }

    pub async fn archive_session(&self, id: &SessionId) -> Result<(), ApiError> {
        self.manage(Method::POST, id, "archive", &()).await
    }

    pub async fn fork_session(&self, id: &SessionId) -> Result<Session, ApiError> {
        self.manage(Method::POST, id, "fork", &()).await
    }

    pub async fn recent_workspaces(&self) -> Result<Vec<RecentWorkspace>, ApiError> {
        self.request(Method::GET, "/api/workspaces".into(), &())
            .await
    }

    pub async fn open_recent(&self, id: &str) -> Result<RecentOpened, ApiError> {
        let body = RecentRef { id: id.into() };
        self.request(Method::POST, "/api/workspaces/open".into(), &body)
            .await
    }

    /// What a session, or a folder open through [`Self::fs`], is working with.
    pub async fn activity(&self, asked: &ActivityRequest) -> Result<SessionActivity, ApiError> {
        self.request(Method::POST, "/api/activity".into(), asked)
            .await
    }

    /// `send`, with files the user attached.
    pub async fn send_attached(&self, id: SessionId, body: SendRequest) -> Result<(), CoreError> {
        self.subscribed(&id).await;
        self.tell(Method::POST, Self::path(&id, "messages"), &body)
            .await
    }

    /// `send_attached`, queued when a turn is running. True when it was.
    pub async fn send_queued(
        &self,
        id: SessionId,
        mut body: SendRequest,
    ) -> Result<bool, CoreError> {
        self.subscribed(&id).await;
        body.queue = true;
        let body = serde_json::to_vec(&body).map_err(lost)?;
        let answer = self
            .call(Method::POST, Self::path(&id, "messages"), body)
            .await?;
        let reply: SendReply = serde_json::from_slice(&answer).map_err(lost)?;
        Ok(reply.queued)
    }

    pub async fn audit_undo(&self, id: i64) -> Result<AuditRestored, ApiError> {
        self.request(Method::POST, "/api/audit/undo".into(), &AuditUndo { id })
            .await
    }

    async fn request<T: DeserializeOwned>(
        &self,
        method: Method,
        path: String,
        body: &impl Serialize,
    ) -> Result<T, ApiError> {
        let failed = |message: String| ApiError {
            code: "unavailable".into(),
            message,
        };
        let body = match method {
            Method::GET => Vec::new(),
            _ => serde_json::to_vec(body).map_err(|e| failed(e.to_string()))?,
        };
        let (status, bytes) = self
            .send_one(method, path, body, true)
            .await
            .map_err(|e| failed(e.to_string()))?;
        if status.is_success() {
            let body: &[u8] = if bytes.is_empty() { b"null" } else { &bytes };
            return serde_json::from_slice(body).map_err(|e| failed(e.to_string()));
        }
        Err(serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| failed(format!("the server answered {status}"))))
    }

    /// Opens a terminal of a folder opened through [`Self::fs`].
    pub async fn terminal(
        &self,
        workspace: u32,
        cols: u16,
        rows: u16,
    ) -> Result<(TerminalSender, TerminalOutput), ApiError> {
        let failed = |message: String| ApiError {
            code: "unavailable".into(),
            message,
        };
        let path = format!("/api/terminal?workspace={workspace}&cols={cols}&rows={rows}");
        let mut request = format!("ws://{}{path}", self.addr)
            .into_client_request()
            .map_err(|e| failed(e.to_string()))?;
        let value = self
            .bearer()
            .parse()
            .map_err(|_| failed("invalid token".into()))?;
        request.headers_mut().insert(header::AUTHORIZATION, value);
        let stream = TcpStream::connect(self.addr)
            .await
            .map_err(|e| failed(e.to_string()))?;
        let socket = match tokio_tungstenite::client_async(request, stream).await {
            Ok((socket, _)) => socket,
            Err(SocketError::Http(refused)) => {
                let body = refused.body().as_deref().unwrap_or_default();
                return Err(serde_json::from_slice(body).unwrap_or_else(|_| {
                    failed(format!("the server answered {}", refused.status()))
                }));
            }
            Err(error) => return Err(failed(error.to_string())),
        };
        let (mut sink, stream) = socket.split();
        let (sender, mut typed) = mpsc::channel(16);
        let writing = tokio::spawn(async move {
            while let Some(message) = typed.recv().await {
                if sink.send(message).await.is_err() {
                    return;
                }
            }
            // Nobody can type: say goodbye, which ends the shell.
            let _ = sink.close().await;
        });
        Ok((
            TerminalSender(sender, writing.abort_handle()),
            TerminalOutput(stream),
        ))
    }

    async fn send_one(
        &self,
        method: Method,
        path: String,
        body: Vec<u8>,
        with_token: bool,
    ) -> Result<(StatusCode, Bytes), CoreError> {
        let stream = TcpStream::connect(self.addr).await.map_err(lost)?;
        let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
            .await
            .map_err(lost)?;
        let connection = tokio::spawn(async move {
            // What goes wrong here also fails the request.
            let _ = connection.await;
        });
        let _hangup = Hangup(connection.abort_handle());
        let mut request = Request::builder()
            .method(method)
            .uri(path)
            .header(header::HOST, self.addr.to_string())
            .header(header::CONTENT_TYPE, "application/json")
            .body(Full::new(Bytes::from(body)))
            .map_err(lost)?;
        if with_token {
            let value = self.bearer().parse().map_err(lost)?;
            request.headers_mut().insert(header::AUTHORIZATION, value);
        }
        let response = sender.send_request(request).await.map_err(lost)?;
        let status = response.status();
        let bytes = response.into_body().collect().await.map_err(lost)?;
        Ok((status, bytes.to_bytes()))
    }

    async fn get<T: DeserializeOwned>(&self, path: String) -> Result<T, CoreError> {
        let bytes = self.call(Method::GET, path, Vec::new()).await?;
        serde_json::from_slice(&bytes).map_err(lost)
    }

    async fn post<T: DeserializeOwned>(
        &self,
        path: String,
        body: &impl Serialize,
    ) -> Result<T, CoreError> {
        let body = serde_json::to_vec(body).map_err(lost)?;
        let bytes = self.call(Method::POST, path, body).await?;
        serde_json::from_slice(&bytes).map_err(lost)
    }

    /// For what answers with no body.
    async fn tell(
        &self,
        method: Method,
        path: String,
        body: &impl Serialize,
    ) -> Result<(), CoreError> {
        let body = serde_json::to_vec(body).map_err(lost)?;
        self.call(method, path, body).await.map(|_| ())
    }

    fn opening(&self) -> MutexGuard<'_, HashMap<SessionId, Vec<watch::Receiver<bool>>>> {
        self.opening.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits until the streams asked for are open: what happens next must not
    /// be missed, as in process.
    async fn subscribed(&self, id: &SessionId) {
        let waiting = match self.opening().get_mut(id) {
            // Kept there until open: a caller may give up while waiting.
            Some(opening) => {
                opening.retain(|ready| !*ready.borrow() && ready.has_changed().is_ok());
                opening.clone()
            }
            None => return,
        };
        for mut ready in waiting {
            // A stream that failed to open says so through itself.
            let _ = ready.wait_for(|ready| *ready).await;
        }
    }

    fn path(id: &SessionId, what: &str) -> String {
        format!("/api/sessions/{}/{what}", segment(id))
    }
}

/// Reads the event stream into `events` until either side goes away.
async fn listen(
    addr: SocketAddr,
    bearer: String,
    path: String,
    events: mpsc::UnboundedSender<Event>,
    ready: watch::Sender<bool>,
) {
    let lost = |why: String| Event::Error {
        message: format!("lost the server: {why}"),
        code: "connection_lost".into(),
    };
    let open = async {
        let mut request = format!("ws://{addr}{path}")
            .into_client_request()
            .map_err(|e| e.to_string())?;
        let value = bearer.parse().map_err(|_| "invalid token".to_owned())?;
        request.headers_mut().insert(header::AUTHORIZATION, value);
        let stream = TcpStream::connect(addr).await.map_err(|e| e.to_string())?;
        tokio_tungstenite::client_async(request, stream)
            .await
            .map_err(|e| e.to_string())
    };
    let mut socket = tokio::select! {
        opened = open => match opened {
            Ok((socket, _)) => socket,
            Err(why) => {
                let _ = events.send(lost(why));
                return;
            }
        },
        () = events.closed() => return,
    };
    ready.send_replace(true);
    loop {
        let message = tokio::select! {
            message = socket.next() => message,
            () = events.closed() => return,
        };
        match message {
            Some(Ok(Message::Text(text))) => {
                // One that cannot be read is skipped: an error here would end
                // the turn on screen while it goes on in the server.
                let event = match serde_json::from_str(&text) {
                    Ok(event) => event,
                    Err(error) => {
                        tracing::warn!(%error, "unreadable event");
                        continue;
                    }
                };
                if events.send(event).is_err() {
                    return;
                }
            }
            // The server says there is nothing more.
            Some(Ok(Message::Close(_))) => return,
            Some(Ok(_)) => {}
            Some(Err(error)) => {
                let _ = events.send(lost(error.to_string()));
                return;
            }
            None => {
                let _ = events.send(lost("the connection ended".into()));
                return;
            }
        }
    }
}

#[async_trait]
impl CoreClient for Remote {
    async fn start_session(&self, opts: SessionOpts) -> Result<SessionId, CoreError> {
        let started: SessionRef = self.post("/api/sessions".into(), &opts).await?;
        Ok(started.id)
    }

    async fn resume_session(
        &self,
        id: SessionId,
        opts: SessionOpts,
    ) -> Result<SessionId, CoreError> {
        let resumed: SessionRef = self.post(Self::path(&id, "resume"), &opts).await?;
        Ok(resumed.id)
    }

    async fn sessions(&self) -> Result<Vec<Session>, CoreError> {
        self.get("/api/sessions".into()).await
    }

    async fn send(&self, id: SessionId, input: UserInput) -> Result<(), CoreError> {
        self.subscribed(&id).await;
        self.tell(Method::POST, Self::path(&id, "messages"), &input)
            .await
    }

    fn events(&self, id: SessionId) -> BoxStream<'static, Event> {
        let (sender, receiver) = mpsc::unbounded_channel();
        let (ready, waiting) = watch::channel(false);
        let path = Self::path(&id, "events");
        self.opening().entry(id).or_default().push(waiting);
        tokio::spawn(listen(self.addr, self.bearer(), path, sender, ready));
        stream::unfold(receiver, |mut receiver| async move {
            receiver.recv().await.map(|event| (event, receiver))
        })
        .boxed()
    }

    async fn respond_approval(
        &self,
        id: SessionId,
        request: ApprovalId,
        decision: Decision,
    ) -> Result<(), CoreError> {
        self.subscribed(&id).await;
        let body = ApprovalResponse {
            request_id: request,
            decision,
        };
        self.tell(Method::POST, Self::path(&id, "approvals"), &body)
            .await
    }

    async fn respond_question(
        &self,
        id: SessionId,
        question: QuestionId,
        answers: BTreeMap<String, Answer>,
    ) -> Result<(), CoreError> {
        self.subscribed(&id).await;
        let body = QuestionResponse {
            question_id: question,
            answers,
        };
        self.tell(Method::POST, Self::path(&id, "questions"), &body)
            .await
    }

    async fn set_mode(&self, id: SessionId, mode: PermissionMode) -> Result<(), CoreError> {
        let body = SetModeRequest { mode };
        self.tell(Method::PUT, Self::path(&id, "mode"), &body).await
    }

    async fn suggest(
        &self,
        id: SessionId,
        max_tokens: u32,
        forced: bool,
    ) -> Result<Option<String>, CoreError> {
        let body = SuggestRequest { max_tokens, forced };
        let answer: SuggestResponse = self.post(Self::path(&id, "suggest"), &body).await?;
        Ok(answer.suggestion)
    }

    async fn compact(&self, id: SessionId) -> Result<Option<(u32, u32)>, CoreError> {
        self.subscribed(&id).await;
        let answer: CompactResponse = self.post(Self::path(&id, "compact"), &()).await?;
        Ok(answer.sizes.map(|s| (s.before_tokens, s.after_tokens)))
    }

    async fn context_use(&self, id: SessionId) -> Result<ContextUse, CoreError> {
        self.get(Self::path(&id, "context")).await
    }

    async fn files(&self, id: SessionId) -> Result<Vec<String>, CoreError> {
        let answer: FilesResponse = self.get(Self::path(&id, "files")).await?;
        Ok(answer.files)
    }

    async fn shell(&self, id: SessionId, command: String) -> Result<ToolResult, CoreError> {
        let body = ShellRequest { command };
        self.post(Self::path(&id, "shell"), &body).await
    }

    async fn memory(&self, id: SessionId) -> Result<String, CoreError> {
        let answer: TextBody = self.get(Self::path(&id, "memory")).await?;
        Ok(answer.text)
    }

    async fn agents(&self, id: SessionId) -> Result<String, CoreError> {
        let answer: TextBody = self.get(Self::path(&id, "agents")).await?;
        Ok(answer.text)
    }

    async fn mcp(&self, id: SessionId) -> Result<String, CoreError> {
        let answer: TextBody = self.get(Self::path(&id, "mcp")).await?;
        Ok(answer.text)
    }

    async fn remember(&self, id: SessionId, text: String) -> Result<(), CoreError> {
        let body = TextBody { text };
        self.tell(Method::POST, Self::path(&id, "memory"), &body)
            .await
    }

    async fn history(&self, id: SessionId) -> Result<Vec<yai_protocol::Message>, CoreError> {
        self.get(Self::path(&id, "history")).await
    }

    async fn turns(&self, id: SessionId) -> Result<Vec<PastTurn>, CoreError> {
        self.get(Self::path(&id, "turns")).await
    }

    async fn rewind(
        &self,
        id: SessionId,
        index: usize,
        restore: bool,
    ) -> Result<String, CoreError> {
        let body = RewindRequest {
            index: u32::try_from(index).unwrap_or(u32::MAX),
            restore,
        };
        let answer: TextBody = self.post(Self::path(&id, "rewind"), &body).await?;
        Ok(answer.text)
    }

    async fn interrupt(&self, id: SessionId) -> Result<(), CoreError> {
        self.subscribed(&id).await;
        self.tell(Method::POST, Self::path(&id, "interrupt"), &())
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn an_event_that_cannot_be_read_is_skipped() {
        let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("address");
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.expect("accept");
            let mut socket = tokio_tungstenite::accept_async(stream)
                .await
                .expect("handshake");
            for text in [r#"{"type":"from_the_future"}"#, r#"{"type":"interrupted"}"#] {
                socket.send(Message::Text(text.into())).await.expect("send");
            }
            socket.send(Message::Close(None)).await.expect("close");
        });
        let (sender, mut events) = mpsc::unbounded_channel();
        let (ready, _waiting) = watch::channel(false);
        listen(addr, "Bearer x".into(), "/".into(), sender, ready).await;
        assert_eq!(events.recv().await, Some(Event::Interrupted));
        assert_eq!(events.recv().await, None);
        server.await.expect("server");
    }

    #[test]
    fn only_loopback_addresses_give_a_port() {
        assert_eq!(port_of("http://127.0.0.1:80/"), Some(80));
        assert_eq!(port_of("http://localhost:7"), Some(7));
        for url in [
            "http://[::1]:7",
            "http://127.0.0.1:+7",
            "127.0.0.1:7",
            "http://127.0.0.1:",
        ] {
            assert_eq!(port_of(url), None, "{url}");
        }
    }
}
