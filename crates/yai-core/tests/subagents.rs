//! `task`: a new context with fewer tools, which answers with a summary.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use serde_json::{Value, json};
use yai_core::{Core, CoreClient, InProcess};
use yai_inference::{ChatChunk, FakeBackend, FinishReason};
use yai_protocol::{Decision, Event, Role, SessionOpts, ToolCall, ToolCallId, Usage, UserInput};

fn done(finish: FinishReason) -> ChatChunk {
    ChatChunk::Done {
        finish,
        usage: Usage::default(),
    }
}

fn call(name: &str, arguments: Value) -> Vec<ChatChunk> {
    vec![
        ChatChunk::ToolCall(ToolCall {
            id: ToolCallId("1".into()),
            name: name.into(),
            arguments,
        }),
        done(FinishReason::ToolCalls),
    ]
}

fn says(text: &str) -> Vec<ChatChunk> {
    vec![ChatChunk::Token(text.into()), done(FinishReason::Stop)]
}

fn project(name: &str) -> (PathBuf, PathBuf) {
    let base = std::env::temp_dir().join(format!("yai-sub-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(base.join("project")).expect("dir");
    fs::create_dir_all(base.join("yai/agents")).expect("dir");
    fs::write(base.join("project/a.txt"), "segredo do projeto\n").expect("write");
    (base.join("project"), base.join("yai"))
}

/// Returns how many times the user was asked, refusing each, and the answer to
/// the `task` call.
async fn turn(
    root: PathBuf,
    home: PathBuf,
    backend: Arc<FakeBackend>,
) -> (usize, String, Vec<String>) {
    let client = InProcess(Core::new(backend).with_home(home));
    let opts = SessionOpts {
        workspace: root.to_string_lossy().into_owned(),
        ..SessionOpts::default()
    };
    let id = client.start_session(opts).await.expect("session");
    let mut events = client.events(id.clone());
    client
        .send(id.clone(), UserInput { text: "oi".into() })
        .await
        .expect("send");
    let (mut asked, mut result, mut seen) = (0, String::new(), Vec::new());
    loop {
        match tokio::time::timeout(Duration::from_secs(30), events.next())
            .await
            .expect("in time")
        {
            Some(Event::ApprovalNeeded { request }) => {
                asked += 1;
                client
                    .respond_approval(id.clone(), request.id, Decision::Deny { instruction: None })
                    .await
                    .expect("respond");
            }
            Some(Event::ToolResult { result: got }) => result = got.content,
            Some(Event::ToolCall { call }) => seen.push(format!("{} {}", call.id.0, call.name)),
            Some(Event::Result { .. }) => return (asked, result, seen),
            Some(Event::Error { message, .. }) => panic!("{message}"),
            _ => {}
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn exploring_has_its_own_context_reads_only_and_returns_the_summary() {
    let (root, home) = project("explore");
    let backend = Arc::new(FakeBackend::new(vec![
        call("task", json!({"prompt": "Ache o segredo."})),
        call("read_file", json!({"path": "a.txt"})),
        call("write_file", json!({"path": "b.txt", "content": "x"})),
        says("Está em a.txt."),
        says("fim"),
    ]));
    let (asked, result, seen) = turn(root.clone(), home, backend.clone()).await;
    assert_eq!((asked, result.as_str()), (0, "Está em a.txt."));
    // The user sees what the subagent did, marked as its own.
    assert!(
        seen.iter().any(|call| call == "sub-1 read_file"),
        "{seen:?}"
    );
    assert!(
        seen.iter().any(|call| call == "sub-1 write_file"),
        "{seen:?}"
    );
    assert!(!root.join("b.txt").exists());
    let requests = backend.requests();
    let first = &requests[1];
    assert_eq!(first.messages.len(), 2, "a new context");
    assert_eq!(first.messages[1].content, "Ache o segredo.");
    let tools: Vec<&str> = first.tools.iter().map(|t| t.name.as_str()).collect();
    assert!(
        tools.contains(&"read_file") && !tools.contains(&"write_file"),
        "{tools:?}"
    );
    assert!(
        !tools.contains(&"task") && !tools.contains(&"ask_user"),
        "{tools:?}"
    );
    // The main conversation never saw what the subagent read.
    let last = requests.last().expect("last");
    assert!(
        last.messages
            .iter()
            .all(|m| !m.content.contains("segredo do projeto"))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_custom_agent_keeps_to_its_tools_and_permissions() {
    let (root, home) = project("custom");
    fs::write(
        home.join("agents/rigido.md"),
        "---\nname: rigido\ndescription: d\ntools: [read_file, run_command]\npermissions: { read_file: ask, run_command: deny }\n---\nSeja rígido.\n",
    )
    .expect("write");
    let backend = Arc::new(FakeBackend::new(vec![
        call("task", json!({"agent": "rigido", "prompt": "vai"})),
        call("run_command", json!({"cmd": "ls"})),
        call("read_file", json!({"path": "a.txt"})),
        says("pronto"),
        says("fim"),
    ]));
    let (asked, result, _) = turn(root, home, backend.clone()).await;
    assert_eq!((asked, result.as_str()), (1, "pronto"));
    let requests = backend.requests();
    assert!(requests[1].messages[0].content.contains("Seja rígido."));
    assert!(requests[0].messages[0].content.contains("- rigido: d"));
    let refused: Vec<&str> = requests[3]
        .messages
        .iter()
        .filter(|m| m.role == Role::Tool)
        .map(|m| m.content.as_str())
        .collect();
    assert!(refused[0].contains("not allowed"), "{refused:?}");
    assert!(refused[1].contains("refused"), "{refused:?}");
}
