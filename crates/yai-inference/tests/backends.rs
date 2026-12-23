//! The three backends against a scripted HTTP server.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::StreamExt;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use yai_inference::*;
use yai_protocol::{Message, PermissionRule, Role, ToolCall, ToolCallId, ToolDefinition, Usage};

#[derive(Debug, Clone)]
struct Seen {
    head: String,
    body: Value,
}

/// Answers every request with `status` and `body`, then closes. With `hang`, it
/// sends the body and keeps the connection open, recording when the client leaves.
async fn serve(
    status: &'static str,
    body: String,
    hang: bool,
) -> (String, Arc<Mutex<Vec<Seen>>>, Arc<Mutex<bool>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let url = format!("http://{}", listener.local_addr().expect("address"));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let left = Arc::new(Mutex::new(false));
    let (log, gone) = (seen.clone(), left.clone());
    tokio::spawn(async move {
        loop {
            let (mut stream, _) = listener.accept().await.expect("accept");
            let mut request = Vec::new();
            let mut buffer = [0; 4096];
            let (head, sent) = loop {
                let read = stream.read(&mut buffer).await.expect("read");
                request.extend_from_slice(&buffer[..read]);
                let text = String::from_utf8_lossy(&request).into_owned();
                if let Some((head, sent)) = text.split_once("\r\n\r\n") {
                    let length = head
                        .to_ascii_lowercase()
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length: ").map(str::to_owned))
                        .and_then(|l| l.parse::<usize>().ok())
                        .unwrap_or(0);
                    if sent.len() >= length {
                        break (head.to_owned(), sent.to_owned());
                    }
                }
            };
            log.lock().expect("log").push(Seen {
                head,
                body: serde_json::from_str(&sent).unwrap_or(Value::Null),
            });
            let framing = if hang {
                String::new()
            } else {
                format!("Content-Length: {}\r\n", body.len())
            };
            let reply = format!("HTTP/1.1 {status}\r\n{framing}Connection: close\r\n\r\n{body}");
            stream.write_all(reply.as_bytes()).await.expect("write");
            if hang {
                // A read returning nothing means the client closed.
                if matches!(stream.read(&mut buffer).await, Ok(0) | Err(_)) {
                    *gone.lock().expect("flag") = true;
                }
            }
        }
    });
    (url, seen, left)
}

fn sse(events: &[Value], done: bool) -> String {
    let mut body: String = events.iter().map(|e| format!("data: {e}\n\n")).collect();
    if done {
        body.push_str("data: [DONE]\n\n");
    }
    body
}

fn delta(delta: Value) -> Value {
    json!({ "choices": [{ "delta": delta, "finish_reason": null }] })
}

fn finish(reason: &str) -> Value {
    json!({ "choices": [{ "delta": {}, "finish_reason": reason }] })
}

fn message(role: Role, content: &str) -> Message {
    Message {
        role,
        content: content.into(),
        tool_calls: Vec::new(),
        tool_call_id: None,
        attachments: Vec::new(),
    }
}

fn request() -> ChatRequest {
    ChatRequest {
        messages: vec![message(Role::User, "olá")],
        ..ChatRequest::default()
    }
}

async fn collect(
    backend: &dyn InferenceBackend,
    request: ChatRequest,
) -> Vec<Result<ChatChunk, InferenceError>> {
    backend.chat(request).await.expect("chat").collect().await
}

fn chunks(items: Vec<Result<ChatChunk, InferenceError>>) -> Vec<ChatChunk> {
    items
        .into_iter()
        .map(|c| c.expect("chunk"))
        // What tells of a call being written has a test of its own.
        .filter(|c| !matches!(c, ChatChunk::ToolCallDelta { .. }))
        .collect()
}

#[tokio::test]
async fn streams_tokens_reasoning_and_usage() {
    let usage = json!({ "choices": [], "usage": { "prompt_tokens": 7, "completion_tokens": 3,
        "completion_tokens_details": { "reasoning_tokens": 1 } },
        "timings": { "cache_n": 4, "prompt_ms": 2.6, "predicted_ms": 30.0 } });
    let events = [
        delta(json!({ "role": "assistant", "content": null })),
        delta(json!({ "reasoning_content": "hm" })),
        delta(json!({ "content": "Olá, " })),
        delta(json!({ "content": "você!" })),
        finish("stop"),
        usage,
    ];
    let (url, seen, _) = serve("200 OK", sse(&events, true), false).await;
    let backend = OpenAiCompatBackend::new(&url, "qwen", None);
    assert_eq!(
        chunks(collect(&backend, request()).await),
        [
            ChatChunk::Reasoning("hm".into()),
            ChatChunk::Token("Olá, ".into()),
            ChatChunk::Token("você!".into()),
            ChatChunk::Done {
                finish: FinishReason::Stop,
                usage: Usage {
                    input: 7,
                    output: 3,
                    reasoning: 1,
                    cached: 4,
                    prompt_ms: 2,
                    output_ms: 30,
                },
            },
        ]
    );
    let seen = seen.lock().expect("log")[0].clone();
    assert!(
        seen.head.starts_with("POST /v1/chat/completions "),
        "{}",
        seen.head
    );
    assert_eq!(seen.body["model"], "qwen");
    assert_eq!(seen.body["stream"], true);
    assert_eq!(seen.body["stream_options"]["include_usage"], true);
    assert_eq!(
        seen.body["messages"],
        json!([{ "role": "user", "content": "olá" }])
    );
    assert!(seen.body.get("tools").is_none());
}

#[tokio::test]
async fn joins_tool_call_fragments_and_sends_history_back() {
    let part = |index: u32, id: Option<&str>, name: Option<&str>, arguments: &str| {
        delta(
            json!({ "tool_calls": [{ "index": index, "id": id, "function": { "name": name, "arguments": arguments } }] }),
        )
    };
    let events = [
        part(0, Some("a"), Some("read"), "{\"pa"),
        part(1, Some("b"), Some("list"), ""),
        part(0, None, None, "th\":\"x\"}"),
        finish("tool_calls"),
    ];
    let (url, seen, _) = serve("200 OK", sse(&events, true), false).await;
    let backend = OpenAiCompatBackend::new(&url, "qwen", None);
    let call = |id: &str, name: &str, arguments: Value| ToolCall {
        id: ToolCallId(id.into()),
        name: name.into(),
        arguments,
    };
    let mut assistant = message(Role::Assistant, "");
    assistant.tool_calls = vec![call("z", "read", json!({ "b": 1, "a": 2 }))];
    let mut answer = message(Role::Tool, "ok");
    answer.tool_call_id = Some(ToolCallId("z".into()));
    let request = ChatRequest {
        messages: vec![assistant, answer],
        tools: vec![ToolDefinition {
            name: "read".into(),
            description: "Reads".into(),
            input_schema: json!({ "type": "object" }),
            default_permission: PermissionRule::Allow,
        }],
        ..ChatRequest::default()
    };
    let got = chunks(collect(&backend, request).await);
    assert_eq!(
        got[..2],
        [
            ChatChunk::ToolCall(call("a", "read", json!({ "path": "x" }))),
            ChatChunk::ToolCall(call("b", "list", json!({}))),
        ]
    );
    assert!(matches!(
        got[2],
        ChatChunk::Done {
            finish: FinishReason::ToolCalls,
            ..
        }
    ));

    let body = seen.lock().expect("log")[0].body.clone();
    let sent = &body["messages"][0]["tool_calls"][0];
    assert_eq!(sent["type"], "function");
    // Arguments travel as text, keys in the order the model wrote them.
    assert_eq!(sent["function"]["arguments"], "{\"b\":1,\"a\":2}");
    assert_eq!(body["messages"][1]["tool_call_id"], "z");
    assert_eq!(
        body["tools"][0]["function"]["parameters"],
        json!({ "type": "object" })
    );
}

#[tokio::test]
async fn reports_what_went_wrong() {
    let (url, _, _) = serve("400 Bad Request", "context too long".into(), false).await;
    let backend = OpenAiCompatBackend::new(&url, "m", None);
    let error = backend.chat(request()).await.err().expect("error");
    assert!(
        matches!(&error, InferenceError::Status { status: 400, body } if body == "context too long"),
        "{error}"
    );

    let events = [delta(json!({ "content": "half" }))];
    let (url, _, _) = serve("200 OK", sse(&events, false), false).await;
    let got = collect(&OpenAiCompatBackend::new(&url, "m", None), request()).await;
    assert!(
        matches!(got.last(), Some(Err(InferenceError::Truncated))),
        "{got:?}"
    );

    let events = [
        delta(
            json!({ "tool_calls": [{ "index": 0, "id": "a", "function": { "name": "read", "arguments": "{oops" } }] }),
        ),
        finish("tool_calls"),
    ];
    let (url, _, _) = serve("200 OK", sse(&events, true), false).await;
    let got = collect(&OpenAiCompatBackend::new(&url, "m", None), request()).await;
    assert!(
        matches!(&got[1], Err(InferenceError::InvalidToolCall { name }) if name == "read"),
        "{got:?}"
    );
}

#[tokio::test]
async fn dropping_the_stream_closes_the_connection() {
    let events = [delta(json!({ "content": "a" }))];
    let (url, _, left) = serve("200 OK", sse(&events, false), true).await;
    let backend = OpenAiCompatBackend::new(&url, "m", None);
    let mut stream = backend.chat(request()).await.expect("chat");
    assert!(stream.next().await.is_some());
    drop(stream);
    for _ in 0..100 {
        if *left.lock().expect("flag") {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the server never saw the connection close");
}

#[tokio::test]
async fn llama_server_sends_its_key_and_follows_restarts() {
    let (url, seen, _) = serve("200 OK", json!({ "tokens": [1, 2, 3] }).to_string(), false).await;
    let address = Arc::new(Mutex::new(None::<String>));
    let current = address.clone();
    let backend = LlamaServerBackend::new(move || current.lock().expect("url").clone(), "k1", 8192);

    assert!(matches!(
        backend.tokenize("oi").await,
        Err(InferenceError::Unavailable)
    ));
    *address.lock().expect("url") = Some(url);
    assert_eq!(backend.tokenize("oi").await.expect("tokens"), [1, 2, 3]);

    let seen = seen.lock().expect("log")[0].clone();
    assert!(seen.head.starts_with("POST /tokenize "));
    assert!(
        seen.head
            .to_ascii_lowercase()
            .contains("authorization: bearer k1")
    );
    assert_eq!(seen.body["content"], "oi");
    let caps = backend.capabilities();
    assert_eq!(caps.context, Some(8192));
    assert!(caps.native_tools && caps.grammar);
}

#[tokio::test]
async fn embeddings_come_back_in_input_order() {
    let body = json!({ "data": [ { "index": 1, "embedding": [2.0] }, { "index": 0, "embedding": [1.0] } ] });
    let (url, _, _) = serve("200 OK", body.to_string(), false).await;
    let backend = OpenAiCompatBackend::new(&url, "m", None);
    let vectors = backend
        .embed(&["a".into(), "b".into()])
        .await
        .expect("embed");
    assert_eq!(vectors, [[1.0], [2.0]]);
    assert!(matches!(
        backend.tokenize("a").await,
        Err(InferenceError::Unsupported(_))
    ));
}

#[tokio::test]
async fn the_fake_backend_replays_its_script_and_records_requests() {
    let call = ToolCall {
        id: ToolCallId("1".into()),
        name: "read".into(),
        arguments: json!({ "path": "x" }),
    };
    let fake = FakeBackend::new([
        vec![ChatChunk::ToolCall(call.clone())],
        vec![ChatChunk::Token("done".into())],
    ]);
    let first = chunks(collect(&fake, request()).await);
    assert_eq!(first[0], ChatChunk::ToolCall(call));
    assert!(matches!(
        first[1],
        ChatChunk::Done {
            finish: FinishReason::ToolCalls,
            ..
        }
    ));
    let second = chunks(collect(&fake, request()).await);
    assert!(matches!(
        second[1],
        ChatChunk::Done {
            finish: FinishReason::Stop,
            ..
        }
    ));
    assert!(matches!(
        fake.chat(request()).await,
        Err(InferenceError::ScriptEnded)
    ));
    assert_eq!(fake.requests().len(), 3);
    assert_eq!(fake.tokenize("a b  c").await.expect("tokens").len(), 3);
}

#[tokio::test]
async fn a_tool_call_cut_by_the_token_limit_is_dropped_not_an_error() {
    for arguments in ["{\"path\": \"a", ""] {
        let events = [
            delta(
                json!({ "tool_calls": [{ "index": 0, "id": "a", "function": { "name": "write", "arguments": arguments } }] }),
            ),
            finish("length"),
        ];
        let (url, _, _) = serve("200 OK", sse(&events, true), false).await;
        let got = chunks(collect(&OpenAiCompatBackend::new(&url, "m", None), request()).await);
        assert_eq!(
            got,
            [ChatChunk::Done {
                finish: FinishReason::Length,
                usage: Usage::default()
            }],
            "{arguments:?}"
        );
    }
}

#[tokio::test]
async fn tolerates_other_servers_tool_call_and_reasoning_shapes() {
    let part = |id: &str, name: &str, arguments: &str| {
        delta(
            json!({ "tool_calls": [{ "id": id, "function": { "name": name, "arguments": arguments } }] }),
        )
    };
    let events = [
        delta(json!({ "reasoning": "hm" })),
        part("a", "read", "{\"x\":"),
        part("a", "read", "1}"),
        part("b", "list", "{}"),
        finish("tool_calls"),
    ];
    let (url, _, _) = serve("200 OK", sse(&events, true), false).await;
    let got = chunks(collect(&OpenAiCompatBackend::new(&url, "m", None), request()).await);
    assert_eq!(got[0], ChatChunk::Reasoning("hm".into()));
    let names: Vec<_> = got
        .iter()
        .filter_map(|c| match c {
            ChatChunk::ToolCall(call) => Some((call.name.as_str(), call.arguments.to_string())),
            _ => None,
        })
        .collect();
    assert_eq!(names, [("read", "{\"x\":1}".into()), ("list", "{}".into())]);
}

#[tokio::test]
async fn a_refused_connection_says_why() {
    let backend = OpenAiCompatBackend::new("http://127.0.0.1:9", "m", None);
    let error = backend
        .chat(request())
        .await
        .err()
        .expect("error")
        .to_string();
    assert!(error.to_lowercase().contains("refused"), "{error}");
}

#[tokio::test]
async fn the_fake_backend_can_fail_before_or_during_the_answer() {
    let fake = FakeBackend::replies([
        FakeReply::Fail(InferenceError::Status {
            status: 400,
            body: "too long".into(),
        }),
        FakeReply::Broken(
            vec![ChatChunk::Token("half".into())],
            InferenceError::Truncated,
        ),
    ]);
    assert!(matches!(
        fake.chat(request()).await,
        Err(InferenceError::Status { status: 400, .. })
    ));
    let got = collect(&fake, request()).await;
    assert_eq!(got.len(), 2);
    assert!(matches!(got[1], Err(InferenceError::Truncated)));
}
