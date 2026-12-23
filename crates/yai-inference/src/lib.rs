//! Inference backends (`docs/plano/01-arquitetura.md` §1).

mod fake;
mod llama;
mod openai;

use std::pin::Pin;

use async_trait::async_trait;
use futures_util::Stream;
use yai_protocol::{Message, ToolCall, ToolDefinition, Usage};

pub use fake::{FakeBackend, FakeReply};
pub use llama::LlamaServerBackend;
pub use openai::OpenAiCompatBackend;

#[derive(Debug, thiserror::Error)]
pub enum InferenceError {
    #[error("the model server is not available")]
    Unavailable,
    #[error("could not reach the model server: {0}")]
    Connection(String),
    #[error("the model server answered {status}: {body}")]
    Status { status: u16, body: String },
    #[error("the model server reported an error: {0}")]
    Server(String),
    #[error("the answer was cut off before it finished")]
    Truncated,
    #[error("unexpected answer from the model server: {0}")]
    Protocol(String),
    #[error("the model called {name} with arguments that are not a JSON object")]
    InvalidToolCall { name: String },
    #[error("this backend does not support {0}")]
    Unsupported(&'static str),
    #[error("the fake backend has no scripted answer left")]
    ScriptEnded,
}

#[derive(Debug, Clone, Default)]
pub struct ChatRequest {
    /// Append-only between turns, so the server can reuse its cache.
    pub messages: Vec<Message>,
    pub tools: Vec<ToolDefinition>,
    pub max_tokens: Option<u32>,
    pub temperature: Option<f32>,
    /// The answer must be JSON following this schema.
    pub response_schema: Option<serde_json::Value>,
    /// Answer at once, for short side requests.
    pub no_thinking: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FinishReason {
    Stop,
    Length,
    ToolCalls,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ChatChunk {
    Token(String),
    /// Thinking, kept apart from the answer.
    Reasoning(String),
    /// A complete call; fragments are joined before it is emitted.
    ToolCall(ToolCall),
    /// A call still being written, so that a long one is not silence: sent when
    /// its name is known, when its target is, and as the arguments grow.
    ToolCallDelta {
        index: u32,
        name: String,
        /// The path or command, once it was written whole.
        target: Option<String>,
        /// Bytes of arguments so far.
        chars: usize,
    },
    /// Always the last chunk of a successful answer.
    Done {
        finish: FinishReason,
        usage: Usage,
    },
}

/// Dropping the stream cancels the generation.
pub type ChatStream = Pin<Box<dyn Stream<Item = Result<ChatChunk, InferenceError>> + Send>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackendCaps {
    /// Largest context, when the backend knows it.
    pub context: Option<u32>,
    pub vision: bool,
    pub native_tools: bool,
    pub grammar: bool,
}

#[async_trait]
pub trait InferenceBackend: Send + Sync {
    async fn chat(&self, request: ChatRequest) -> Result<ChatStream, InferenceError>;
    async fn embed(&self, inputs: &[String]) -> Result<Vec<Vec<f32>>, InferenceError>;
    /// Waits until requests can be answered.
    async fn ready(&self) -> Result<(), InferenceError> {
        Ok(())
    }

    /// Puts what the server has computed for the last conversation on disk under
    /// `name`, so that reopening it does not compute it again.
    async fn save_cache(&self, _name: &str) -> Result<(), InferenceError> {
        Ok(())
    }

    /// The opposite; nothing saved under `name` is not an error.
    async fn restore_cache(&self, _name: &str) -> Result<(), InferenceError> {
        Ok(())
    }

    /// Exact token ids, for counting.
    async fn tokenize(&self, text: &str) -> Result<Vec<u32>, InferenceError>;
    fn capabilities(&self) -> BackendCaps;
}
