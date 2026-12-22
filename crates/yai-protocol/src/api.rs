//! Bodies of the server's HTTP API (`docs/plano/07-api-remota.md` §3).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{Answer, ApprovalId, Decision, PermissionMode, QuestionId, SessionId};

/// How the window is being used.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ContextUse {
    pub system: u32,
    pub conversation: u32,
    pub tool_results: u32,
    /// Where compaction starts; 0 when it never does.
    pub limit: u32,
    pub window: u32,
}

impl ContextUse {
    pub fn total(&self) -> u32 {
        self.system + self.conversation + self.tool_results
    }
}

/// A message of the user that can be gone back to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PastTurn {
    /// As typed, without what was attached to it.
    pub text: String,
    /// Files changed since it was sent.
    pub files: Vec<String>,
}

macro_rules! bodies {
    ($($(#[$doc:meta])* $name:ident { $($(#[$field_doc:meta])* $field:ident: $type:ty),* $(,)? })*) => {$(
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
        #[ts(export)]
        pub struct $name {
            $($(#[$field_doc])* pub $field: $type,)*
        }
    )*};
}

bodies! {
    /// The session that was started or resumed.
    SessionRef { id: SessionId }
    ApprovalResponse { request_id: ApprovalId, decision: Decision }
    QuestionResponse { question_id: QuestionId, answers: BTreeMap<String, Answer> }
    SetModeRequest { mode: PermissionMode }
    SuggestRequest { max_tokens: u32, forced: bool }
    SuggestResponse { suggestion: Option<String> }
    /// Estimated tokens before and after a compaction.
    CompactedSizes { before_tokens: u32, after_tokens: u32 }
    CompactResponse { sizes: Option<CompactedSizes> }
    FilesResponse { files: Vec<String> }
    ShellRequest { command: String }
    TextBody { text: String }
    RewindRequest { index: u32, restore: bool }
    /// The model the server runs.
    ModelStatus {
        id: String,
        /// The name shown to the user.
        name: String,
        context: u32,
        /// Whether its server is answering.
        ready: bool,
    }
    Health {
        version: String,
        model: Option<ModelStatus>,
        loading: bool,
        /// Why the model could not be loaded.
        error: Option<String>,
    }
    /// HMAC of the client's nonce: the server knows the token.
    HandshakeResponse { proof: String }
    /// The body of every refused request. `code` is stable, `message` is not.
    ApiError { code: String, message: String }
}
