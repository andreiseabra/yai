//! What the user types besides messages: files, shell, memory and going back.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use serde_json::{Value, json};
use yai_core::{Core, CoreClient, InProcess};
use yai_inference::{ChatChunk, FakeBackend, FinishReason};
use yai_protocol::{
    Event, PermissionMode, Role, SessionId, SessionOpts, ToolCall, ToolCallId, Usage, UserInput,
};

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

async fn say(client: &InProcess, id: &SessionId, text: &str) {
    let mut events = client.events(id.clone());
    client
        .send(id.clone(), UserInput { text: text.into() })
        .await
        .expect("send");
    until(&mut events, |e| matches!(e, Event::Result { .. })).await;
}

fn start(name: &str, script: Vec<Vec<ChatChunk>>) -> (PathBuf, Arc<FakeBackend>, InProcess) {
    let (root, home) = project(name);
    let backend = Arc::new(FakeBackend::new(script));
    let client = InProcess(Core::new(backend.clone()).with_home(home));
    (root, backend, client)
}

async fn session(client: &InProcess, root: &std::path::Path) -> SessionId {
    let opts = SessionOpts {
        mode: PermissionMode::AcceptEdits,
        ..opts(root)
    };
    client.start_session(opts).await.expect("session")
}

fn last_user(backend: &FakeBackend) -> String {
    let requests = backend.requests();
    let messages = &requests.last().expect("request").messages;
    let user = messages.iter().rev().find(|m| m.role == Role::User);
    user.expect("user").content.clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn mentioned_files_are_attached_unless_denied_or_outside() {
    let (root, backend, client) = start("mention", vec![says("ok")]);
    fs::write(root.join("a.txt"), "conteudo-a").expect("a");
    fs::write(root.join(".env"), "SEGREDO=1").expect("env");
    fs::write(root.parent().expect("base").join("fora.txt"), "de-fora").expect("out");
    let opts = SessionOpts {
        deny: vec!["Read(.env)".into()],
        ..opts(&root)
    };
    let id = client.start_session(opts).await.expect("session");
    say(
        &client,
        &id,
        "veja @a.txt, @.env e @../fora.txt; mail a@b.com",
    )
    .await;
    let sent = last_user(&backend);
    assert!(sent.starts_with("veja @a.txt"), "{sent}");
    assert!(sent.contains("conteudo-a"), "{sent}");
    assert!(
        !sent.contains("SEGREDO") && !sent.contains("de-fora"),
        "{sent}"
    );
    let files = client.files(id).await.expect("files");
    assert!(files.contains(&"a.txt".to_owned()), "{files:?}");
    assert!(!files.contains(&".env".to_owned()), "{files:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_shell_command_and_a_memory_reach_the_next_message() {
    let (root, backend, client) = start("shell", vec![says("ok"), says("ok")]);
    let id = session(&client, &root).await;
    let result = client
        .shell(id.clone(), "echo saida-do-shell".into())
        .await
        .expect("shell");
    assert!(
        result.content.contains("saida-do-shell"),
        "{}",
        result.content
    );
    client
        .remember(id.clone(), "use pnpm".into())
        .await
        .expect("remember");
    client
        .remember(id.clone(), "rode os testes".into())
        .await
        .expect("remember");
    let memory = client.memory(id.clone()).await.expect("memory");
    assert_eq!(memory, "- use pnpm\n- rode os testes\n");
    say(&client, &id, "e agora?").await;
    let sent = last_user(&backend);
    assert!(sent.starts_with("e agora?"), "{sent}");
    assert!(
        sent.contains("echo saida-do-shell") && sent.contains("use pnpm"),
        "{sent}"
    );
    say(&client, &id, "de novo").await;
    assert_eq!(last_user(&backend), "de novo", "told once");
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn memory_is_not_written_through_a_link() {
    let (root, _, client) = start("link", vec![]);
    let outside = root.parent().expect("base").join("alvo");
    fs::write(&outside, "").expect("target");
    std::os::unix::fs::symlink(&outside, root.join("YAI.md")).expect("link");
    let id = session(&client, &root).await;
    assert!(client.remember(id.clone(), "x".into()).await.is_err());
    assert!(client.memory(id).await.is_err());
    assert_eq!(fs::read_to_string(outside).expect("read"), "");
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn dropping_a_shell_command_stops_it() {
    let (root, _, client) = start("stop", vec![]);
    let id = session(&client, &root).await;
    let running = client.shell(id.clone(), "sleep 3; touch tarde".into());
    assert!(
        tokio::time::timeout(Duration::from_millis(500), running)
            .await
            .is_err()
    );
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert!(!root.join("tarde").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn going_back_drops_the_later_messages_and_restores_their_files() {
    let script = vec![
        call("write_file", json!({"path": "um.txt", "content": "1"})),
        says("feito um"),
        call("write_file", json!({"path": "dois.txt", "content": "2"})),
        says("feito dois"),
        says("outra"),
    ];
    let (root, backend, client) = start("back", script);
    let id = session(&client, &root).await;
    say(&client, &id, "crie um").await;
    say(&client, &id, "crie dois").await;
    let turns = client.turns(id.clone()).await.expect("turns");
    let shown: Vec<_> = turns
        .iter()
        .map(|t| (t.text.as_str(), t.files.clone()))
        .collect();
    assert_eq!(
        shown,
        [
            ("crie um", vec!["dois.txt".to_owned(), "um.txt".to_owned()]),
            ("crie dois", vec!["dois.txt".to_owned()]),
        ]
    );
    let text = client.rewind(id.clone(), 1, true).await.expect("rewind");
    assert_eq!(text, "crie dois");
    assert!(root.join("um.txt").exists() && !root.join("dois.txt").exists());
    say(&client, &id, "outra coisa").await;
    let requests = backend.requests();
    let messages = &requests.last().expect("request").messages;
    assert!(!messages.iter().any(|m| m.content.contains("crie dois")));
    assert!(messages.iter().any(|m| m.content.contains("crie um")));
    // Only the conversation: the file stays.
    client.rewind(id.clone(), 0, false).await.expect("rewind");
    assert!(root.join("um.txt").exists());
    assert!(client.turns(id).await.expect("turns").is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_changed_by_hand_is_not_undone() {
    let script = vec![
        call("write_file", json!({"path": "um.txt", "content": "1"})),
        says("feito"),
    ];
    let (root, _, client) = start("hand", script);
    let id = session(&client, &root).await;
    say(&client, &id, "crie um").await;
    fs::write(root.join("um.txt"), "meu").expect("edit");
    let error = client
        .rewind(id.clone(), 0, true)
        .await
        .expect_err("refused");
    assert!(error.to_string().contains("um.txt"), "{error}");
    assert_eq!(
        client.turns(id).await.expect("turns").len(),
        1,
        "nothing was dropped"
    );
    assert_eq!(
        fs::read_to_string(root.join("um.txt")).expect("read"),
        "meu"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn notes_survive_a_discarded_turn_and_a_stopped_command_is_told() {
    // No script for the first turn: it fails without producing anything.
    let (root, backend, client) = start("lost", vec![]);
    let id = session(&client, &root).await;
    client
        .remember(id.clone(), "use pnpm".into())
        .await
        .expect("remember");
    let stopped = client.shell(id.clone(), "sleep 3".into());
    assert!(
        tokio::time::timeout(Duration::from_millis(300), stopped)
            .await
            .is_err()
    );
    for text in ["um", "dois"] {
        let mut events = client.events(id.clone());
        client
            .send(id.clone(), UserInput { text: text.into() })
            .await
            .expect("send");
        until_end(&mut events).await;
    }
    let sent = last_user(&backend);
    assert!(sent.starts_with("dois"), "{sent}");
    assert!(
        sent.contains("use pnpm") && sent.contains("interrupted"),
        "{sent}"
    );
}

async fn until_end(events: &mut (impl StreamExt<Item = Event> + Unpin)) {
    loop {
        let event = tokio::time::timeout(Duration::from_secs(30), events.next())
            .await
            .expect("in time")
            .expect("event");
        if matches!(event, Event::Error { .. } | Event::Result { .. }) {
            return;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_huge_memory_file_still_works() {
    let (root, _, client) = start("big", vec![]);
    fs::write(root.join("YAI.md"), "ç".repeat(40_000)).expect("memory");
    let id = session(&client, &root).await;
    client.memory(id.clone()).await.expect("read");
    client.remember(id, "fim".into()).await.expect("remember");
    let all = fs::read_to_string(root.join("YAI.md")).expect("read");
    assert!(all.ends_with("ç\n- fim\n"));
}
