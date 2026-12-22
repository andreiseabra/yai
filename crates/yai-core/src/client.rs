//! What every interface talks to, in process or over the network (`12-cli.md` §2).

use std::collections::BTreeMap;

use async_trait::async_trait;
use futures_util::StreamExt;
use futures_util::stream::BoxStream;
use yai_protocol::{
    Answer, ApprovalId, Decision, Event, PermissionMode, QuestionId, Session, SessionId,
    SessionOpts, UserInput,
};

use crate::{Core, CoreError};

#[async_trait]
pub trait CoreClient: Send + Sync {
    async fn start_session(&self, opts: SessionOpts) -> Result<SessionId, CoreError>;
    /// Picks up a saved session, with the mode, policy and rules to use now.
    async fn resume_session(
        &self,
        id: SessionId,
        opts: SessionOpts,
    ) -> Result<SessionId, CoreError>;
    /// Saved sessions, the most recently used first.
    async fn sessions(&self) -> Result<Vec<Session>, CoreError>;
    /// Starts a turn; its progress comes through `events`.
    async fn send(&self, id: SessionId, input: UserInput) -> Result<(), CoreError>;
    /// Events from now on, so subscribe before sending.
    fn events(&self, id: SessionId) -> BoxStream<'static, Event>;
    async fn respond_approval(
        &self,
        id: SessionId,
        request: ApprovalId,
        decision: Decision,
    ) -> Result<(), CoreError>;
    /// Answers the agent's question; the first valid answer wins.
    async fn respond_question(
        &self,
        id: SessionId,
        question: QuestionId,
        answers: BTreeMap<String, Answer>,
    ) -> Result<(), CoreError>;
    async fn set_mode(&self, id: SessionId, mode: PermissionMode) -> Result<(), CoreError>;

    async fn interrupt(&self, id: SessionId) -> Result<(), CoreError>;
}

/// The core running inside the interface's own process.
pub struct InProcess(pub Core);

#[async_trait]
impl CoreClient for InProcess {
    async fn start_session(&self, opts: SessionOpts) -> Result<SessionId, CoreError> {
        self.0.start_session(opts)
    }

    async fn resume_session(
        &self,
        id: SessionId,
        opts: SessionOpts,
    ) -> Result<SessionId, CoreError> {
        self.0.resume_session(id, opts)
    }

    async fn sessions(&self) -> Result<Vec<Session>, CoreError> {
        self.0.saved_sessions()
    }

    async fn send(&self, id: SessionId, input: UserInput) -> Result<(), CoreError> {
        self.0.send(id, input)
    }

    fn events(&self, id: SessionId) -> BoxStream<'static, Event> {
        self.0.subscribe(&id).boxed()
    }

    async fn respond_approval(
        &self,
        id: SessionId,
        request: ApprovalId,
        decision: Decision,
    ) -> Result<(), CoreError> {
        self.0.respond_approval(&id, &request, decision)
    }

    async fn respond_question(
        &self,
        id: SessionId,
        question: QuestionId,
        answers: BTreeMap<String, Answer>,
    ) -> Result<(), CoreError> {
        self.0.respond_question(&id, &question, answers)
    }

    async fn set_mode(&self, id: SessionId, mode: PermissionMode) -> Result<(), CoreError> {
        self.0.set_mode(&id, mode)
    }

    async fn interrupt(&self, id: SessionId) -> Result<(), CoreError> {
        self.0.interrupt(&id)
    }
}
