//! Core library: sessions, agent wiring and permissions.

mod client;
mod local;
pub mod permissions;

use std::collections::HashMap;
use std::future::Future;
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
            }),
        }
    }

    /// The local model in use, when the core started one.
    pub fn model(&self) -> Option<&LocalModel> {
        self.inner.model.as_ref()
    }

    fn start_session(&self, _opts: SessionOpts) -> SessionId {
        let mut sessions = self.inner.sessions();
        sessions.next += 1;
        let id = SessionId(format!("s{}", sessions.next));
        sessions.open.insert(id.clone(), Session::default());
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
        session.history.push(message(Role::User, input.text));
        let request = ChatRequest {
            messages: session.history.clone(),
            ..ChatRequest::default()
        };
        let inner = self.inner.clone();
        // The lock is still held, so the turn cannot finish before it is recorded.
        session.turns += 1;
        let turn = session.turns;
        let task = tokio::spawn(run_turn(TurnGuard { inner, id, turn }, request));
        session.turn = Some((turn, task.abort_handle()));
        Ok(())
    }

    fn interrupt(&self, id: &SessionId) -> Result<(), CoreError> {
        let task = self.inner.with(id, |session| {
            // Whoever is waiting for an answer gets a refusal.
            session.approvals.clear();
            let (_, task) = session.turn.take()?;
            if session.partial.is_empty() {
                session.rewind();
            } else {
                session.answer();
            }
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
        let answer = self.inner.with(id, |session| {
            let (sender, receiver) = oneshot::channel();
            session.asked += 1;
            let request = ApprovalRequest {
                id: ApprovalId(session.asked.to_string()),
                call,
                summary,
                allow_always_pattern,
            };
            session.approvals.insert(request.id.clone(), sender);
            session.emit(Event::ApprovalNeeded { request });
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
        let id = self.start_session(SessionOpts::default());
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
                    session.rewind();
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

async fn run_turn(guard: TurnGuard, request: ChatRequest) {
    let outcome = stream_answer(&guard, request).await;
    guard.inner.finish(&guard.id, guard.turn, outcome);
}

/// Returns the usage and whether the answer was cut short.
async fn stream_answer(guard: &TurnGuard, request: ChatRequest) -> Result<(Usage, bool), String> {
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
            // No tools are offered yet, and thinking has no event of its own.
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
        let id = core.start_session(SessionOpts::default());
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
