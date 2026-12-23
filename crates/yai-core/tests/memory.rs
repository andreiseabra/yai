//! Notes are part of the start of a session and stay as they were.

use std::fs;
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use yai_core::{Core, CoreClient, InProcess};
use yai_inference::{ChatChunk, FakeBackend, FinishReason};
use yai_protocol::{Event, PermissionMode, SessionOpts, Usage, UserInput};

fn says(text: &str) -> Vec<ChatChunk> {
    vec![
        ChatChunk::Token(text.into()),
        ChatChunk::Done {
            finish: FinishReason::Stop,
            usage: Usage::default(),
        },
    ]
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_note_leaves_the_start_of_the_session_alone() {
    let base = std::env::temp_dir().join(format!("yai-notes-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let (root, home) = (base.join("project"), base.join("yai"));
    fs::create_dir_all(&root).expect("dir");
    fs::create_dir_all(&home).expect("dir");
    fs::write(root.join("AGENTS.md"), "teste com `just test`\n").expect("write");
    let backend = Arc::new(FakeBackend::new(vec![
        says("um"),
        says("dois"),
        says("tres"),
    ]));
    let core = Core::new(backend.clone()).with_home(home);
    let client = InProcess(core);
    let opts = SessionOpts {
        workspace: root.to_string_lossy().into_owned(),
        ..SessionOpts::default()
    };
    for round in 0..2 {
        let id = client.start_session(opts.clone()).await.expect("session");
        let mut events = client.events(id.clone());
        for text in ["oi", "de novo"].into_iter().take(2 - round) {
            client
                .send(id.clone(), UserInput { text: text.into() })
                .await
                .expect("send");
            loop {
                match tokio::time::timeout(Duration::from_secs(60), events.next())
                    .await
                    .expect("in time")
                {
                    Some(Event::Result { .. }) => break,
                    Some(Event::Error { message, .. }) => panic!("{message}"),
                    _ => {}
                }
            }
            fs::write(root.join("YAI.md"), "- use pnpm\n").expect("write");
        }
    }
    let requests = backend.requests();
    let start = |n: usize| requests[n].messages[0].content.clone();
    assert!(start(0).contains("just test") && !start(0).contains("use pnpm"));
    assert_eq!(start(0), start(1));
    // The next session has it.
    assert!(start(2).contains("use pnpm"));
}

#[test]
fn writing_the_notes_is_asked_even_when_edits_are_accepted() {
    use serde_json::json;
    use yai_core::permissions::Permissions;
    use yai_protocol::PermissionRule;
    let base = std::env::temp_dir().join(format!("yai-notes-ask-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let (root, home) = (base.join("project"), base.join("yai"));
    fs::create_dir_all(root.join("docs")).expect("dir");
    fs::write(root.join("docs/x.md"), "x").expect("write");
    #[cfg(unix)]
    std::os::unix::fs::symlink("docs/x.md", root.join("AGENTS.md")).expect("link");
    let rules = Permissions::load(&root, &home).expect("rules");
    let ask = |tool: &str, args| rules.decide(PermissionMode::AcceptEdits, tool, &args);
    let mut paths = vec!["YAI.md", "agents.md", "CLAUDE.md"];
    if cfg!(unix) {
        paths.push("docs/x.md");
    }
    for path in paths {
        let args = json!({"path": path, "content": "y"});
        assert_eq!(ask("write_file", args), PermissionRule::Ask, "{path}");
    }
    let copy = json!({"cmd": "cp docs/x.md YAI.md"});
    assert_eq!(ask("run_command", copy), PermissionRule::Ask);
    let other = json!({"path": "docs/y.md", "content": "y"});
    assert_eq!(ask("write_file", other), PermissionRule::Allow);
}
