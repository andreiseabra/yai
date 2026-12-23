//! Attached files and the activity panel, with a scripted model.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use serde_json::json;
use yai_core::{Attachment, Core, CoreClient, CoreError, InProcess};
use yai_inference::{ChatChunk, FakeBackend, FinishReason};
use yai_protocol::*;

fn done(finish: FinishReason) -> ChatChunk {
    ChatChunk::Done {
        finish,
        usage: Usage::default(),
    }
}

fn folder(name: &str) -> (PathBuf, PathBuf) {
    let base = std::env::temp_dir().join(format!("yai-activity-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let (root, home) = (base.join("project"), base.join("yai"));
    fs::create_dir_all(&root).expect("dir");
    fs::create_dir_all(&home).expect("dir");
    (root, home)
}

async fn turn(core: &Core, id: &SessionId, text: &str, files: &[Attachment]) {
    let mut events = InProcess(core.clone()).events(id.clone());
    core.send_attached(id.clone(), UserInput { text: text.into() }, files)
        .expect("send");
    loop {
        let event = tokio::time::timeout(Duration::from_secs(30), events.next())
            .await
            .expect("in time")
            .expect("event");
        match event {
            Event::Result { .. } => break,
            Event::ApprovalNeeded { request } => {
                InProcess(core.clone())
                    .respond_approval(id.clone(), request.id, Decision::AllowOnce)
                    .await
                    .expect("approve");
            }
            Event::Error { message, .. } => panic!("{message}"),
            _ => {}
        }
    }
}

fn upload(name: &str, body: &str) -> Attachment {
    Attachment::Upload {
        name: name.into(),
        body: body.into(),
    }
}

#[tokio::test]
async fn attached_files_go_with_the_message_and_history_names_them() {
    let (root, home) = folder("attach");
    let answer = vec![ChatChunk::Token("ok".into()), done(FinishReason::Stop)];
    let core = Core::new(Arc::new(FakeBackend::new(vec![answer]))).with_home(home);
    let opts = SessionOpts {
        workspace: root.to_string_lossy().into_owned(),
        ..SessionOpts::default()
    };
    let client = InProcess(core.clone());
    let id = client.start_session(opts).await.expect("start");

    let huge = "x".repeat(40_000);
    let refused = core.send_attached(
        id.clone(),
        UserInput {
            text: "leia".into(),
        },
        &[upload("big.txt", &huge)],
    );
    assert!(matches!(refused, Err(CoreError::TooLarge { .. })));
    assert!(
        client
            .history(id.clone())
            .await
            .expect("history")
            .is_empty()
    );

    turn(&core, &id, "leia", &[upload("a \"b\".md", "segredo @x")]).await;
    let history = client.history(id.clone()).await.expect("history");
    assert_eq!(history[0].content, "leia");
    assert_eq!(history[0].attachments, ["a  b .md"]);
    let sessions = client.sessions().await.expect("sessions");
    assert_eq!(sessions[0].title.as_deref(), Some("leia (a  b .md)"));
}

#[tokio::test]
async fn activity_says_what_the_session_read_and_wrote() {
    let (root, home) = folder("panel");
    fs::write(root.join("CLAUDE.md"), "convenções").expect("write");
    fs::write(root.join("YAI.md"), "notas").expect("write");
    fs::write(home.join("YAI.md"), "minhas").expect("write");
    fs::write(
        home.join("mcp.json"),
        r#"{"mcpServers":{"docs":{"command":"does-not-exist","env":{"KEY":"v"}}}}"#,
    )
    .expect("write");
    fs::create_dir_all(root.join(".git")).expect("dir");
    fs::write(root.join(".git/HEAD"), "ref: refs/heads/main\n").expect("write");
    let write = ToolCall {
        id: ToolCallId("1".into()),
        name: "write_file".into(),
        arguments: json!({"path": "src/out.txt", "content": "um\n"}),
    };
    let script = vec![
        vec![ChatChunk::ToolCall(write), done(FinishReason::ToolCalls)],
        vec![ChatChunk::Token("ok".into()), done(FinishReason::Stop)],
    ];
    let core = Core::new(Arc::new(FakeBackend::new(script))).with_home(home.clone());

    let selected = core.activity(None, Some(&root)).expect("folder");
    assert_eq!(selected.branch.as_deref(), Some("main"));
    assert_eq!(selected.folder.map(|f| f.name).as_deref(), Some("project"));
    assert_eq!(
        selected.connectors,
        [Connector {
            name: "docs".into(),
            state: ConnectorState::Configured
        }]
    );
    assert!(selected.instructions.is_empty() && selected.outputs.is_empty());
    assert_eq!(core.activity(None, None).expect("none").folder, None);

    let opts = SessionOpts {
        workspace: root.to_string_lossy().into_owned(),
        ..SessionOpts::default()
    };
    let client = InProcess(core.clone());
    let id = client.start_session(opts).await.expect("start");
    turn(&core, &id, "escreva", &[]).await;
    let found = core.activity(Some(&id), None).expect("session");
    assert_eq!(found.instructions, ["CLAUDE.md"]);
    assert_eq!(found.memory, ["~/.yai/YAI.md", "YAI.md"]);
    assert_eq!(found.outputs, ["src/out.txt"]);

    // Saved, and not open in this program.
    let later = Core::new(Arc::new(FakeBackend::new(Vec::new()))).with_home(home);
    let saved = later.activity(Some(&id), None).expect("saved");
    // Windows keeps the first one's lock: the file cannot be read there.
    if cfg!(unix) {
        assert_eq!(saved.instructions, found.instructions);
    }
    assert_eq!(saved.outputs, found.outputs);
    assert!(later.activity(Some(&SessionId("ab".into())), None).is_err());
}
