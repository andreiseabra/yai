//! Shared API types.
//!
//! These are the wire types used between the core, the server and every client.
//! Running `cargo test -p yai-protocol` regenerates their TypeScript bindings.

mod api;
mod markdown;
pub use api::*;
pub use markdown::*;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

macro_rules! ids {
    ($($(#[$doc:meta])* $name:ident),* $(,)?) => {$(
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
        #[ts(export)]
        pub struct $name(pub String);
    )*};
}

ids! {
    /// Identifies a session.
    SessionId,
    /// Identifies one tool call, linking it to its result.
    ToolCallId,
    /// Identifies a pending approval request.
    ApprovalId,
    /// Identifies a set of questions waiting for the user.
    QuestionId,
}

/// What happens when the agent asks and the session says nobody may be there
/// (`docs/plano/15-interacao-guiada.md` §1.5).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum OnQuestion {
    /// Wait for the user.
    #[default]
    Ask,
    /// End the turn.
    Fail,
    /// Take the first option, which is the recommended one.
    First,
    /// Tell the model the user skipped.
    Skip,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum QuestionKind {
    #[default]
    Choice,
    Text,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct QuestionOption {
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub description: Option<String>,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct Question {
    pub id: String,
    /// Short tag shown beside the question.
    pub header: String,
    pub question: String,
    #[serde(default)]
    pub kind: QuestionKind,
    #[serde(default)]
    pub multi_select: bool,
    #[serde(default)]
    pub options: Vec<QuestionOption>,
    #[serde(default = "yes")]
    pub allow_other: bool,
    /// Ghost text for a text question.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub suggested: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct QuestionRequest {
    pub question_id: QuestionId,
    pub questions: Vec<Question>,
}

/// The answer to one question.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Answer {
    pub selected: Vec<String>,
    pub other_text: Option<String>,
    pub skipped: bool,
}

/// How much the agent may do without asking (`docs/plano/10-permissoes.md` §2).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum PermissionMode {
    Plan,
    #[default]
    Manual,
    AcceptEdits,
    Auto,
    DontAsk,
    FullAccess,
}

/// What a permission rule does; evaluated as deny, then ask, then allow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum PermissionRule {
    Allow,
    Ask,
    Deny,
}

/// The user's answer to an approval request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "decision", rename_all = "snake_case")]
#[ts(export)]
pub enum Decision {
    AllowOnce,
    /// Allow and remember exactly `pattern`.
    AllowAlways {
        pattern: String,
    },
    /// Deny, optionally telling the agent what to do instead.
    Deny {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        instruction: Option<String>,
    },
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub enum Language {
    #[default]
    #[serde(rename = "pt-BR")]
    PtBr,
    #[serde(rename = "en")]
    En,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Session {
    pub id: SessionId,
    /// Root directory the agent is confined to.
    pub workspace: String,
    pub mode: PermissionMode,
    pub language: Language,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub title: Option<String>,
    /// Milliseconds since the Unix epoch.
    pub created_at_ms: u64,
    /// The user keeps it at the top of the list.
    #[serde(default)]
    pub pinned: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Role {
    System,
    User,
    Assistant,
    Tool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Message {
    pub role: Role,
    pub content: String,
    /// Calls requested by an assistant message.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<ToolCall>>", optional)]
    pub tool_calls: Vec<ToolCall>,
    /// The call a tool message answers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub tool_call_id: Option<ToolCallId>,
    /// Names of the files the user attached. Only in a conversation's history,
    /// where `content` is what was typed, without them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<String>>", optional)]
    pub attachments: Vec<String>,
}

/// A tool as advertised to the model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ToolDefinition {
    pub name: String,
    pub description: String,
    /// Strict JSON Schema of the arguments.
    #[ts(type = "unknown")]
    pub input_schema: Value,
    pub default_permission: PermissionRule,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ToolCall {
    pub id: ToolCallId,
    pub name: String,
    #[ts(type = "unknown")]
    pub arguments: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ToolResult {
    pub call_id: ToolCallId,
    pub content: String,
    pub is_error: bool,
    /// What an edit changed, as a unified diff, for the user's screen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub diff: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ApprovalRequest {
    pub id: ApprovalId,
    pub call: ToolCall,
    /// One line describing the action, in the session language.
    pub summary: String,
    /// Rule offered as "don't ask again"; absent when it cannot be shown exactly.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub allow_always_pattern: Option<String>,
}

/// Token counts of one turn.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Usage {
    pub input: u64,
    pub output: u64,
    pub reasoning: u64,
    /// Of `input`, how many the server already had from before.
    #[serde(default)]
    pub cached: u64,
    /// Time the server spent reading what was new, in milliseconds.
    #[serde(default)]
    pub prompt_ms: u64,
    /// Time it spent writing, in milliseconds.
    #[serde(default)]
    pub output_ms: u64,
}

impl std::ops::AddAssign for Usage {
    fn add_assign(&mut self, other: Self) {
        self.input = self.input.saturating_add(other.input);
        self.output = self.output.saturating_add(other.output);
        self.reasoning = self.reasoning.saturating_add(other.reasoning);
        self.cached = self.cached.saturating_add(other.cached);
        self.prompt_ms = self.prompt_ms.saturating_add(other.prompt_ms);
        self.output_ms = self.output_ms.saturating_add(other.output_ms);
    }
}

/// How to open a session.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SessionOpts {
    /// Root directory the agent is confined to.
    pub workspace: String,
    #[serde(default)]
    pub mode: PermissionMode,
    #[serde(default)]
    pub language: Language,
    #[serde(default)]
    pub on_question: OnQuestion,
    /// Permission rules of this session, such as `Shell(cargo test *)`.
    #[serde(default)]
    pub allow: Vec<String>,
    #[serde(default)]
    pub deny: Vec<String>,
    /// JSON Schema the final answer of each turn must follow.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "unknown")]
    pub output_schema: Option<Value>,
}

/// What the user sends to start a turn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct UserInput {
    pub text: String,
}

/// What a session emits while it runs; one JSON object per line in `stream-json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum Event {
    Token {
        text: String,
    },
    /// The model thinking, apart from its answer.
    Reasoning {
        text: String,
    },
    ToolCall {
        call: ToolCall,
    },
    /// A call the model is still writing: its `tool_call` comes when whole.
    ToolPreparing {
        /// Which call of this answer.
        index: u32,
        name: String,
        /// The path or command, once known.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        target: Option<String>,
        /// Bytes of arguments written so far.
        chars: u32,
    },
    /// The answer being written is asked for again: what was streamed of it,
    /// text and calls being written, is not part of the conversation.
    Discarded,
    /// A message sent while a turn ran has joined the conversation.
    UserMessage {
        text: String,
        /// Names of the attached files.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[ts(as = "Option<Vec<String>>", optional)]
        attachments: Vec<String>,
    },
    /// Queued messages that will not be sent: the turn was cancelled or failed.
    QueuedDropped {
        messages: Vec<String>,
    },
    ToolResult {
        result: ToolResult,
    },
    /// After each answer of the model, for the status bar.
    Progress {
        /// Tokens the conversation now takes in the context window.
        context_tokens: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        tokens_per_second: Option<u32>,
    },
    /// The conversation became a summary to fit the window (estimated tokens).
    Compacted {
        before_tokens: u32,
        after_tokens: u32,
    },
    ApprovalNeeded {
        request: ApprovalRequest,
    },
    /// A rule or the mode refused a call without asking anyone.
    PermissionDenied {
        call: ToolCall,
    },
    QuestionRequested {
        request: QuestionRequest,
    },
    QuestionAnswered {
        question_id: QuestionId,
        /// By the id of each question.
        answers: std::collections::BTreeMap<String, Answer>,
    },
    /// Interrupted, dropped, or with nobody to answer.
    QuestionCancelled {
        question_id: QuestionId,
    },
    /// The turn finished.
    Result {
        text: String,
        usage: Usage,
        /// The answer stopped at the token or context limit.
        #[serde(default)]
        truncated: bool,
    },
    /// The user stopped the turn.
    Interrupted,
    Error {
        message: String,
        /// Stable, for the interface to translate.
        #[serde(default)]
        code: String,
    },
}
