//! A session with a project: tools, permissions and events end to end.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use serde_json::{Value, json};
use yai_core::{Core, CoreClient, InProcess};
use yai_inference::{ChatChunk, FakeBackend, FinishReason};
use yai_protocol::{Decision, Event, Role, SessionOpts, ToolCall, ToolCallId, Usage, UserInput};

fn project(name: &str) -> (PathBuf, PathBuf) {
    let base = std::env::temp_dir().join(format!("yai-agent-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(base.join("project")).expect("dir");
    (base.join("project"), base.join("yai"))
}

fn call(name: &str, arguments: Value) -> Vec<ChatChunk> {
    vec![
        ChatChunk::ToolCall(ToolCall {
            id: ToolCallId("1".into()),
            name: name.into(),
            arguments,
        }),
        ChatChunk::Done {
            finish: FinishReason::ToolCalls,
            usage: Usage::default(),
        },
    ]
}

fn says(text: &str) -> Vec<ChatChunk> {
    vec![
        ChatChunk::Token(text.into()),
        ChatChunk::Done {
            finish: FinishReason::Stop,
            usage: Usage::default(),
        },
    ]
}

/// Waits for a wanted event, failing instead of waiting forever.
async fn until(events: &mut (impl StreamExt<Item = Event> + Unpin), wanted: fn(&Event) -> bool) {
    loop {
        let event = tokio::time::timeout(Duration::from_secs(30), events.next())
            .await
            .expect("in time")
            .expect("event");
        match event {
            Event::Error { message, .. } => panic!("{message}"),
            event if wanted(&event) => return,
            _ => {}
        }
    }
}

fn opts(root: &std::path::Path) -> SessionOpts {
    SessionOpts {
        workspace: root.to_string_lossy().into_owned(),
        ..SessionOpts::default()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_edit_asks_and_dont_ask_again_is_honored() {
    let (root, home) = project("ask");
    let script = vec![
        call("run_command", json!({"cmd": "mkdir one"})),
        says("um"),
        call("run_command", json!({"cmd": "mkdir one"})),
        says("dois"),
    ];
    let core = Core::new(Arc::new(FakeBackend::new(script))).with_home(home);
    let client = InProcess(core);
    let id = client.start_session(opts(&root)).await.expect("session");
    let mut events = client.events(id.clone());
    let mut asked = 0;
    for _ in 0..2 {
        client
            .send(
                id.clone(),
                UserInput {
                    text: "crie".into(),
                },
            )
            .await
            .expect("send");
        loop {
            match tokio::time::timeout(Duration::from_secs(30), events.next())
                .await
                .expect("in time")
            {
                Some(Event::ApprovalNeeded { request }) => {
                    asked += 1;
                    assert_eq!(request.summary, "run_command: mkdir one");
                    let pattern = request.allow_always_pattern.expect("pattern");
                    let decision = Decision::AllowAlways { pattern };
                    client
                        .respond_approval(id.clone(), request.id, decision)
                        .await
                        .expect("respond");
                }
                Some(Event::Result { .. }) => break,
                Some(Event::Error { message, .. }) => panic!("{message}"),
                _ => {}
            }
        }
    }
    assert_eq!(asked, 1);
    assert!(root.join("one").is_dir());
}

#[tokio::test(flavor = "multi_thread")]
async fn interrupting_during_a_tool_keeps_the_history_usable() {
    let (root, home) = project("interrupt");
    let backend = Arc::new(FakeBackend::new(vec![
        call("write_file", json!({"path": "a", "content": "x"})),
        says("depois"),
    ]));
    let core = Core::new(backend.clone()).with_home(home);
    let client = InProcess(core);
    let id = client.start_session(opts(&root)).await.expect("session");
    let mut events = client.events(id.clone());
    client
        .send(id.clone(), UserInput { text: "um".into() })
        .await
        .expect("send");
    until(&mut events, |e| matches!(e, Event::ApprovalNeeded { .. })).await;
    client.interrupt(id.clone()).await.expect("interrupt");
    until(&mut events, |e| matches!(e, Event::Interrupted)).await;
    client
        .send(
            id.clone(),
            UserInput {
                text: "dois".into(),
            },
        )
        .await
        .expect("send");
    until(&mut events, |e| matches!(e, Event::Result { .. })).await;
    let messages = &backend.requests()[1].messages;
    let roles: Vec<Role> = messages.iter().map(|m| m.role).collect();
    assert_eq!(
        roles,
        [
            Role::System,
            Role::User,
            Role::Assistant,
            Role::Tool,
            Role::User
        ]
    );
    assert!(
        messages[3].content.contains("interrupted"),
        "{}",
        messages[2].content
    );
    assert!(!root.join("a").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn broken_settings_stop_the_session_from_starting() {
    let (root, home) = project("broken");
    fs::create_dir_all(root.join(".yai")).expect("dir");
    fs::write(root.join(".yai/settings.json"), "{").expect("write");
    let core = Core::new(Arc::new(FakeBackend::default())).with_home(home);
    let error = InProcess(core)
        .start_session(opts(&root))
        .await
        .expect_err("error");
    assert!(error.to_string().contains("settings.json"), "{error}");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_prompt_is_sent_once_in_the_language_of_the_first_message() {
    let (root, home) = project("prompt");
    fs::write(root.join("Cargo.toml"), "[package]").expect("write");
    let backend = Arc::new(FakeBackend::new(vec![says("one"), says("two")]));
    let client = InProcess(Core::new(backend.clone()).with_home(home));
    let id = client.start_session(opts(&root)).await.expect("session");
    let mut events = client.events(id.clone());
    for text in ["Fix the failing test", "agora em português, por favor"] {
        client
            .send(id.clone(), UserInput { text: text.into() })
            .await
            .expect("send");
        until(&mut events, |e| matches!(e, Event::Result { .. })).await;
    }
    let requests = backend.requests();
    let first = &requests[0].messages[0];
    assert_eq!(first.role, Role::System);
    assert!(
        first.content.contains("answer in English"),
        "{}",
        first.content
    );
    assert!(first.content.contains("cargo test"));
    // Append-only: the same prompt, and no second one.
    assert_eq!(requests[1].messages[0], *first);
    assert_eq!(
        requests[1]
            .messages
            .iter()
            .filter(|m| m.role == Role::System)
            .count(),
        1
    );
}
