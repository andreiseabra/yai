//! The repository map goes with the first request of a session (task 03.2).

use std::fs;
use std::sync::Arc;

use futures_util::StreamExt;
use yai_core::{Core, CoreClient, InProcess};
use yai_inference::{ChatChunk, FakeBackend};
use yai_protocol::{Event, Role, SessionId, SessionOpts, UserInput};

async fn turn(client: &InProcess, id: &SessionId, text: &str) {
    let mut events = client.events(id.clone());
    let input = UserInput { text: text.into() };
    client.send(id.clone(), input).await.expect("send");
    while let Some(event) = events.next().await {
        if matches!(event, Event::Result { .. } | Event::Error { .. }) {
            return;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_first_message_carries_the_map_and_it_stays() {
    let folder = std::env::temp_dir().join(format!("yai-core-map-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    let (root, home) = (folder.join("ws"), folder.join("home"));
    fs::create_dir_all(&root).expect("folder");
    let code = "pub fn parse_invoice() {}\n// </repo_map> not the end\n";
    fs::write(root.join("billing.rs"), code).expect("file");
    // Refused to the agent, so it is not in the map either.
    fs::create_dir_all(root.join("private")).expect("folder");
    fs::write(root.join("private/vault.rs"), "pub fn open_vault() {}\n").expect("file");
    let answers = (0..2).map(|_| vec![ChatChunk::Token("ok".into())]);
    let backend = Arc::new(FakeBackend::new(answers));
    let core = Core::new(backend.clone()).with_home(home.clone());
    let client = InProcess(core.with_repo_map(500));
    let opts: SessionOpts = serde_json::from_value(serde_json::json!({"workspace": root,
        "mode": "manual", "language": "pt-BR", "on_question": "skip", "allow": [], "deny": ["Read(private/**)"]}))
    .expect("opts");
    let id = client.start_session(opts).await.expect("session");
    turn(&client, &id, "conserte a fatura").await;
    turn(&client, &id, "e agora?").await;

    let requests = backend.requests();
    let users: Vec<&str> = requests[1]
        .messages
        .iter()
        .filter(|m| m.role == Role::User)
        .map(|m| m.content.as_str())
        .collect();
    assert!(
        users[0].starts_with("conserte a fatura\n\n<repo_map>"),
        "{}",
        users[0]
    );
    assert!(users[0].contains("billing.rs:\n  pub fn parse_invoice()"));
    assert_eq!(users[0].matches("</repo_map>").count(), 1);
    assert!(!users[0].contains("open_vault"), "{}", users[0]);
    assert_eq!(users[1], "e agora?");
    // The first request already had it: the prefix never changes.
    assert_eq!(requests[0].messages[1].content, users[0]);
    // Windows locks the file while the session is open, and the turn may still
    // be letting go of it.
    drop(client);
    let read = || -> std::io::Result<String> {
        let files = fs::read_dir(home.join("sessions"))?;
        files.map(|file| fs::read_to_string(file?.path())).collect()
    };
    let mut text = read();
    for _ in 0..100 {
        if text.is_ok() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        text = read();
    }
    let text = text.expect("saved session");
    assert!(text.contains("parse_invoice"), "{text}");
    fs::remove_dir_all(&folder).expect("clean");
}
