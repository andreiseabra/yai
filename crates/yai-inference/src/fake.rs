//! Scripted answers, so everything above the backend can be tested without a model.

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use futures_util::stream;
use yai_protocol::Usage;

use crate::{
    BackendCaps, ChatChunk, ChatRequest, ChatStream, FinishReason, InferenceBackend, InferenceError,
};

/// What the fake backend does with one request.
pub enum FakeReply {
    /// A whole answer. `Done` is added when absent.
    Answer(Vec<ChatChunk>),
    /// `chat` itself fails.
    Fail(InferenceError),
    /// Some chunks arrive and then the stream fails.
    Broken(Vec<ChatChunk>, InferenceError),
}

#[derive(Default)]
pub struct FakeBackend {
    script: Mutex<VecDeque<FakeReply>>,
    requests: Mutex<Vec<ChatRequest>>,
    cache_calls: Mutex<Vec<String>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl FakeBackend {
    /// One answer per expected request.
    pub fn new(answers: impl IntoIterator<Item = Vec<ChatChunk>>) -> Self {
        Self::replies(answers.into_iter().map(FakeReply::Answer))
    }

    pub fn replies(script: impl IntoIterator<Item = FakeReply>) -> Self {
        Self {
            script: Mutex::new(script.into_iter().collect()),
            requests: Mutex::default(),
            cache_calls: Mutex::default(),
        }
    }

    /// `save <name>` and `restore <name>`, in order.
    pub fn cache_calls(&self) -> Vec<String> {
        lock(&self.cache_calls).clone()
    }

    /// Every request received, in order.
    pub fn requests(&self) -> Vec<ChatRequest> {
        lock(&self.requests).clone()
    }
}

#[async_trait]
impl InferenceBackend for FakeBackend {
    async fn chat(&self, request: ChatRequest) -> Result<ChatStream, InferenceError> {
        lock(&self.requests).push(request);
        let reply = lock(&self.script)
            .pop_front()
            .ok_or(InferenceError::ScriptEnded)?;
        let mut chunks = match reply {
            FakeReply::Answer(chunks) => chunks,
            FakeReply::Fail(error) => return Err(error),
            FakeReply::Broken(chunks, error) => {
                let items = chunks.into_iter().map(Ok).chain([Err(error)]);
                return Ok(Box::pin(stream::iter(items.collect::<Vec<_>>())));
            }
        };
        if !matches!(chunks.last(), Some(ChatChunk::Done { .. })) {
            let calls = chunks.iter().any(|c| matches!(c, ChatChunk::ToolCall(_)));
            let finish = if calls {
                FinishReason::ToolCalls
            } else {
                FinishReason::Stop
            };
            chunks.push(ChatChunk::Done {
                finish,
                usage: Usage::default(),
            });
        }
        Ok(Box::pin(stream::iter(chunks.into_iter().map(Ok))))
    }

    async fn save_cache(&self, name: &str) -> Result<(), InferenceError> {
        lock(&self.cache_calls).push(format!("save {name}"));
        Ok(())
    }

    async fn restore_cache(&self, name: &str) -> Result<(), InferenceError> {
        lock(&self.cache_calls).push(format!("restore {name}"));
        Ok(())
    }

    /// Stable and cheap: one number per input, its length.
    async fn embed(&self, inputs: &[String]) -> Result<Vec<Vec<f32>>, InferenceError> {
        Ok(inputs.iter().map(|text| vec![text.len() as f32]).collect())
    }

    /// One token per word.
    async fn tokenize(&self, text: &str) -> Result<Vec<u32>, InferenceError> {
        Ok((0u32..)
            .zip(text.split_whitespace())
            .map(|(i, _)| i)
            .collect())
    }

    fn capabilities(&self) -> BackendCaps {
        BackendCaps {
            context: Some(8192),
            vision: false,
            native_tools: true,
            grammar: false,
        }
    }
}
