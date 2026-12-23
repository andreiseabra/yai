//! Any server speaking the OpenAI chat API, streamed as server-sent events.

use std::collections::{BTreeMap, VecDeque};
use std::time::Duration;

use async_trait::async_trait;
use futures_util::stream;
use http_body_util::{BodyExt, Full};
use hyper::body::{Bytes, Incoming};
use hyper::header::{AUTHORIZATION, CONTENT_TYPE};
use hyper::{Request, Response};
use hyper_rustls::{HttpsConnector, HttpsConnectorBuilder};
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use yai_protocol::{Message, Role, ToolCall, ToolCallId, ToolDefinition, Usage};

use crate::{
    BackendCaps, ChatChunk, ChatRequest, ChatStream, FinishReason, InferenceBackend, InferenceError,
};

/// A server that never ends a line would otherwise grow the buffer without limit.
const MAX_LINE: usize = 8 << 20;
const MAX_ERROR_BODY: usize = 2000;

type HttpClient = Client<HttpsConnector<HttpConnector>, Full<Bytes>>;

// rustls deprecates its ring provider for lacking post-quantum key exchange; the
// replacement needs extra build tools on Windows.
#[allow(deprecated)]
fn http_client() -> Result<HttpClient, InferenceError> {
    let mut tcp = HttpConnector::new();
    tcp.enforce_http(false);
    tcp.set_connect_timeout(Some(Duration::from_secs(10)));
    let connector = HttpsConnectorBuilder::new()
        .with_provider_and_platform_verifier(rustls::crypto::ring::default_provider())
        .map_err(|error| InferenceError::Connection(error.to_string()))?
        .https_or_http()
        .enable_http1()
        .wrap_connector(tcp);
    Ok(Client::builder(TokioExecutor::new()).build(connector))
}

/// The message with its causes: hyper's own only says that connecting failed.
fn describe(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut cause = error.source();
    while let Some(error) = cause {
        text = format!("{text}: {error}");
        cause = error.source();
    }
    text
}

pub(crate) struct Api {
    client: Result<HttpClient, String>,
    key: Option<String>,
}

impl Api {
    pub(crate) fn new(key: Option<String>) -> Self {
        Self {
            client: http_client().map_err(|error| error.to_string()),
            key,
        }
    }

    pub(crate) async fn post(
        &self,
        url: String,
        body: &impl Serialize,
    ) -> Result<Response<Incoming>, InferenceError> {
        let connection = |e: &dyn std::error::Error| InferenceError::Connection(describe(e));
        let client = self
            .client
            .as_ref()
            .map_err(|error| InferenceError::Connection(error.clone()))?;
        let body = serde_json::to_vec(body).map_err(|e| connection(&e))?;
        let mut request = Request::post(url).header(CONTENT_TYPE, "application/json");
        if let Some(key) = &self.key {
            request = request.header(AUTHORIZATION, format!("Bearer {key}"));
        }
        let request = request
            .body(Full::new(Bytes::from(body)))
            .map_err(|e| connection(&e))?;
        let response = client.request(request).await.map_err(|e| connection(&e))?;
        let status = response.status();
        if status.is_success() {
            return Ok(response);
        }
        let body = read_all(response).await.unwrap_or_default();
        Err(InferenceError::Status {
            status: status.as_u16(),
            body: String::from_utf8_lossy(&body)
                .chars()
                .take(MAX_ERROR_BODY)
                .collect(),
        })
    }

    pub(crate) async fn post_json<T: for<'de> Deserialize<'de>>(
        &self,
        url: String,
        body: &impl Serialize,
    ) -> Result<T, InferenceError> {
        let body = read_all(self.post(url, body).await?).await?;
        serde_json::from_slice(&body).map_err(|e| InferenceError::Protocol(e.to_string()))
    }
}

async fn read_all(response: Response<Incoming>) -> Result<Bytes, InferenceError> {
    let body = response.into_body().collect().await;
    Ok(body
        .map_err(|e| InferenceError::Connection(e.to_string()))?
        .to_bytes())
}

fn wire_message(message: &Message) -> Value {
    let role = match message.role {
        Role::System => "system",
        Role::User => "user",
        Role::Assistant => "assistant",
        Role::Tool => "tool",
    };
    let mut wire = json!({ "role": role, "content": message.content });
    if !message.tool_calls.is_empty() {
        wire["tool_calls"] = message
            .tool_calls
            .iter()
            .map(|call| {
                json!({
                    "id": call.id.0,
                    "type": "function",
                    "function": { "name": call.name, "arguments": call.arguments.to_string() },
                })
            })
            .collect();
    }
    if let Some(id) = &message.tool_call_id {
        wire["tool_call_id"] = json!(id.0);
    }
    wire
}

fn wire_tool(tool: &ToolDefinition) -> Value {
    json!({
        "type": "function",
        "function": {
            "name": tool.name,
            "description": tool.description,
            "parameters": tool.input_schema,
        },
    })
}

pub(crate) fn chat_body(model: &str, request: &ChatRequest) -> Value {
    let mut body = json!({
        "model": model,
        "messages": request.messages.iter().map(wire_message).collect::<Vec<_>>(),
        "stream": true,
        "stream_options": { "include_usage": true },
    });
    if !request.tools.is_empty() {
        body["tools"] = request.tools.iter().map(wire_tool).collect();
        // llama-server allows only one call per answer unless told otherwise.
        body["parallel_tool_calls"] = json!(true);
    }
    if let Some(schema) = &request.response_schema {
        body["response_format"] = json!({
            "type": "json_schema",
            "json_schema": { "name": "answer", "strict": true, "schema": schema },
        });
    }
    if let Some(max_tokens) = request.max_tokens {
        body["max_tokens"] = json!(max_tokens);
    }
    if request.no_thinking {
        body["chat_template_kwargs"] = json!({ "enable_thinking": false });
    }
    if let Some(temperature) = request.temperature {
        body["temperature"] = json!(temperature);
    }
    body
}

#[derive(Deserialize)]
struct Event {
    #[serde(default)]
    choices: Vec<Choice>,
    usage: Option<WireUsage>,
    timings: Option<Timings>,
    error: Option<Value>,
}

#[derive(Deserialize)]
struct Choice {
    #[serde(default)]
    delta: Delta,
    finish_reason: Option<String>,
}

#[derive(Deserialize, Default)]
struct Delta {
    content: Option<String>,
    reasoning_content: Option<String>,
    /// What some other servers call it.
    reasoning: Option<String>,
    tool_calls: Option<Vec<CallDelta>>,
}

#[derive(Deserialize)]
struct CallDelta {
    index: Option<u32>,
    id: Option<String>,
    function: Option<FunctionDelta>,
}

#[derive(Deserialize)]
struct FunctionDelta {
    name: Option<String>,
    arguments: Option<String>,
}

/// What `llama-server` adds to the OpenAI format.
#[derive(Deserialize)]
struct Timings {
    #[serde(default)]
    cache_n: u64,
    #[serde(default)]
    prompt_ms: f64,
    #[serde(default)]
    predicted_ms: f64,
}

#[derive(Deserialize)]
struct WireUsage {
    #[serde(default)]
    prompt_tokens: u64,
    #[serde(default)]
    completion_tokens: u64,
    completion_tokens_details: Option<CompletionDetails>,
}

#[derive(Deserialize)]
struct CompletionDetails {
    #[serde(default)]
    reasoning_tokens: u64,
}

#[derive(Default)]
struct PartialCall {
    id: String,
    name: String,
    arguments: String,
    /// What was last told about it: whether with a target, and how long.
    told: Option<(bool, usize)>,
}

/// Arguments grown by this many bytes are told again.
const TOLD_EVERY: usize = 2048;

/// The path or command of arguments still being written, once it is whole.
/// It is near the start, so only that is looked at.
fn target(arguments: &str) -> Option<String> {
    let start = arguments.get(..arguments.floor_char_boundary(600))?;
    ["\"path\"", "\"cmd\""].iter().find_map(|key| {
        let after = &start[start.find(key)? + key.len()..];
        let value = after.trim_start().strip_prefix(':')?.trim_start();
        let mut read = serde_json::Deserializer::from_str(value).into_iter::<String>();
        read.next()?
            .ok()
            .map(|text| text.chars().take(200).collect())
    })
}

/// Turns the bytes of an event stream into chunks.
#[derive(Default)]
struct Decoder {
    buffer: Vec<u8>,
    calls: BTreeMap<u32, PartialCall>,
    finish: Option<FinishReason>,
    usage: Usage,
    ready: VecDeque<Result<ChatChunk, InferenceError>>,
    ended: bool,
}

impl Decoder {
    fn feed(&mut self, bytes: &[u8]) {
        self.buffer.extend_from_slice(bytes);
        while !self.ended {
            let Some(end) = self.buffer.iter().position(|&b| b == b'\n') else {
                break;
            };
            let line: Vec<u8> = self.buffer.drain(..=end).collect();
            self.line(String::from_utf8_lossy(&line).trim());
        }
        if self.buffer.len() > MAX_LINE {
            self.fail(InferenceError::Protocol("line too long".into()));
        }
    }

    fn line(&mut self, line: &str) {
        let Some(data) = line.strip_prefix("data:").map(str::trim) else {
            return;
        };
        if data == "[DONE]" {
            return self.complete();
        }
        let event: Event = match serde_json::from_str(data) {
            Ok(event) => event,
            Err(error) => return self.fail(InferenceError::Protocol(error.to_string())),
        };
        if let Some(error) = event.error {
            let message = error["message"].as_str().map(str::to_owned);
            return self.fail(InferenceError::Server(
                message.unwrap_or_else(|| error.to_string()),
            ));
        }
        // They come in the same event or in different ones.
        if let Some(usage) = event.usage {
            self.usage.input = usage.prompt_tokens;
            self.usage.output = usage.completion_tokens;
            self.usage.reasoning = usage
                .completion_tokens_details
                .map_or(0, |d| d.reasoning_tokens);
        }
        if let Some(timings) = event.timings {
            self.usage.cached = timings.cache_n;
            // Never negative, and a fraction of a millisecond says nothing.
            self.usage.prompt_ms = timings.prompt_ms as u64;
            self.usage.output_ms = timings.predicted_ms as u64;
        }
        for choice in event.choices {
            let delta = choice.delta;
            let reasoning = delta.reasoning_content.or(delta.reasoning);
            if let Some(text) = reasoning.filter(|t| !t.is_empty()) {
                self.ready.push_back(Ok(ChatChunk::Reasoning(text)));
            }
            if let Some(text) = delta.content.filter(|t| !t.is_empty()) {
                self.ready.push_back(Ok(ChatChunk::Token(text)));
            }
            for part in delta.tool_calls.unwrap_or_default() {
                let id = part.id.unwrap_or_default();
                // Without an index, a new id is what marks the next call.
                let index = part
                    .index
                    .unwrap_or_else(|| match self.calls.last_key_value() {
                        Some((&last, call)) if id.is_empty() || call.id == id => last,
                        Some((&last, _)) => last + 1,
                        None => 0,
                    });
                let call = self.calls.entry(index).or_default();
                // Some servers repeat the id and name on every fragment.
                if call.id.is_empty() {
                    call.id = id;
                }
                if let Some(function) = part.function {
                    if call.name.is_empty() {
                        call.name = function.name.unwrap_or_default();
                    }
                    call.arguments
                        .push_str(function.arguments.as_deref().unwrap_or_default());
                }
                if call.name.is_empty() {
                    continue;
                }
                let chars = call.arguments.len();
                let found = match call.told {
                    Some((true, at)) if chars < at + TOLD_EVERY => continue,
                    _ => target(&call.arguments),
                };
                if let Some((had, at)) = call.told
                    && chars < at + TOLD_EVERY
                    && (had || found.is_none())
                {
                    continue;
                }
                call.told = Some((found.is_some(), chars));
                self.ready.push_back(Ok(ChatChunk::ToolCallDelta {
                    index,
                    name: call.name.clone(),
                    target: found,
                    chars,
                }));
            }
            if let Some(reason) = choice.finish_reason {
                self.finish = Some(match reason.as_str() {
                    "length" => FinishReason::Length,
                    "tool_calls" => FinishReason::ToolCalls,
                    _ => FinishReason::Stop,
                });
            }
        }
    }

    /// The server said it is done, or closed after giving a finish reason.
    fn complete(&mut self) {
        let Some(finish) = self.finish else {
            return self.fail(InferenceError::Truncated);
        };
        // At the token limit the last call may be half written: that is the limit's
        // doing, not a mistake of the model, so it is dropped.
        let cut = finish == FinishReason::Length;
        for (index, call) in std::mem::take(&mut self.calls) {
            let arguments = if call.arguments.trim().is_empty() && !cut {
                Some(json!({}))
            } else {
                serde_json::from_str(&call.arguments)
                    .ok()
                    .filter(Value::is_object)
            };
            let Some(arguments) = arguments else {
                if cut {
                    continue;
                }
                return self.fail(InferenceError::InvalidToolCall { name: call.name });
            };
            let id = if call.id.is_empty() {
                format!("call_{index}")
            } else {
                call.id
            };
            self.ready.push_back(Ok(ChatChunk::ToolCall(ToolCall {
                id: ToolCallId(id),
                name: call.name,
                arguments,
            })));
        }
        self.ready.push_back(Ok(ChatChunk::Done {
            finish,
            usage: self.usage,
        }));
        self.ended = true;
    }

    fn fail(&mut self, error: InferenceError) {
        self.ready.push_back(Err(error));
        self.ended = true;
    }
}

/// The body is owned by the stream, so dropping the stream closes the connection.
pub(crate) fn decode(response: Response<Incoming>) -> ChatStream {
    let state = (response.into_body(), Decoder::default());
    Box::pin(stream::unfold(
        state,
        |(mut body, mut decoder)| async move {
            loop {
                if let Some(item) = decoder.ready.pop_front() {
                    return Some((item, (body, decoder)));
                }
                if decoder.ended {
                    return None;
                }
                match body.frame().await {
                    Some(Ok(frame)) => {
                        if let Some(bytes) = frame.data_ref() {
                            decoder.feed(bytes);
                        }
                    }
                    Some(Err(_)) | None => decoder.complete(),
                }
            }
        },
    ))
}

#[derive(Deserialize)]
struct Embeddings {
    data: Vec<Embedding>,
}

#[derive(Deserialize)]
struct Embedding {
    index: usize,
    embedding: Vec<f32>,
}

pub(crate) async fn embed(
    api: &Api,
    base: &str,
    model: &str,
    inputs: &[String],
) -> Result<Vec<Vec<f32>>, InferenceError> {
    let body = json!({ "model": model, "input": inputs });
    let mut answer: Embeddings = api
        .post_json(format!("{base}/v1/embeddings"), &body)
        .await?;
    if answer.data.len() != inputs.len() {
        return Err(InferenceError::Protocol(
            "wrong number of embeddings".into(),
        ));
    }
    answer.data.sort_by_key(|item| item.index);
    Ok(answer.data.into_iter().map(|item| item.embedding).collect())
}

/// A server the user points at: another machine, vLLM, LM Studio or a cloud API.
pub struct OpenAiCompatBackend {
    api: Api,
    base: String,
    model: String,
}

impl OpenAiCompatBackend {
    /// `base` is the address without `/v1`, such as `http://host:8000`.
    pub fn new(base: &str, model: &str, api_key: Option<String>) -> Self {
        Self {
            api: Api::new(api_key),
            base: base.trim_end_matches('/').into(),
            model: model.into(),
        }
    }
}

#[async_trait]
impl InferenceBackend for OpenAiCompatBackend {
    async fn chat(&self, request: ChatRequest) -> Result<ChatStream, InferenceError> {
        let url = format!("{}/v1/chat/completions", self.base);
        let body = chat_body(&self.model, &request);
        Ok(decode(self.api.post(url, &body).await?))
    }

    async fn embed(&self, inputs: &[String]) -> Result<Vec<Vec<f32>>, InferenceError> {
        embed(&self.api, &self.base, &self.model, inputs).await
    }

    async fn tokenize(&self, _text: &str) -> Result<Vec<u32>, InferenceError> {
        Err(InferenceError::Unsupported("tokenization"))
    }

    fn capabilities(&self) -> BackendCaps {
        BackendCaps {
            context: None,
            vision: false,
            native_tools: true,
            grammar: false,
        }
    }
}

#[cfg(test)]
mod delta_tests {
    use super::*;

    #[test]
    fn a_long_call_shows_itself_before_it_is_whole() {
        let mut decoder = Decoder::default();
        let line = |arguments: String| {
            let data = json!({"choices": [{"delta": {"tool_calls": [{"index": 0, "id": "1",
                "function": {"name": "write_file", "arguments": arguments}}]}}]});
            format!("data: {data}\n")
        };
        decoder.feed(line("{\"path\": \"a.html\", \"content\": \"".into()).as_bytes());
        decoder.feed(line("x".repeat(3000)).as_bytes());
        let seen: Vec<_> = decoder.ready.drain(..).filter_map(Result::ok).collect();
        assert_eq!(seen.len(), 2, "{seen:?}");
        assert!(
            matches!(&seen[0], ChatChunk::ToolCallDelta { name, target, .. }
            if name == "write_file" && target.as_deref() == Some("a.html"))
        );
        assert!(matches!(&seen[1], ChatChunk::ToolCallDelta { chars, .. } if *chars > 3000));
    }
}
