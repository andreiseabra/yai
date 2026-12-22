//! Compaction (task 03.5).

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use futures_util::StreamExt;
use serde_json::json;
use yai_core::{Core, CoreClient, InProcess};
use yai_inference::{ChatChunk, FakeBackend};
use yai_protocol::{Event, Role, SessionId, SessionOpts, ToolCall, ToolCallId, UserInput};

fn says(text: &str) -> Vec<ChatChunk> {
    vec![ChatChunk::Token(text.into())]
}

fn reads(n: usize) -> Vec<ChatChunk> {
    vec![ChatChunk::ToolCall(ToolCall {
        id: ToolCallId(format!("c{n}")),
        name: "read_file".into(),
        arguments: json!({"path": format!("f{n}.txt")}),
    })]
}

fn folder(name: &str) -> (PathBuf, PathBuf) {
    let base = std::env::temp_dir().join(format!("yai-compact-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(base.join("ws")).expect("folder");
    for n in 0..4 {
        fs::write(base.join(format!("ws/f{n}.txt")), "x".repeat(3000)).expect("file");
    }
    (base.join("ws"), base.join("home"))
}

fn opts(root: &std::path::Path) -> SessionOpts {
    serde_json::from_value(json!({"workspace": root, "mode": "manual",
        "language": "pt-BR", "on_question": "skip", "allow": [], "deny": []}))
    .expect("opts")
}

async fn turn(client: &InProcess, id: &SessionId, text: &str) -> Vec<Event> {
    let mut events = client.events(id.clone());
    let input = UserInput { text: text.into() };
    client.send(id.clone(), input).await.expect("send");
    let mut all = Vec::new();
    while let Some(event) = events.next().await {
        let done = matches!(event, Event::Result { .. } | Event::Error { .. });
        all.push(event);
        if done {
            break;
        }
    }
    all
}

#[tokio::test(flavor = "multi_thread")]
async fn a_long_turn_is_summarised_half_way_and_the_last_results_stay() {
    let (root, home) = folder("turn");
    // Three reads, then the window is full: a summary, and the turn goes on.
    let backend = Arc::new(FakeBackend::new([
        reads(0),
        reads(1),
        reads(2),
        says("Objetivo: ler tudo"),
        says("pronto"),
    ]));
    let core = Core::new(backend.clone()).with_home(home.clone());
    let client = InProcess(core.with_compaction_at(1200));
    let id = client.start_session(opts(&root)).await.expect("session");
    let events = turn(&client, &id, "leia os arquivos").await;
    assert!(
        events.iter().any(
            |e| matches!(e, Event::Compacted { before_tokens, after_tokens }
            if after_tokens < before_tokens)
        ),
        "{events:?}"
    );

    let requests = backend.requests();
    let asked = &requests[3].messages[1].content;
    assert!(
        asked.contains("[agent used read_file]") && asked.contains("[…]"),
        "{asked}"
    );
    let after = &requests[4].messages;
    let roles: Vec<Role> = after.iter().map(|m| m.role).collect();
    let turn_of_summary = [Role::System, Role::User, Role::Assistant, Role::User];
    assert_eq!(roles[..4], turn_of_summary);
    assert_eq!(roles[4..], [Role::Assistant, Role::Tool]);
    let summary = &after[1].content;
    assert!(summary.starts_with("<summary>\n") && summary.contains("Objetivo: ler tudo"));
    assert_eq!(after[3].content, "leia os arquivos");

    // Reopened, the session is what it became.
    drop(client);
    let backend = Arc::new(FakeBackend::new([says("de novo")]));
    let client = InProcess(Core::new(backend.clone()).with_home(home));
    let mut again = None;
    for _ in 0..100 {
        again = client.resume_session(id.clone(), opts(&root)).await.ok();
        if again.is_some() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    turn(&client, &again.expect("resumed"), "e agora?").await;
    let messages = &backend.requests()[0].messages;
    assert!(messages[1].content.starts_with("<summary>"), "{messages:?}");
    assert_eq!(messages.len(), 8);
}

#[tokio::test(flavor = "multi_thread")]
async fn compacting_by_hand_keeps_the_summary_and_a_failure_keeps_everything() {
    let (root, home) = folder("hand");
    let backend = Arc::new(FakeBackend::new([
        says(&"a".repeat(400)),
        says(&"b".repeat(400)),
        says(""),
        says("Objetivo: conversar"),
        says("ok"),
    ]));
    let core = Core::new(backend.clone()).with_home(home);
    let client = InProcess(core);
    let id = client.start_session(opts(&root)).await.expect("session");
    assert_eq!(client.compact(id.clone()).await.expect("nothing"), None);
    turn(&client, &id, "um").await;
    turn(&client, &id, "dois").await;
    // An empty summary replaces nothing.
    assert_eq!(client.compact(id.clone()).await.expect("empty"), None);
    let (before, after) = client.compact(id.clone()).await.expect("ok").expect("done");
    assert!(after < before);
    assert_eq!(
        client
            .context_use(id.clone())
            .await
            .expect("use")
            .tool_results,
        0
    );
    turn(&client, &id, "tres").await;
    let messages = &backend.requests()[4].messages;
    let roles: Vec<Role> = messages.iter().map(|m| m.role).collect();
    assert_eq!(
        roles,
        [Role::System, Role::User, Role::Assistant, Role::User]
    );
}
