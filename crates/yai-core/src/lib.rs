//! Core library: sessions, agent wiring and permissions.

mod agent;
mod client;
mod local;
pub mod permissions;

use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use futures_channel::{mpsc, oneshot};
use futures_util::StreamExt;
use tokio::task::AbortHandle;
use yai_inference::{ChatChunk, ChatRequest, FinishReason, InferenceBackend};
use yai_protocol::{
    ApprovalId, ApprovalRequest, Decision, Event, Message, Role, SessionId, SessionOpts, ToolCall,
    Usage, UserInput,
};

pub use client::{CoreClient, InProcess};
pub use local::{LocalModel, LocalOptions, pick_model};

#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("unknown session")]
    UnknownSession,
    #[error("the session is still answering")]
    Busy,
    #[error("there is no approval waiting with this id")]
    NoSuchApproval,
    #[error("could not open the project: {0}")]
    Project(String),
    #[error("the model failed: {0}")]
    Turn(String),
    #[error("no model installed; the one for this machine is {suggested}")]
    NoModel { suggested: String },
    #[error("llama-server was not found")]
    NoServer,
    #[error("could not read the hardware: {0}")]
    Hardware(String),
    #[error(transparent)]
    Catalog(#[from] yai_runtime::profiles::CatalogError),
    #[error(transparent)]
    Store(#[from] yai_runtime::store::StoreError),
    #[error(transparent)]
    Server(#[from] yai_runtime::llama::LlamaError),
}

#[derive(Default)]
struct Session {
    /// Absent in a session without a project, which has no tools.
    project: Option<Arc<agent::Project>>,
    history: Vec<Message>,
    listeners: Vec<mpsc::UnboundedSender<Event>>,
    /// The running turn, if any, and its number: an aborted task only stops at its
    /// next await, so on another thread it may still run beside the next turn.
    turn: Option<(u64, AbortHandle)>,
    turns: u64,
    /// Length of the history when the turn began.
    before_turn: usize,
    /// Answer received so far, kept if the turn is interrupted.
    partial: String,
    /// Questions waiting for the user.
    approvals: HashMap<ApprovalId, oneshot::Sender<Decision>>,
    asked: u64,
}

impl Session {
    fn emit(&mut self, event: Event) {
        self.listeners
            .retain(|listener| listener.unbounded_send(event.clone()).is_ok());
    }

    fn is_running(&self, turn: u64) -> bool {
        self.turn
            .as_ref()
            .is_some_and(|(current, _)| *current == turn)
    }

    /// Forgets a turn that produced nothing: a question left unanswered would
    /// reach the model twice over.
    fn rewind(&mut self) {
        self.partial.clear();
        self.history.truncate(self.before_turn);
    }

    /// Whether this turn already called tools: that happened and must be kept.
    fn used_tools(&self) -> bool {
        self.history
            .iter()
            .skip(self.before_turn)
            .any(|m| !m.tool_calls.is_empty())
    }

    /// Drops a turn that failed, unless it already changed things.
    fn abandon(&mut self) {
        if self.used_tools() {
            self.partial.clear();
            self.answer_pending_calls("not finished: the turn failed; it may have run partly");
        } else {
            self.rewind();
        }
    }

    /// A provider rejects a history where a call of this turn has no result.
    fn answer_pending_calls(&mut self, why: &str) {
        let Some(start) = self
            .history
            .iter()
            .rposition(|m| !m.tool_calls.is_empty())
            .filter(|&start| start >= self.before_turn)
        else {
            return;
        };
        let pending: Vec<_> = self.history[start]
            .tool_calls
            .iter()
            .map(|call| call.id.clone())
            .filter(|id| {
                !self.history[start..]
                    .iter()
                    .any(|m| m.tool_call_id.as_ref() == Some(id))
            })
            .collect();
        for id in pending {
            let mut result = message(Role::Tool, why.into());
            result.tool_call_id = Some(id);
            self.history.push(result);
        }
    }

    /// Leaves the history valid for the next turn.
    fn close_interrupted(&mut self) {
        self.answer_pending_calls(
            "interrupted by the user; it may have run partly, check before repeating",
        );
        if !self.partial.is_empty() {
            self.answer();
        } else if !self.used_tools() {
            self.rewind();
        }
    }

    fn answer(&mut self) -> String {
        let text = std::mem::take(&mut self.partial);
        self.history.push(message(Role::Assistant, text.clone()));
        text
    }
}

fn message(role: Role, content: String) -> Message {
    Message {
        role,
        content,
        tool_calls: Vec::new(),
        tool_call_id: None,
    }
}

#[derive(Default)]
struct Sessions {
    next: u64,
    open: HashMap<SessionId, Session>,
}

struct Inner {
    backend: Arc<dyn InferenceBackend>,
    sessions: Mutex<Sessions>,
    /// Keeps the local server running for as long as the core exists.
    model: Option<LocalModel>,
    /// Yai's own folder: user settings and checkpoints.
    home: Option<PathBuf>,
}

/// The agent's core. Cheap to clone; clones share the sessions.
#[derive(Clone)]
pub struct Core {
    inner: Arc<Inner>,
}

impl Inner {
    fn sessions(&self) -> MutexGuard<'_, Sessions> {
        self.sessions.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn with<T>(&self, id: &SessionId, run: impl FnOnce(&mut Session) -> T) -> Result<T, CoreError> {
        let mut sessions = self.sessions();
        let session = sessions.open.get_mut(id).ok_or(CoreError::UnknownSession)?;
        Ok(run(session))
    }
}

impl Core {
    pub fn new(backend: Arc<dyn InferenceBackend>) -> Self {
        Self::build(backend, None)
    }

    fn build(backend: Arc<dyn InferenceBackend>, model: Option<LocalModel>) -> Self {
        Self {
            inner: Arc::new(Inner {
                backend,
                sessions: Mutex::default(),
                model,
                home: std::env::var_os("YAI_HOME")
                    .filter(|value| !value.is_empty())
                    .map(PathBuf::from)
                    .or_else(|| Some(std::env::home_dir()?.join(".yai"))),
            }),
        }
    }

    /// Uses `home` for user settings and checkpoints. Only before the core is shared.
    pub fn with_home(mut self, home: PathBuf) -> Self {
        if let Some(inner) = Arc::get_mut(&mut self.inner) {
            inner.home = Some(home);
        }
        self
    }

    /// The local model in use, when the core started one.
    pub fn model(&self) -> Option<&LocalModel> {
        self.inner.model.as_ref()
    }

    fn start_session(&self, opts: SessionOpts) -> Result<SessionId, CoreError> {
        let project = if opts.workspace.is_empty() {
            None
        } else {
            let home = self.inner.home.as_deref();
            Some(Arc::new(agent::Project::open(&opts, home)?))
        };
        Ok(self.open_session(project))
    }

    fn open_session(&self, project: Option<Arc<agent::Project>>) -> SessionId {
        let mut sessions = self.inner.sessions();
        sessions.next += 1;
        let id = SessionId(format!("s{}", sessions.next));
        let session = Session {
            project,
            ..Session::default()
        };
        sessions.open.insert(id.clone(), session);
        id
    }

    fn subscribe(&self, id: &SessionId) -> mpsc::UnboundedReceiver<Event> {
        let (sender, receiver) = mpsc::unbounded();
        // For an unknown session the sender is dropped and the stream is empty.
        let _ = self
            .inner
            .with(id, |session| session.listeners.push(sender));
        receiver
    }

    /// Starts a turn and returns; what happens comes through the events.
    fn send(&self, id: SessionId, input: UserInput) -> Result<(), CoreError> {
        let mut sessions = self.inner.sessions();
        let session = sessions
            .open
            .get_mut(&id)
            .ok_or(CoreError::UnknownSession)?;
        if session.turn.is_some() {
            return Err(CoreError::Busy);
        }
        session.before_turn = session.history.len();
        if let Some(project) = &session.project
            && session.history.is_empty()
        {
            let prompt = project.system_prompt(&input.text);
            session.history.push(message(Role::System, prompt));
        }
        session.history.push(message(Role::User, input.text));
        let project = session.project.clone();
        let inner = self.inner.clone();
        // The lock is still held, so the turn cannot finish before it is recorded.
        session.turns += 1;
        let turn = session.turns;
        let task = tokio::spawn(run_turn(TurnGuard { inner, id, turn }, project));
        session.turn = Some((turn, task.abort_handle()));
        Ok(())
    }

    fn interrupt(&self, id: &SessionId) -> Result<(), CoreError> {
        let task = self.inner.with(id, |session| {
            // Whoever is waiting for an answer gets a refusal.
            session.approvals.clear();
            let (_, task) = session.turn.take()?;
            session.close_interrupted();
            session.emit(Event::Interrupted);
            Some(task)
        })?;
        // Outside the lock: the task's guard takes it when dropped.
        if let Some(task) = task {
            task.abort();
        }
        Ok(())
    }

    /// Asks the user about a tool call. The future ends with the answer; an
    /// interrupted or closed session answers no.
    pub fn request_approval(
        &self,
        id: &SessionId,
        call: ToolCall,
        summary: String,
        allow_always_pattern: Option<String>,
    ) -> Result<impl Future<Output = Decision> + Send + use<>, CoreError> {
        self.ask(id, None, call, summary, allow_always_pattern)
    }

    /// Like `request_approval`; with a turn, only while that turn is running,
    /// checked under the same lock that records the question.
    pub(crate) fn ask(
        &self,
        id: &SessionId,
        turn: Option<u64>,
        call: ToolCall,
        summary: String,
        allow_always_pattern: Option<String>,
    ) -> Result<impl Future<Output = Decision> + Send + use<>, CoreError> {
        let answer = self.inner.with(id, |session| {
            let (sender, receiver) = oneshot::channel();
            session.asked += 1;
            let request = ApprovalRequest {
                id: ApprovalId(session.asked.to_string()),
                call,
                summary,
                allow_always_pattern,
            };
            // A stale turn's sender is dropped, which answers no.
            if turn.is_none_or(|turn| session.is_running(turn)) {
                session.approvals.insert(request.id.clone(), sender);
                session.emit(Event::ApprovalNeeded { request });
            }
            receiver
        })?;
        Ok(async move { answer.await.unwrap_or(Decision::Deny { instruction: None }) })
    }

    fn respond_approval(
        &self,
        id: &SessionId,
        request: &ApprovalId,
        decision: Decision,
    ) -> Result<(), CoreError> {
        let waiting = self
            .inner
            .with(id, |session| session.approvals.remove(request))?
            .ok_or(CoreError::NoSuchApproval)?;
        // Nobody may be waiting any more; the answer is then moot.
        let _ = waiting.send(decision);
        Ok(())
    }

    /// Provisional: one question in a session of its own, answered in one piece.
    pub async fn chat_once(&self, text: &str) -> Result<String, CoreError> {
        let id = self.open_session(None);
        let mut events = self.subscribe(&id);
        self.send(id.clone(), UserInput { text: text.into() })?;
        let answer = loop {
            match events.next().await {
                Some(Event::Result { text, .. }) => break Ok(text),
                Some(Event::Error { message }) => break Err(CoreError::Turn(message)),
                Some(Event::Interrupted) => break Err(CoreError::Turn("interrupted".into())),
                Some(_) => {}
                None => break Err(CoreError::Turn("the turn ended early".into())),
            }
        };
        self.inner.sessions().open.remove(&id);
        answer
    }
}

impl Inner {
    fn token(&self, id: &SessionId, turn: u64, text: String) {
        let _ = self.with(id, |session| {
            if session.is_running(turn) {
                session.partial.push_str(&text);
                session.emit(Event::Token { text });
            }
        });
    }

    /// Closes a turn, unless an interrupt or a newer turn got there first.
    fn finish(&self, id: &SessionId, turn: u64, outcome: Result<(Usage, bool), String>) {
        let _ = self.with(id, |session| {
            if !session.is_running(turn) {
                return;
            }
            session.turn = None;
            match outcome {
                Ok((usage, truncated)) => {
                    let text = session.answer();
                    session.emit(Event::Result {
                        text,
                        usage,
                        truncated,
                    });
                }
                Err(message) => {
                    session.abandon();
                    session.emit(Event::Error { message });
                }
            }
        });
    }
}

/// Ends the turn even if its task panics, so no one waits forever.
struct TurnGuard {
    inner: Arc<Inner>,
    id: SessionId,
    turn: u64,
}

impl Drop for TurnGuard {
    fn drop(&mut self) {
        // Does nothing when the turn already ended.
        let crashed = Err("the turn stopped unexpectedly".into());
        self.inner.finish(&self.id, self.turn, crashed);
    }
}

async fn run_turn(guard: TurnGuard, project: Option<Arc<agent::Project>>) {
    let outcome = match project {
        Some(project) => agent::run(&guard, &project).await,
        None => stream_answer(&guard).await,
    };
    guard.inner.finish(&guard.id, guard.turn, outcome);
}

/// A plain answer, without tools. Returns the usage and whether it was cut short.
async fn stream_answer(guard: &TurnGuard) -> Result<(Usage, bool), String> {
    let request = ChatRequest {
        messages: guard
            .inner
            .with(&guard.id, |session| session.history.clone())
            .map_err(|error| error.to_string())?,
        ..ChatRequest::default()
    };
    let mut stream = guard
        .inner
        .backend
        .chat(request)
        .await
        .map_err(|error| error.to_string())?;
    let mut done = (Usage::default(), false);
    while let Some(chunk) = stream.next().await {
        match chunk.map_err(|error| error.to_string())? {
            ChatChunk::Token(text) => guard.inner.token(&guard.id, guard.turn, text),
            ChatChunk::Done { finish, usage } => done = (usage, finish == FinishReason::Length),
            // No tools are offered here, and thinking has no event of its own.
            ChatChunk::Reasoning(_) | ChatChunk::ToolCall(_) => {}
        }
    }
    Ok(done)
}

#[cfg(test)]
mod tests {
    use yai_inference::FakeBackend;

    use super::*;

    #[tokio::test]
    async fn a_task_that_outlived_its_turn_cannot_touch_the_next_one() {
        let core = Core::new(Arc::new(FakeBackend::default()));
        let id = core.open_session(None);
        core.send(id.clone(), UserInput { text: "um".into() })
            .expect("send");
        core.interrupt(&id).expect("interrupt");
        core.send(
            id.clone(),
            UserInput {
                text: "dois".into(),
            },
        )
        .expect("send");

        // The first turn, finishing late on another thread.
        core.inner.token(&id, 1, "velho".into());
        core.inner.finish(&id, 1, Err("tarde demais".into()));

        let state = core.inner.with(&id, |s| {
            (s.partial.clone(), s.history.len(), s.turn.is_some())
        });
        assert_eq!(state.expect("session"), (String::new(), 1, true));
    }
}
