//! What the agent did is written down, with what decided it (`10` §8).

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use serde_json::{Value, json};
use yai_core::audit::{self, Filter};
use yai_core::{Core, CoreClient, InProcess};
use yai_inference::{ChatChunk, FakeBackend, FinishReason};
use yai_protocol::{
    Decision, Event, PermissionMode, SessionOpts, ToolCall, ToolCallId, Usage, UserInput,
};

fn call(id: &str, name: &str, arguments: Value) -> Vec<ChatChunk> {
    vec![
        ChatChunk::ToolCall(ToolCall {
            id: ToolCallId(id.into()),
            name: name.into(),
            arguments,
        }),
        ChatChunk::Done {
            finish: FinishReason::ToolCalls,
            usage: Usage::default(),
        },
    ]
}

/// Runs one turn over `script`, refusing whatever asks for approval.
async fn turn(name: &str, script: Vec<Vec<ChatChunk>>) -> (PathBuf, PathBuf) {
    let base = std::env::temp_dir().join(format!("yai-audit-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let (root, home) = (base.join("project"), base.join("yai"));
    fs::create_dir_all(&root).expect("dir");
    fs::write(root.join("a.txt"), "before\n").expect("write");
    let mut script = script;
    script.push(vec![
        ChatChunk::Token("fim".into()),
        ChatChunk::Done {
            finish: FinishReason::Stop,
            usage: Usage::default(),
        },
    ]);
    let core = Core::new(Arc::new(FakeBackend::new(script))).with_home(home.clone());
    let client = InProcess(core);
    let opts = SessionOpts {
        workspace: root.to_string_lossy().into_owned(),
        mode: PermissionMode::AcceptEdits,
        deny: vec!["Shell(curl *)".into()],
        ..SessionOpts::default()
    };
    let id = client.start_session(opts).await.expect("session");
    let mut events = client.events(id.clone());
    client
        .send(id.clone(), UserInput { text: "vai".into() })
        .await
        .expect("send");
    loop {
        match tokio::time::timeout(Duration::from_secs(30), events.next())
            .await
            .expect("in time")
        {
            Some(Event::ApprovalNeeded { request }) => client
                .respond_approval(id.clone(), request.id, Decision::Deny { instruction: None })
                .await
                .expect("respond"),
            Some(Event::Result { .. }) => return (root, home),
            Some(Event::Error { message, .. }) => panic!("{message}"),
            _ => {}
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn every_action_with_an_effect_says_what_decided_it() {
    let (root, home) = turn(
        "rules",
        vec![
            call("1", "read_file", json!({"path": "a.txt"})),
            call(
                "2",
                "write_file",
                json!({"path": "new.txt", "content": "x\n"}),
            ),
            call("3", "run_command", json!({"cmd": "curl example.com"})),
            call("4", "run_command", json!({"cmd": "make"})),
        ],
    )
    .await;
    let entries = audit::list(&home, &Filter::default()).expect("list");
    let seen: Vec<_> = entries
        .iter()
        .map(|e| {
            (
                e.tool.as_str(),
                e.subject.as_str(),
                e.allowed,
                e.outcome.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            ("write_file", "new.txt", true, Some("ok")),
            ("run_command", "curl example.com", false, Some("denied")),
            ("run_command", "make", false, Some("denied")),
        ]
    );
    assert_eq!(entries[0].rule, "mode accept_edits");
    assert_eq!(entries[1].rule, "deny rule Shell(curl *)");
    assert_eq!(entries[2].rule, "mode accept_edits; the user refused");
    assert_eq!(entries[0].mode, "accept_edits");
    assert_eq!(entries[0].device, "local");
    assert!(entries[0].checkpoint.is_some() && entries[1].checkpoint.is_none());

    let denied = Filter {
        outcome: Some("denied".into()),
        tool: Some("run_command".into()),
        limit: 1,
        ..Filter::default()
    };
    // The limit keeps the most recent ones.
    let entries = audit::list(&home, &denied).expect("list");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].subject, "make");

    drop(root);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_change_can_be_undone_from_the_log_which_only_grows() {
    let (root, home) = turn(
        "undo",
        vec![
            call("1", "read_file", json!({"path": "a.txt"})),
            call(
                "2",
                "edit_file",
                json!({"path": "a.txt", "old_string": "before", "new_string": "after"}),
            ),
        ],
    )
    .await;
    assert_eq!(
        fs::read_to_string(root.join("a.txt")).expect("read"),
        "after\n"
    );
    let edit = audit::list(&home, &Filter::default()).expect("list")[0].id;
    let restored = audit::undo(&home, edit).expect("undo");
    assert_eq!(restored, ["a.txt"]);
    assert_eq!(
        fs::read_to_string(root.join("a.txt")).expect("read"),
        "before\n"
    );
    // The undo is an action too, and the old line stays.
    let entries = audit::list(&home, &Filter::default()).expect("list");
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[1].tool, "undo");
    assert!(audit::undo(&home, edit).is_err(), "nothing left to undo");

    let database = rusqlite::Connection::open(home.join("audit.db")).expect("open");
    for sql in [
        "UPDATE actions SET subject = 'x'",
        "DELETE FROM actions",
        "UPDATE outcomes SET outcome = 'x'",
        "DELETE FROM outcomes",
    ] {
        assert!(database.execute(sql, []).is_err(), "{sql}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_command_is_kept_whole_with_its_folder_and_without_secrets() {
    let long = format!("echo {} \u{202e}tail-of-it", "a".repeat(900));
    let (_, home) = turn(
        "whole",
        vec![
            call("1", "run_command", json!({ "cmd": long })),
            call("2", "run_command", json!({"cmd": "rm -r x", "cwd": "vendor"})),
            call(
                "3",
                "run_command",
                json!({"cmd": "curl -H 'Authorization: Bearer abc123' https://me:pw@x.org API_KEY=zzz9 ghp_q1w2"}),
            ),
        ],
    )
    .await;
    let entries = audit::list(&home, &Filter::default()).expect("list");
    assert!(
        entries[0].subject.ends_with("tail-of-it"),
        "{}",
        entries[0].subject
    );
    assert!(!entries[0].subject.contains('\u{202e}'));
    assert_eq!(entries[1].subject, "[in vendor] rm -r x");
    for secret in ["abc123", "pw@", "zzz9", "q1w2"] {
        assert!(
            !entries[2].subject.contains(secret),
            "{}",
            entries[2].subject
        );
    }
    assert!(
        entries[2].subject.contains("x.org"),
        "{}",
        entries[2].subject
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn undo_finds_a_file_however_its_path_was_written() {
    let (root, home) = turn(
        "dotted",
        vec![call(
            "1",
            "write_file",
            json!({"path": "./sub//b.txt", "content": "x\n"}),
        )],
    )
    .await;
    let id = audit::list(&home, &Filter::default()).expect("list")[0].id;
    assert_eq!(audit::undo(&home, id).expect("undo"), ["sub/b.txt"]);
    assert!(!root.join("sub/b.txt").exists());
}
