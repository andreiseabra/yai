//! The `llama-server` sidecar: the OpenAI API plus tokenization and prefix caching.

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::json;

use crate::openai::{Api, chat_body, decode, embed};
use crate::{BackendCaps, ChatRequest, ChatStream, InferenceBackend, InferenceError};

/// `llama-server` serves one model and ignores the name.
const MODEL: &str = "local";

pub struct LlamaServerBackend {
    api: Api,
    /// Asked before every request: a restart may move the server to another port.
    address: Box<dyn Fn() -> Option<String> + Send + Sync>,
    context: u32,
}

impl LlamaServerBackend {
    pub fn new(
        address: impl Fn() -> Option<String> + Send + Sync + 'static,
        api_key: &str,
        context: u32,
    ) -> Self {
        Self {
            api: Api::new(Some(api_key.into())),
            address: Box::new(address),
            context,
        }
    }

    fn base(&self) -> Result<String, InferenceError> {
        (self.address)().ok_or(InferenceError::Unavailable)
    }
}

#[async_trait]
impl InferenceBackend for LlamaServerBackend {
    async fn chat(&self, request: ChatRequest) -> Result<ChatStream, InferenceError> {
        let url = format!("{}/v1/chat/completions", self.base()?);
        let mut body = chat_body(MODEL, &request);
        body["cache_prompt"] = json!(true);
        Ok(decode(self.api.post(url, &body).await?))
    }

    async fn embed(&self, inputs: &[String]) -> Result<Vec<Vec<f32>>, InferenceError> {
        embed(&self.api, &self.base()?, MODEL, inputs).await
    }

    async fn tokenize(&self, text: &str) -> Result<Vec<u32>, InferenceError> {
        #[derive(Deserialize)]
        struct Tokens {
            tokens: Vec<u32>,
        }
        let url = format!("{}/tokenize", self.base()?);
        let answer: Tokens = self.api.post_json(url, &json!({ "content": text })).await?;
        Ok(answer.tokens)
    }

    fn capabilities(&self) -> BackendCaps {
        BackendCaps {
            context: Some(self.context),
            // Needs a projector file, which no profile loads yet.
            vision: false,
            native_tools: true,
            grammar: true,
        }
    }
}
