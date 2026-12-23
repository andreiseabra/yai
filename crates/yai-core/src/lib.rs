//! Core library: sessions, agent wiring and permissions.

mod activity;
mod agent;
pub mod audit;
mod client;
mod compact;
pub mod config;
mod elicit;
pub mod extensions;
mod guarded;
mod history;
mod input;
mod local;
mod manage;
mod map;
pub mod mask;
mod mcp;
mod memory;
pub mod models;
pub mod permissions;
pub mod policy;
mod reviewer;
pub mod serve;
mod sessions;
mod suggest;
pub mod workflow;

use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use futures_channel::{mpsc, oneshot};
use futures_util::StreamExt;
use futures_util::stream::BoxStream;
use tokio::task::AbortHandle;
use yai_inference::{ChatRequest, FinishReason, InferenceBackend};
use yai_protocol::{
    ApprovalId, ApprovalRequest, Decision, Event, Message, OnQuestion, PermissionMode, QuestionId,
    QuestionRequest, Role, SessionId, SessionOpts, ToolCall, ToolCallId, ToolResult, Usage,
    UserInput,
};

pub use client::{CoreClient, InProcess};
pub use input::{Attachment, Existing};
pub use local::{
    Calibration, Loaded, Loader, LocalModel, LocalOptions, ModelServer, Tuning, calibrate,
    calibration_candidates, fastest, has_model, pick_model, save_tuning,
};
pub use sessions::SessionError;
pub use yai_inference::ChatChunk;
pub use yai_protocol::{ContextUse, PastTurn};

#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("unknown session")]
    UnknownSession,
    #[error("the session is still answering")]
    Busy,
    #[error(
        "the attached files do not fit in the model's context (about {needed} tokens, room for {room}): attach fewer or smaller files"
    )]
    TooLarge { needed: usize, room: usize },
    /// The same, as a server said it.
    #[error("{0}")]
    Attachments(String),
    #[error("the model is not loaded yet: send the files again once it is")]
    ModelLoading,
    #[error("there is no approval waiting with this id")]
    NoSuchApproval,
    #[error("there is no question waiting with this id")]
    NoSuchQuestion,
    #[error("invalid answer: {0}")]
    InvalidAnswer(String),
    #[error(transparent)]
    Session(#[from] SessionError),
    #[error("full access is turned off by the policy of this machine")]
    FullAccessDisabled,
    #[error("invalid permission rule: {0}")]
    Rule(String),
    #[error("could not open the project: {0}")]
    Project(String),
    /// Said by a server, or about reaching it.
    #[error("{0}")]
    Remote(String),
    #[error("the model failed: {0}")]
    Turn(String),
    #[error("no model installed; the one for this machine is {suggested}")]
    NoModel { suggested: String },
    #[error("llama-server was not found")]
    NoServer,
    #[error("the model of this core cannot be exchanged")]
    NotSwitchable,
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
    /// Where a project's conversation is kept.
    transcript: Option<sessions::Transcript>,
    history: Vec<Message>,
    listeners: Vec<mpsc::UnboundedSender<Event>>,
    /// The running turn, if any, and its number: an aborted task only stops at its
    /// next await, so on another thread it may still run beside the next turn.
    turn: Option<(u64, AbortHandle)>,
    turns: u64,
    /// Length of the history when the turn began.
    before_turn: usize,
    /// Compaction is not retried before the history reaches this length.
    compact_again: usize,
    /// The user's messages, to go back to.
    marks: Vec<input::Mark>,
    /// What goes with the next message: shell output and new memories.
    notes: Vec<String>,
    /// Those that went with the last message.
    sent_notes: Vec<String>,
    /// Answer received so far, kept if the turn is interrupted.
    partial: String,
    /// Questions waiting for the user.
    approvals: HashMap<ApprovalId, oneshot::Sender<Decision>>,
    asked: u64,
    /// The agent's question, while it waits for the user.
    question: Option<Pending>,
    /// An answer the turn has not written yet: an interrupt must not lose it.
    answered: Option<(ToolCallId, String)>,
    /// Sent while a turn ran, for its next step.
    queued: Vec<(String, Vec<Attachment>)>,
    /// Tokens the server last counted in the window; 0 when unknown.
    real_tokens: u32,
    /// This turn called tools or took a queued message: it is never rewound,
    /// whatever a compaction did to the history since.
    worked: bool,
}

/// More waiting than this is not someone typing.
const QUEUE: usize = 20;

struct Pending {
    request: QuestionRequest,
    reply: Reply,
}

enum Reply {
    /// A running turn waits for it.
    Turn(oneshot::Sender<yai_agent::Answers>),
    /// Asked before the program closed: answering starts a turn.
    Saved(ToolCallId),
}

impl Session {
    fn emit(&mut self, event: Event) {
        self.listeners
            .retain(|listener| listener.unbounded_send(event.clone()).is_ok());
    }

    /// No turn running and nothing waiting for the user.
    pub(crate) fn idle(&self) -> bool {
        self.turn.is_none() && self.question.is_none()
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
        let mut notes = std::mem::take(&mut self.sent_notes);
        notes.append(&mut self.notes);
        self.notes = notes;
    }

    /// Appends what was queued, each message telling the listeners.
    fn deliver_queued(&mut self) {
        if self.queued.is_empty() {
            return;
        }
        for (text, attachments) in std::mem::take(&mut self.queued) {
            self.worked = true;
            let sent = input::compose(self, &text, &attachments);
            self.history.push(message(Role::User, sent));
            let attachments = attachments
                .iter()
                .filter_map(|attachment| match attachment {
                    Attachment::Upload { name, .. } => Some(history::clean_name(name)),
                    _ => None,
                })
                .collect();
            self.emit(Event::UserMessage { text, attachments });
        }
        self.save();
    }

    fn drop_queued(&mut self) {
        if self.queued.is_empty() {
            return;
        }
        let messages = self.queued.drain(..).map(|(text, _)| text).collect();
        self.emit(Event::QueuedDropped { messages });
    }

    fn cancel_question(&mut self) {
        if let Some(pending) = self.question.take() {
            let question_id = pending.request.question_id;
            self.emit(Event::QuestionCancelled { question_id });
        }
    }

    /// The call of `ask_user` still without a result, and where it is.
    fn open_question(&self) -> Option<(usize, &ToolCall)> {
        let start = self
            .history
            .iter()
            .rposition(|m| !m.tool_calls.is_empty())?;
        let call = self.history[start].tool_calls.iter().find(|call| {
            call.name == "ask_user"
                && !self.history[start..]
                    .iter()
                    .any(|m| m.tool_call_id.as_ref() == Some(&call.id))
        })?;
        Some((start, call))
    }

    /// The same for a question before and after a restart, and for no other.
    fn question_id(&self, session: &SessionId) -> QuestionId {
        let (at, call) = self
            .open_question()
            .map(|(at, call)| (at, call.id.0.as_str()))
            .unwrap_or_default();
        QuestionId(format!("{}-{at}-{call}", session.0))
    }

    /// Asks a question left without result again.
    fn restore_question(&mut self, session: &SessionId) {
        let id = self.question_id(session);
        let Some((_, call)) = self.open_question() else {
            return;
        };
        if let Ok(questions) = yai_agent::questions::parse(&call.arguments) {
            self.question = Some(Pending {
                request: QuestionRequest {
                    question_id: id,
                    questions,
                },
                reply: Reply::Saved(call.id.clone()),
            });
        }
    }

    /// Writes what changed. The turn goes on if the disk does not cooperate.
    fn save(&mut self) {
        if let Some(transcript) = &mut self.transcript
            && let Err(error) = transcript.sync(&self.history)
        {
            tracing::warn!("could not save the session: {error}");
        }
    }

    /// Whether this turn already called tools: that happened and must be kept.
    fn used_tools(&self) -> bool {
        self.worked
            || self
                .history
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
            // The one being asked again still gets its answer.
            .filter(|id| {
                !matches!(&self.question, Some(Pending { reply: Reply::Saved(asked), .. }) if asked == id)
            })
            .filter(|id| {
                !self.history[start..]
                    .iter()
                    .any(|m| m.tool_call_id.as_ref() == Some(id))
            })
            .collect();
        for id in pending {
            let content = match self.answered.take() {
                Some((call, answer)) if call == id => answer,
                other => {
                    self.answered = other;
                    why.into()
                }
            };
            let mut result = message(Role::Tool, content);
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
        attachments: Vec::new(),
    }
}

#[derive(Default)]
struct Sessions {
    next: u64,
    open: HashMap<SessionId, Session>,
}

/// How long saving or restoring a prompt cache may take.
const SLOT_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

struct Inner {
    backend: Arc<dyn InferenceBackend>,
    sessions: Mutex<Sessions>,
    /// One resume at a time, so a second one finds the first.
    resuming: Mutex<()>,
    /// Keeps the local server running while its model is in use.
    runtime: Mutex<Runtime>,
    /// Present when the model can be exchanged.
    switch: Option<Switch>,
    /// The session whose cache is in the server's slot.
    slot: Mutex<Option<SessionId>>,
    changing_slot: tokio::sync::Mutex<()>,
    /// Overrides the profile's compaction point.
    compact_at: OnceLock<u32>,
    /// Overrides the profile's budget for the repository map.
    map_tokens: OnceLock<usize>,
    /// Shared with every project's commands, to end them on leaving.
    closing: yai_tools::Closing,
    /// Yai's own folder: user settings and checkpoints.
    home: Option<PathBuf>,
}

/// The model in use, and what is being done to it.
#[derive(Default)]
struct Runtime {
    model: Option<LocalModel>,
    /// Why the last load gave up.
    error: Option<String>,
    busy: Option<Task>,
    calibration: Option<Result<Calibration, (String, String)>>,
}

struct Switch {
    loader: Arc<dyn Loader>,
    deferred: Arc<local::Deferred>,
    describe: fn(CoreError) -> String,
}

/// Work that keeps the model away for a while.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Task {
    Loading,
    Calibrating,
}

/// The agent's core. Cheap to clone; clones share the sessions.
#[derive(Clone)]
pub struct Core {
    inner: Arc<Inner>,
}

impl Inner {
    fn runtime(&self) -> MutexGuard<'_, Runtime> {
        self.runtime.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn model(&self) -> Option<LocalModel> {
        self.runtime().model.clone()
    }

    fn repo_map_tokens(&self) -> usize {
        let of_model = || self.model().map_or(0, |m| m.repo_map_tokens);
        self.map_tokens.get().copied().unwrap_or_else(of_model)
    }

    /// The next request to the model is this session's.
    fn touch_slot(&self, id: &SessionId) {
        *self.slot.lock().unwrap_or_else(PoisonError::into_inner) = Some(id.clone());
    }

    fn slot_owner(&self) -> Option<SessionId> {
        self.slot
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    async fn save_slot(&self, id: &SessionId) {
        let saving = self.backend.save_cache(&id.0);
        match tokio::time::timeout(SLOT_WAIT, saving).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => tracing::debug!(%error, "could not save the prompt cache"),
            Err(_) => tracing::debug!("the server is busy: the prompt cache was not saved"),
        }
    }

    /// Keeps the previous session's cache and brings this one's back. It is only
    /// a cache: any failure just means computing the prompt again.
    async fn take_slot(&self, id: &SessionId) {
        // One change of hands at a time.
        let _one = self.changing_slot.lock().await;
        let before = self.slot_owner();
        if before.as_ref() != Some(id) {
            if let Some(before) = before {
                self.save_slot(&before).await;
            }
            // Cut short below, what is in the slot is nobody's.
            *self.slot.lock().unwrap_or_else(PoisonError::into_inner) = None;
            let restoring = self.backend.restore_cache(&id.0);
            match tokio::time::timeout(SLOT_WAIT, restoring).await {
                Ok(Ok(())) => {}
                Ok(Err(error)) => tracing::debug!(%error, "could not restore the prompt cache"),
                Err(_) => tracing::debug!("restoring the prompt cache took too long"),
            }
        }
        self.touch_slot(id);
    }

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
        Self::build(backend)
    }

    fn build(backend: Arc<dyn InferenceBackend>) -> Self {
        Self {
            inner: Arc::new(Inner {
                backend,
                sessions: Mutex::default(),
                resuming: Mutex::default(),
                slot: Mutex::default(),
                map_tokens: OnceLock::new(),
                compact_at: OnceLock::new(),
                changing_slot: tokio::sync::Mutex::default(),
                runtime: Mutex::default(),
                switch: None,
                closing: yai_tools::Closing::default(),
                home: std::env::var_os("YAI_HOME")
                    .map(PathBuf::from)
                    .filter(|folder| folder.is_absolute())
                    .or_else(yai_tools::user_home),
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

    /// Sends a map of about `tokens` with the first request of each session.
    pub fn with_repo_map(self, tokens: usize) -> Self {
        let _ = self.inner.map_tokens.set(tokens);
        self
    }

    /// The local model in use, when the core started one.
    pub fn model(&self) -> Option<LocalModel> {
        self.inner.model()
    }

    fn runtime(&self) -> MutexGuard<'_, Runtime> {
        self.inner.runtime()
    }

    fn set_model(&self, model: LocalModel) {
        self.runtime().model = Some(model);
    }

    /// Stops the turns and every command, the ones left in the background too,
    /// and waits up to `within` for them to be gone. The core runs no command
    /// after this: call it only when leaving.
    pub async fn shutdown(&self, within: std::time::Duration) {
        self.inner.closing.close();
        let (ids, projects): (Vec<SessionId>, Vec<Arc<agent::Project>>) = {
            let sessions = self.inner.sessions();
            let projects = sessions.open.values().filter_map(|s| s.project.clone());
            (sessions.open.keys().cloned().collect(), projects.collect())
        };
        for id in &ids {
            // The session was there a moment ago.
            let _ = self.interrupt(id);
        }
        let closing = self.inner.closing.clone();
        let ended = async move {
            let killed = tokio::task::spawn_blocking(move || {
                for project in projects {
                    project.workspace().kill_jobs();
                }
            });
            if let Err(error) = killed.await {
                tracing::warn!(%error, "could not stop the background commands");
            }
            while closing.running() > 0 {
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
        };
        if tokio::time::timeout(within, ended).await.is_err() {
            tracing::warn!("some commands did not stop in time");
        }
    }

    /// Saves the last conversation's cache: call it once before leaving. Gives
    /// up after a while, so that leaving never hangs.
    pub async fn save_cache(&self) {
        if let Some(id) = self.inner.slot_owner() {
            self.inner.save_slot(&id).await;
        }
    }

    pub fn load_error(&self) -> Option<String> {
        self.runtime().error.clone()
    }

    fn start_session(&self, opts: SessionOpts) -> Result<SessionId, CoreError> {
        if opts.workspace.is_empty() {
            return Ok(self.open_session(Session::default(), None));
        }
        let home = self.home()?;
        let mut project =
            agent::Project::open(&opts, Some(home))?.closed_by(self.inner.closing.clone());
        let id = self.new_id();
        // A relative path would mean another folder the next time.
        let workspace = project.root().to_string_lossy().into_owned();
        let session = sessions::new_session(id.clone(), workspace, opts.mode, opts.language);
        let transcript = sessions::Transcript::create(home, &session)?;
        project.as_session(&id);
        let open = Session {
            project: Some(Arc::new(project)),
            transcript: Some(transcript),
            ..Session::default()
        };
        Ok(self.open_session(open, Some(id)))
    }

    /// Picks up a saved session. The caller chooses the mode: a permissive one
    /// does not come back by itself.
    fn resume_session(&self, id: SessionId, opts: SessionOpts) -> Result<SessionId, CoreError> {
        let _one = self
            .inner
            .resuming
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Ok(project) = self.inner.with(&id, |session| session.project.clone()) {
            if let Some(project) = project {
                self.reopen(&id, &project, opts)?;
            }
            return Ok(id);
        }
        let home = self.home()?;
        let (saved, history, transcript) = sessions::Transcript::open(home, &id)?;
        // The folder and the language are the session's; the rest is the caller's.
        let opts = SessionOpts {
            workspace: saved.workspace,
            language: saved.language,
            ..opts
        };
        let mut project =
            agent::Project::open(&opts, Some(home))?.closed_by(self.inner.closing.clone());
        project.as_session(&id);
        let mut session = Session {
            project: Some(Arc::new(project)),
            transcript: Some(transcript),
            history,
            ..Session::default()
        };
        // What a crash left behind: calls without results, a question without answer.
        session.restore_question(&id);
        session.before_turn = session
            .history
            .iter()
            .rposition(|m| m.role == Role::User)
            .unwrap_or_default();
        session.answer_pending_calls(
            "interrupted: the program stopped; it may have run partly, check before repeating",
        );
        while session
            .history
            .last()
            .is_some_and(|m| matches!(m.role, Role::User | Role::System))
        {
            session.history.pop();
        }
        session.save();
        Ok(self.open_session(session, Some(id)))
    }

    /// A session still open takes the mode and rules of whoever picks it up
    /// now: what an earlier caller allowed does not carry over.
    fn reopen(
        &self,
        id: &SessionId,
        current: &agent::Project,
        opts: SessionOpts,
    ) -> Result<(), CoreError> {
        // A turn stopped at a question is picked up as it is: it keeps its
        // project, the new mode decides what is still to come, and the question
        // is asked again.
        allowed(opts.mode)?;
        let waiting = self.inner.with(id, |session| {
            let request = session.question.as_ref().map(|p| p.request.clone());
            let (Some(_), Some(request)) = (&session.turn, request) else {
                return false;
            };
            current.set_mode(opts.mode);
            session.emit(Event::QuestionRequested { request });
            true
        })?;
        if waiting {
            return Ok(());
        }
        let opts = SessionOpts {
            workspace: current.root().to_string_lossy().into_owned(),
            language: current.language(),
            ..opts
        };
        let mut project =
            agent::Project::open(&opts, Some(self.home()?))?.closed_by(self.inner.closing.clone());
        project.as_session(id);
        self.inner.with(id, |session| {
            // The running turn keeps the permissions it started with.
            if session.turn.is_some() {
                return Err(CoreError::Busy);
            }
            session.project = Some(Arc::new(project));
            Ok(())
        })?
    }

    /// Saved sessions, the most recently used first.
    fn saved_sessions(&self) -> Result<Vec<yai_protocol::Session>, CoreError> {
        Ok(sessions::list(self.home()?)?)
    }

    fn home(&self) -> Result<&std::path::Path, CoreError> {
        self.inner
            .home
            .as_deref()
            .ok_or_else(|| CoreError::Project("there is no home directory".into()))
    }

    fn new_id(&self) -> SessionId {
        let mut sessions = self.inner.sessions();
        sessions.next += 1;
        sessions::new_id(sessions.next)
    }

    fn open_session(&self, session: Session, id: Option<SessionId>) -> SessionId {
        let id = id.unwrap_or_else(|| self.new_id());
        self.inner
            .sessions()
            .open
            .entry(id.clone())
            .or_insert(session);
        id
    }

    /// Stops a running turn nobody is watching. A question waits for whoever
    /// comes back.
    pub fn abandon(&self, id: &SessionId) {
        let running = self
            .inner
            .with(id, |s| s.turn.is_some() && s.question.is_none());
        if running.unwrap_or(false) {
            // The session was there a moment ago.
            let _ = self.interrupt(id);
        }
    }

    fn subscribe(&self, id: &SessionId) -> mpsc::UnboundedReceiver<Event> {
        let (sender, receiver) = mpsc::unbounded();
        // For an unknown session the sender is dropped and the stream is empty.
        let _ = self.inner.with(id, |session| {
            if let Some(pending) = &session.question {
                let request = pending.request.clone();
                let _ = sender.unbounded_send(Event::QuestionRequested { request });
            }
            session.listeners.push(sender);
        });
        receiver
    }

    /// Starts a turn and returns; what happens comes through the events.
    fn send(&self, id: SessionId, input: UserInput) -> Result<(), CoreError> {
        self.send_attached(id, input, &[])
    }

    /// `send`, with what goes along without being typed.
    pub fn send_attached(
        &self,
        id: SessionId,
        input: UserInput,
        attachments: &[Attachment],
    ) -> Result<(), CoreError> {
        let mut sessions = self.inner.sessions();
        let session = sessions
            .open
            .get_mut(&id)
            .ok_or(CoreError::UnknownSession)?;
        if session.turn.is_some() {
            return Err(CoreError::Busy);
        }
        self.start_turn(session, id, input, attachments)
    }

    /// Like `send_attached`, but while a turn runs the message waits for its
    /// next step. True when it was queued.
    pub fn send_or_queue(
        &self,
        id: SessionId,
        input: UserInput,
        attachments: &[Attachment],
    ) -> Result<bool, CoreError> {
        let mut sessions = self.inner.sessions();
        let session = sessions
            .open
            .get_mut(&id)
            .ok_or(CoreError::UnknownSession)?;
        if session.turn.is_none() {
            return self
                .start_turn(session, id, input, attachments)
                .map(|()| false);
        }
        if session.queued.len() >= QUEUE {
            return Err(CoreError::Busy);
        }
        self.fits(session, &input.text, attachments)?;
        session.queued.push((input.text, attachments.to_vec()));
        Ok(true)
    }

    fn start_turn(
        &self,
        session: &mut Session,
        id: SessionId,
        input: UserInput,
        attachments: &[Attachment],
    ) -> Result<(), CoreError> {
        self.fits(session, &input.text, attachments)?;
        // Moving on leaves a question from before without an answer.
        session.cancel_question();
        session.answer_pending_calls("the user did not answer and sent a new message instead");
        session.before_turn = session.history.len();
        session.worked = false;
        if let Some(project) = &session.project
            && session.history.is_empty()
        {
            let prompt = project.system_prompt(&input.text);
            session.history.push(message(Role::System, prompt));
        }
        let sent = input::compose(session, &input.text, attachments);
        session.history.push(message(Role::User, sent));
        // The first message is still to receive the map: it is saved with it.
        let waits = self.inner.repo_map_tokens() > 0 || self.inner.model().is_none();
        if !(waits && session.project.is_some() && session.history.len() == 2) {
            session.save();
        }
        self.spawn_turn(session, id);
        Ok(())
    }

    /// Refuses attached files the window has no room for, before anything
    /// changes. Older messages can be summarised; this one goes whole.
    fn fits(
        &self,
        session: &Session,
        text: &str,
        attachments: &[Attachment],
    ) -> Result<(), CoreError> {
        let block = input::uploaded(session, text, attachments);
        let window = self
            .inner
            .backend
            .capabilities()
            .context
            .or_else(|| self.inner.model().map(|model| model.context))
            .unwrap_or_default() as usize;
        if block.is_empty() {
            return Ok(());
        }
        if window == 0 {
            // A local model not loaded yet: nothing to measure against. Any
            // other backend that says no window is left to refuse by itself.
            return match self.inner.switch {
                Some(_) => Err(CoreError::ModelLoading),
                None => Ok(()),
            };
        }
        let system = match (session.history.first(), &session.project) {
            (Some(first), _) if first.role == Role::System => first.content.len(),
            (None, Some(project)) => project.system_prompt(text).len(),
            _ => 0,
        };
        // Three bytes to a token, to err on the safe side, and a quarter of
        // the window left for the tools and the answer.
        let needed = (system + text.len() + block.len()) / 3;
        let room = window / 4 * 3;
        if needed > room {
            return Err(CoreError::TooLarge { needed, room });
        }
        Ok(())
    }

    fn interrupt(&self, id: &SessionId) -> Result<(), CoreError> {
        let task = self.inner.with(id, |session| {
            // Whoever is waiting for an answer gets a refusal.
            session.approvals.clear();
            let saved = matches!(
                &session.question,
                Some(Pending {
                    reply: Reply::Saved(_),
                    ..
                })
            );
            session.cancel_question();
            // Asked before a restart: no turn is running to close it.
            if saved {
                session.answer_pending_calls("interrupted by the user before answering");
                session.save();
            }
            let (_, task) = session.turn.take()?;
            session.drop_queued();
            session.close_interrupted();
            session.save();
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

    /// The mode of the calls not yet decided, and the one a saved session is
    /// listed with.
    fn set_mode(&self, id: &SessionId, mode: PermissionMode) -> Result<(), CoreError> {
        allowed(mode)?;
        let open = self.inner.with(id, |session| {
            if let Some(project) = &session.project {
                project.set_mode(mode);
            }
        });
        let saved = self.save_mode(id, mode);
        match (open, saved) {
            (Ok(()), Ok(())) => Ok(()),
            // Open without a project: there is nothing saved to change.
            (Ok(()), Err(CoreError::Session(SessionError::Unknown))) => Ok(()),
            (Ok(()), Err(error)) => {
                tracing::warn!("could not save the mode: {error}");
                Ok(())
            }
            (Err(_), Ok(())) => Ok(()),
            (Err(unknown), Err(_)) => Err(unknown),
        }
    }

    fn respond_question(
        &self,
        id: &SessionId,
        question: &QuestionId,
        answers: yai_agent::Answers,
    ) -> Result<(), CoreError> {
        let mut sessions = self.inner.sessions();
        let session = sessions.open.get_mut(id).ok_or(CoreError::UnknownSession)?;
        let pending = session
            .question
            .as_ref()
            .filter(|pending| pending.request.question_id == *question)
            .ok_or(CoreError::NoSuchQuestion)?;
        yai_agent::questions::validate(&pending.request.questions, &answers)
            .map_err(CoreError::InvalidAnswer)?;
        let Some(Pending { request, reply }) = session.question.take() else {
            return Err(CoreError::NoSuchQuestion);
        };
        session.emit(Event::QuestionAnswered {
            question_id: request.question_id,
            answers: answers.clone(),
        });
        match reply {
            // Nobody may be waiting any more; the answer is then moot.
            Reply::Turn(waiting) => {
                session.answered = session
                    .open_question()
                    .map(|(_, call)| (call.id.clone(), yai_agent::questions::result(&answers)));
                drop(waiting.send(answers));
            }
            Reply::Saved(call) => {
                session.worked = true;
                let content = yai_agent::questions::result(&answers);
                let mut result = message(Role::Tool, content.clone());
                result.tool_call_id = Some(call.clone());
                session.history.push(result);
                session.save();
                session.emit(Event::ToolResult {
                    result: ToolResult {
                        diff: None,
                        call_id: call,
                        content,
                        is_error: false,
                    },
                });
                self.spawn_turn(session, id.clone());
            }
        }
        Ok(())
    }

    /// The lock is held by the caller, so the turn cannot finish before it is
    /// recorded.
    fn spawn_turn(&self, session: &mut Session, id: SessionId) {
        let project = session.project.clone();
        let inner = self.inner.clone();
        session.turns += 1;
        let turn = session.turns;
        let task = tokio::spawn(run_turn(TurnGuard { inner, id, turn }, project));
        session.turn = Some((turn, task.abort_handle()));
    }

    /// Whether some session has a turn running.
    pub fn answering(&self) -> bool {
        self.inner
            .sessions()
            .open
            .values()
            .any(|session| session.turn.is_some())
    }

    /// A bare answer of the model, without session or tools, to measure it.
    pub async fn generate(
        &self,
        prompt: &str,
        max_tokens: u32,
    ) -> Result<BoxStream<'static, Result<ChatChunk, yai_inference::InferenceError>>, CoreError>
    {
        let request = ChatRequest {
            messages: vec![message(Role::User, prompt.into())],
            max_tokens: Some(max_tokens),
            ..ChatRequest::default()
        };
        self.inner
            .backend
            .chat(request)
            .await
            .map_err(|e| CoreError::Turn(e.to_string()))
    }

    /// One question about a folder, for another program: it only reads, asks
    /// nobody, starts no MCP server and leaves no saved session. Dropping the
    /// future stops the turn.
    pub async fn ask_unattended(&self, folder: &str, text: &str) -> Result<String, CoreError> {
        let opts = SessionOpts {
            workspace: folder.to_owned(),
            mode: PermissionMode::DontAsk,
            on_question: OnQuestion::Skip,
            deny: ["Edit", "Shell", "Mcp", "Task"].map(String::from).to_vec(),
            ..SessionOpts::default()
        };
        let project =
            agent::Project::open(&opts, Some(self.home()?))?.closed_by(self.inner.closing.clone());
        project.unattended();
        let session = Session {
            project: Some(Arc::new(project)),
            ..Session::default()
        };
        let asked = Asked {
            core: self,
            id: self.open_session(session, None),
        };
        let mut events = self.subscribe(&asked.id);
        self.send_attached(asked.id.clone(), UserInput { text: text.into() }, &[])?;
        while let Some(event) = events.next().await {
            match event {
                Event::Result { text, .. } => return Ok(text),
                Event::Error { message, .. } => return Err(CoreError::Turn(message)),
                Event::Interrupted => break,
                _ => {}
            }
        }
        Err(CoreError::Turn("the turn ended early".into()))
    }

    /// Provisional: one question in a session of its own, answered in one piece.
    pub async fn chat_once(&self, text: &str) -> Result<String, CoreError> {
        let id = self.open_session(Session::default(), None);
        let mut events = self.subscribe(&id);
        self.send(id.clone(), UserInput { text: text.into() })?;
        let answer = loop {
            match events.next().await {
                Some(Event::Result { text, .. }) => break Ok(text),
                Some(Event::Error { message, .. }) => break Err(CoreError::Turn(message)),
                Some(Event::Interrupted) => break Err(CoreError::Turn("interrupted".into())),
                Some(_) => {}
                None => break Err(CoreError::Turn("the turn ended early".into())),
            }
        };
        self.inner.sessions().open.remove(&id);
        answer
    }
}

/// Stops and forgets the session of a question, however it ends.
struct Asked<'a> {
    core: &'a Core,
    id: SessionId,
}

impl Drop for Asked<'_> {
    fn drop(&mut self) {
        // Nothing to stop once the turn is over.
        let _ = self.core.interrupt(&self.id);
        self.core.inner.sessions().open.remove(&self.id);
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
    fn finish(self: &Arc<Self>, id: &SessionId, turn: u64, outcome: Outcome) {
        let _ = self.with(id, |session| {
            if !session.is_running(turn) {
                return;
            }
            session.turn = None;
            match outcome {
                Ok((usage, truncated)) => {
                    let text = session.answer();
                    session.save();
                    session.emit(Event::Result {
                        text,
                        usage,
                        truncated,
                    });
                    // Queued after the last step looked: a turn of its own.
                    if !session.queued.is_empty() {
                        session.deliver_queued();
                        let core = Core {
                            inner: self.clone(),
                        };
                        core.spawn_turn(session, id.clone());
                    }
                }
                Err((code, message)) => {
                    session.abandon();
                    session.save();
                    session.drop_queued();
                    session.emit(Event::Error {
                        message,
                        code: code.into(),
                    });
                }
            }
        });
    }
}

/// Usage and whether the answer was cut short, or a code and why it failed.
type Outcome = Result<(Usage, bool), (&'static str, String)>;

/// Ends the turn even if its task panics, so no one waits forever.
struct TurnGuard {
    inner: Arc<Inner>,
    id: SessionId,
    turn: u64,
}

impl Drop for TurnGuard {
    fn drop(&mut self) {
        // A turn dropped while asking is the program closing: what is saved stays
        // as it is, so the question comes back.
        if self
            .inner
            .with(&self.id, |s| s.question.is_some())
            .unwrap_or(false)
        {
            return;
        }
        // Does nothing when the turn already ended.
        let crashed = Err(("turn_failed", "the turn stopped unexpectedly".into()));
        self.inner.finish(&self.id, self.turn, crashed);
    }
}

async fn run_turn(guard: TurnGuard, project: Option<Arc<agent::Project>>) {
    guard.inner.take_slot(&guard.id).await;
    let outcome = match project {
        Some(project) => {
            map::attach(&guard, &project).await;
            agent::run(&guard, &project).await
        }
        None => stream_answer(&guard).await,
    };
    guard.inner.finish(&guard.id, guard.turn, outcome);
}

/// A plain answer, without tools. Returns the usage and whether it was cut short.
async fn stream_answer(guard: &TurnGuard) -> Outcome {
    let request = ChatRequest {
        messages: guard
            .inner
            .with(&guard.id, |session| session.history.clone())
            .map_err(|error| ("unknown_session", error.to_string()))?,
        ..ChatRequest::default()
    };
    guard.inner.touch_slot(&guard.id);
    let mut stream = guard.inner.backend.chat(request).await.map_err(failed)?;
    let mut done = (Usage::default(), false);
    while let Some(chunk) = stream.next().await {
        match chunk.map_err(failed)? {
            ChatChunk::Token(text) => guard.inner.token(&guard.id, guard.turn, text),
            ChatChunk::Done { finish, usage } => done = (usage, finish == FinishReason::Length),
            // No tools are offered here, and thinking has no event of its own.
            ChatChunk::Reasoning(_) | ChatChunk::ToolCall(_) | ChatChunk::ToolCallDelta { .. } => {}
        }
    }
    Ok(done)
}

fn failed(error: yai_inference::InferenceError) -> (&'static str, String) {
    let error = yai_agent::AgentError::from(error);
    (error.code(), error.to_string())
}

/// The machine's policy comes before any mode the user asks for.
fn allowed(mode: PermissionMode) -> Result<(), CoreError> {
    if mode == PermissionMode::FullAccess && policy::full_access_disabled() {
        return Err(CoreError::FullAccessDisabled);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use yai_inference::FakeBackend;

    use super::*;

    #[test]
    fn a_turn_that_did_something_is_not_rewound() {
        // As a compaction leaves it: the calls are in the summary.
        let history = vec![
            message(Role::System, "s".into()),
            message(Role::User, "<summary>".into()),
            message(Role::Assistant, "ok".into()),
            message(Role::User, "faça".into()),
        ];
        for stopped in [true, false] {
            let mut session = Session {
                history: history.clone(),
                before_turn: 3,
                worked: true,
                ..Session::default()
            };
            match stopped {
                true => session.close_interrupted(),
                false => session.abandon(),
            }
            assert_eq!(session.history.len(), 4);
        }
    }

    #[tokio::test]
    async fn a_task_that_outlived_its_turn_cannot_touch_the_next_one() {
        let core = Core::new(Arc::new(FakeBackend::default()));
        let id = core.open_session(Session::default(), None);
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
        core.inner
            .finish(&id, 1, Err(("turn_failed", "tarde demais".into())));

        let state = core.inner.with(&id, |s| {
            (s.partial.clone(), s.history.len(), s.turn.is_some())
        });
        assert_eq!(state.expect("session"), (String::new(), 1, true));
    }
}
