//! What a server asks of the user while one of its tools runs.

use std::sync::{Arc, Mutex, PoisonError};

use rmcp::model::{
    ClientCapabilities, ElicitRequestParams, ElicitResult, ElicitationAction,
    ElicitationCapability, FormElicitationCapability, Implementation, InitializeRequestParams,
    UrlElicitationCapability,
};
use rmcp::service::{RequestContext, RoleClient};
use rmcp::{ClientHandler, ErrorData};
use serde_json::Value;
use tokio::sync::{mpsc, oneshot};

#[derive(Debug, Clone, PartialEq)]
pub enum Request {
    /// Values for the properties of a JSON Schema.
    Form { message: String, schema: Value },
    /// A page to be opened by the user.
    Url { message: String, url: String },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    Accept(Option<Value>),
    Decline,
    Cancel,
}

pub(crate) type Asking = (Request, oneshot::Sender<Reply>);

/// Where the requests go; empty outside a call, when nobody is asked.
#[derive(Clone, Default)]
pub(crate) struct Handler {
    pub(crate) asker: Arc<Mutex<Option<mpsc::Sender<Asking>>>>,
}

impl Handler {
    pub(crate) fn set(&self, asker: Option<mpsc::Sender<Asking>>) {
        *self.asker.lock().unwrap_or_else(PoisonError::into_inner) = asker;
    }

    async fn ask(&self, request: Request) -> Reply {
        let asker = self
            .asker
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let Some(asker) = asker else {
            return Reply::Cancel;
        };
        let (sender, answer) = oneshot::channel();
        if asker.send((request, sender)).await.is_err() {
            return Reply::Cancel;
        }
        answer.await.unwrap_or(Reply::Cancel)
    }
}

impl ClientHandler for Handler {
    fn get_info(&self) -> InitializeRequestParams {
        let mut elicitation = ElicitationCapability::default();
        elicitation.form = Some(FormElicitationCapability::default());
        elicitation.url = Some(UrlElicitationCapability::default());
        let mut capabilities = ClientCapabilities::default();
        capabilities.elicitation = Some(elicitation);
        InitializeRequestParams::new(
            capabilities,
            Implementation::new("yai", env!("CARGO_PKG_VERSION")),
        )
    }

    async fn create_elicitation(
        &self,
        request: ElicitRequestParams,
        _: RequestContext<RoleClient>,
    ) -> Result<ElicitResult, ErrorData> {
        let request = match request {
            ElicitRequestParams::FormElicitationParams {
                message,
                requested_schema,
                ..
            } => serde_json::to_value(requested_schema)
                .ok()
                .map(|schema| Request::Form { message, schema }),
            ElicitRequestParams::UrlElicitationParams { message, url, .. } => {
                Some(Request::Url { message, url })
            }
            _ => None,
        };
        let reply = match request {
            Some(request) => self.ask(request).await,
            None => Reply::Decline,
        };
        let (action, content) = match reply {
            Reply::Accept(content) => (ElicitationAction::Accept, content),
            Reply::Decline => (ElicitationAction::Decline, None),
            Reply::Cancel => (ElicitationAction::Cancel, None),
        };
        let mut result = ElicitResult::new(action);
        result.content = content;
        Ok(result)
    }
}
