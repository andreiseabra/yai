//! Skills of the user and of the project reach the model and can be used.

use std::fs;
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use serde_json::json;
use yai_core::{Core, CoreClient, InProcess};
use yai_inference::{ChatChunk, FakeBackend, FinishReason};
use yai_protocol::{Event, SessionOpts, ToolCall, ToolCallId, Usage, UserInput};

#[tokio::test(flavor = "multi_thread")]
async fn a_skill_is_listed_and_read_without_asking() {
    let base = std::env::temp_dir().join(format!("yai-core-skill-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let (root, home) = (base.join("project"), base.join("yai"));
    fs::create_dir_all(&root).expect("dir");
    let dir = home.join("skills/saudacao");
    fs::create_dir_all(&dir).expect("dir");
    fs::write(
        dir.join("SKILL.md"),
        "---\nname: saudacao\ndescription: Como cumprimentar.\n---\nDiga SALVE.\n",
    )
    .expect("write");
    let done = |finish| ChatChunk::Done {
        finish,
        usage: Usage::default(),
    };
    let backend = Arc::new(FakeBackend::new(vec![
        vec![
            ChatChunk::ToolCall(ToolCall {
                id: ToolCallId("1".into()),
                name: "skill".into(),
                arguments: json!({"name": "saudacao"}),
            }),
            done(FinishReason::ToolCalls),
        ],
        vec![ChatChunk::Token("salve".into()), done(FinishReason::Stop)],
    ]));
    let client = InProcess(Core::new(backend.clone()).with_home(home));
    let opts = SessionOpts {
        workspace: root.to_string_lossy().into_owned(),
        ..SessionOpts::default()
    };
    let id = client.start_session(opts).await.expect("session");
    let mut events = client.events(id.clone());
    client
        .send(id, UserInput { text: "oi".into() })
        .await
        .expect("send");
    let mut read = String::new();
    loop {
        match tokio::time::timeout(Duration::from_secs(30), events.next())
            .await
            .expect("in time")
        {
            Some(Event::ToolResult { result }) => read = result.content,
            Some(Event::ApprovalNeeded { .. }) => panic!("reading a skill does not ask"),
            Some(Event::Result { .. }) => break,
            Some(Event::Error { message, .. }) => panic!("{message}"),
            _ => {}
        }
    }
    assert!(read.contains("Diga SALVE."), "{read}");
    let first = &backend.requests()[0];
    assert!(first.tools.iter().any(|tool| tool.name == "skill"));
    assert!(
        first.messages[0]
            .content
            .contains("- saudacao: Como cumprimentar."),
        "{}",
        first.messages[0].content
    );
}
