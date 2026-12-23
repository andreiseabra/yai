//! Reasoning budget by kind of step (task 03.6).

use std::fs;
use std::sync::Arc;

use futures_util::StreamExt;
use serde_json::{Value, json};
use yai_core::{Core, CoreClient, InProcess};
use yai_inference::{ChatChunk, FakeBackend};
use yai_protocol::{Event, SessionOpts, ToolCall, ToolCallId, UserInput};

fn calls(n: usize, name: &str, arguments: Value) -> Vec<ChatChunk> {
    vec![ChatChunk::ToolCall(ToolCall {
        id: ToolCallId(format!("c{n}")),
        name: name.into(),
        arguments,
    })]
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_steps_that_follow_a_plain_look_skip_the_thinking() {
    let base = std::env::temp_dir().join(format!("yai-thinking-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(&base).expect("folder");
    fs::write(base.join("a.txt"), "um\n").expect("file");
    let backend = Arc::new(FakeBackend::new([
        calls(0, "read_file", json!({"path": "a.txt"})),
        calls(1, "read_file", json!({"path": "missing.txt"})),
        calls(2, "write_file", json!({"path": "b.txt", "content": "x"})),
        calls(3, "list_dir", json!({"path": "."})),
        vec![ChatChunk::Token("pronto".into())],
    ]));
    let client = InProcess(Core::new(backend.clone()).with_home(base.join("home")));
    let opts: SessionOpts = serde_json::from_value(json!({"workspace": base,
        "mode": "accept_edits", "language": "pt-BR", "on_question": "skip",
        "allow": [], "deny": []}))
    .expect("opts");
    let id = client.start_session(opts).await.expect("session");
    let mut events = client.events(id.clone());
    let text = "faça".to_owned();
    client.send(id, UserInput { text }).await.expect("send");
    while let Some(event) = events.next().await {
        if matches!(event, Event::Result { .. } | Event::Error { .. }) {
            break;
        }
    }
    let skipped: Vec<bool> = backend.requests().iter().map(|r| r.no_thinking).collect();
    // The request itself, after a read, after a failure, after a write, after a list.
    assert_eq!(skipped, [false, true, false, false, true]);
}
