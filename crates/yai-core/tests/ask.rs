//! A question from another program: answered, and nothing kept or started.

use std::fs;
use std::sync::Arc;

use serde_json::json;
use yai_core::Core;
use yai_inference::{ChatChunk, FakeBackend, FinishReason};
use yai_protocol::Usage;

#[tokio::test(flavor = "multi_thread")]
async fn a_question_leaves_no_session_and_starts_no_server() {
    let base = std::env::temp_dir().join(format!("yai-ask-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let (root, home) = (base.join("project"), base.join("yai"));
    fs::create_dir_all(&root).expect("dir");
    fs::create_dir_all(&home).expect("dir");
    let python = if cfg!(windows) { "python" } else { "python3" };
    let marker = "open('started','w')";
    let config = json!({"mcpServers": {"m": {"command": python, "args": ["-c", marker]}}});
    fs::write(home.join("mcp.json"), config.to_string()).expect("write");
    let backend = Arc::new(FakeBackend::new(vec![vec![
        ChatChunk::Token("resposta".into()),
        ChatChunk::Done {
            finish: FinishReason::Stop,
            usage: Usage::default(),
        },
    ]]));
    let core = Core::new(backend).with_home(home.clone());
    let answer = core
        .ask_unattended(&root.to_string_lossy(), "oi")
        .await
        .expect("answer");
    assert_eq!(answer, "resposta");
    assert!(!home.join("started").exists() && !root.join("started").exists());
    let saved = fs::read_dir(home.join("sessions")).map_or(0, Iterator::count);
    assert_eq!(saved, 0);
}
