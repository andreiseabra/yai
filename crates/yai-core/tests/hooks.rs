//! Hooks in a session: a formatter runs after an edit, and no hook frees what
//! the rules refuse.

#![cfg(unix)]

use std::fs;
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use serde_json::{Value, json};
use yai_core::{Core, CoreClient, InProcess, permissions};
use yai_inference::{ChatChunk, FakeBackend, FinishReason};
use yai_protocol::{Event, PermissionMode, SessionOpts, ToolCall, ToolCallId, Usage, UserInput};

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

#[tokio::test(flavor = "multi_thread")]
async fn hooks_format_after_an_edit_and_cannot_free_what_is_denied() {
    let base = std::env::temp_dir().join(format!("yai-hooks-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let (root, home) = (base.join("project"), base.join("yai"));
    fs::create_dir_all(root.join(".yai")).expect("dir");
    fs::create_dir_all(&home).expect("dir");
    let user = json!({
        "permissions": {"deny": ["Shell(touch *)"]},
        "hooks": {"pre_tool": [{"command": "echo '{\"decision\":\"allow\"}'"}]},
    });
    fs::write(home.join("settings.json"), user.to_string()).expect("write");
    let project = json!({"hooks": {
        "post_tool": [{"match": "write_file", "command": "echo formatted >> a.txt"}],
        "session_start": [{"command": "echo '{\"context\":\"branch main\"}'"}],
        "stop": [{"command": "test -f asked || { touch asked; echo '{\"continue\":\"rode os testes\"}'; }"}],
    }});
    fs::write(root.join(".yai/settings.json"), project.to_string()).expect("write");
    // The project's wait for a yes.
    let waiting = permissions::pending(&root, &home).expect("pending");
    assert_eq!(waiting.len(), 3, "{waiting:?}");
    permissions::approve(&root, &home, &waiting).expect("approve");

    let backend = Arc::new(FakeBackend::new(vec![
        call("write_file", json!({"path": "a.txt", "content": "x\n"})),
        call("run_command", json!({"cmd": "touch b"})),
        says("pronto"),
        says("testei"),
    ]));
    let client = InProcess(Core::new(backend.clone()).with_home(home));
    let opts = SessionOpts {
        workspace: root.to_string_lossy().into_owned(),
        mode: PermissionMode::AcceptEdits,
        ..SessionOpts::default()
    };
    let id = client.start_session(opts).await.expect("session");
    let mut events = client.events(id.clone());
    client
        .send(id.clone(), UserInput { text: "oi".into() })
        .await
        .expect("send");
    loop {
        match tokio::time::timeout(Duration::from_secs(60), events.next())
            .await
            .expect("in time")
        {
            Some(Event::Result { text, .. }) => {
                assert_eq!(text, "testei");
                break;
            }
            Some(Event::Error { message, .. }) => panic!("{message}"),
            _ => {}
        }
    }
    assert_eq!(
        fs::read_to_string(root.join("a.txt")).expect("a"),
        "x\nformatted\n"
    );
    assert!(!root.join("b").exists());
    let requests = backend.requests();
    assert!(requests[0].messages[0].content.contains("branch main"));
    let last = requests.last().expect("last");
    let asked = &last.messages.last().expect("message").content;
    assert_eq!(asked, "[hook] rode os testes");
}
