//! What every interface talks to, in process or over the network (`12-cli.md` §2).

use async_trait::async_trait;
use futures_util::StreamExt;
use futures_util::stream::BoxStream;
use yai_protocol::{ApprovalId, Decision, Event, SessionId, SessionOpts, UserInput};

use crate::{Core, CoreError};

#[async_trait]
pub trait CoreClient: Send + Sync {
    async fn start_session(&self, opts: SessionOpts) -> Result<SessionId, CoreError>;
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
    async fn interrupt(&self, id: SessionId) -> Result<(), CoreError>;
}

/// The core running inside the interface's own process.
pub struct InProcess(pub Core);

#[async_trait]
impl CoreClient for InProcess {
    async fn start_session(&self, opts: SessionOpts) -> Result<SessionId, CoreError> {
        Ok(self.0.start_session(opts))
    }

    async fn send(&self, id: SessionId, input: UserInput) -> Result<(), CoreError> {
        self.0.send(id, input)
    }

    fn events(&self, id: SessionId) -> BoxStream<'static, Event> {
        self.0.subscribe(&id).boxed()
    }

    async fn respond_approval(
        &self,
        _id: SessionId,
        _request: ApprovalId,
        _decision: Decision,
    ) -> Result<(), CoreError> {
        // Nothing asks for approval until there are tools.
        Err(CoreError::NoSuchApproval)
    }

    async fn interrupt(&self, id: SessionId) -> Result<(), CoreError> {
        self.0.interrupt(&id)
    }
}
