//! What every interface talks to, in process or over the network (`12-cli.md` §2).

use std::collections::BTreeMap;

use async_trait::async_trait;
use futures_util::StreamExt;
use futures_util::stream::BoxStream;
use yai_protocol::{
    Answer, ApprovalId, Decision, Event, Message, PermissionMode, QuestionId, Session, SessionId,
    SessionOpts, ToolResult, UserInput,
};

use crate::{ContextUse, Core, CoreError, PastTurn};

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
    /// A guess of what the user will ask next; dropping it cancels.
    async fn suggest(
        &self,
        id: SessionId,
        max_tokens: u32,
        forced: bool,
    ) -> Result<Option<String>, CoreError>;
    /// Turns the conversation into a summary now; the estimated tokens before
    /// and after, or `None` when there is nothing to gain.
    async fn compact(&self, id: SessionId) -> Result<Option<(u32, u32)>, CoreError>;
    /// How the window is being used.
    async fn context_use(&self, id: SessionId) -> Result<ContextUse, CoreError>;
    /// The project's files, for the user to mention.
    async fn files(&self, id: SessionId) -> Result<Vec<String>, CoreError>;
    /// Runs a command the user typed; dropping the future stops it.
    async fn shell(&self, id: SessionId, command: String) -> Result<ToolResult, CoreError>;
    async fn memory(&self, id: SessionId) -> Result<String, CoreError>;
    /// The custom agents of the session, one per line.
    async fn agents(&self, id: SessionId) -> Result<String, CoreError>;
    /// The MCP servers connected, one per line.
    async fn mcp(&self, id: SessionId) -> Result<String, CoreError>;
    async fn remember(&self, id: SessionId, text: String) -> Result<(), CoreError>;
    /// The conversation as its user saw it, to show a session picked up again.
    async fn history(&self, id: SessionId) -> Result<Vec<Message>, CoreError>;
    /// The user's messages that can be gone back to.
    async fn turns(&self, id: SessionId) -> Result<Vec<PastTurn>, CoreError>;
    /// Goes back to before message `index`, undoing file changes if `restore`.
    async fn rewind(&self, id: SessionId, index: usize, restore: bool)
    -> Result<String, CoreError>;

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
        self.0.connect_mcp(&id).await?;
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

    async fn suggest(
        &self,
        id: SessionId,
        max_tokens: u32,
        forced: bool,
    ) -> Result<Option<String>, CoreError> {
        self.0.suggest(&id, max_tokens, forced).await
    }

    async fn compact(&self, id: SessionId) -> Result<Option<(u32, u32)>, CoreError> {
        self.0.compact(&id).await
    }

    async fn context_use(&self, id: SessionId) -> Result<ContextUse, CoreError> {
        self.0.context_use(&id)
    }

    async fn files(&self, id: SessionId) -> Result<Vec<String>, CoreError> {
        self.0.files(&id).await
    }

    async fn shell(&self, id: SessionId, command: String) -> Result<ToolResult, CoreError> {
        self.0.shell(&id, command).await
    }

    async fn memory(&self, id: SessionId) -> Result<String, CoreError> {
        self.0.memory(&id)
    }

    async fn agents(&self, id: SessionId) -> Result<String, CoreError> {
        self.0.agents(&id)
    }

    async fn mcp(&self, id: SessionId) -> Result<String, CoreError> {
        self.0.mcp(&id).await
    }

    async fn remember(&self, id: SessionId, text: String) -> Result<(), CoreError> {
        self.0.remember(&id, &text)
    }

    async fn history(&self, id: SessionId) -> Result<Vec<Message>, CoreError> {
        self.0.history(&id)
    }

    async fn turns(&self, id: SessionId) -> Result<Vec<PastTurn>, CoreError> {
        self.0.turns(&id)
    }

    async fn rewind(
        &self,
        id: SessionId,
        index: usize,
        restore: bool,
    ) -> Result<String, CoreError> {
        self.0.rewind(&id, index, restore)
    }

    async fn interrupt(&self, id: SessionId) -> Result<(), CoreError> {
        self.0.interrupt(&id)
    }
}
