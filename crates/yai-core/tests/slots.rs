//! Which session's cache is in the server's slot (task 03.1).

use std::sync::Arc;

use futures_util::StreamExt;
use yai_core::{Core, CoreClient, InProcess};
use yai_inference::{ChatChunk, FakeBackend};
use yai_protocol::{Event, SessionId, SessionOpts, UserInput};

async fn turn(client: &InProcess, id: &SessionId) {
    let mut events = client.events(id.clone());
    let input = UserInput { text: "oi".into() };
    client.send(id.clone(), input).await.expect("send");
    while let Some(event) = events.next().await {
        if matches!(event, Event::Result { .. } | Event::Error { .. }) {
            return;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_slot_is_kept_and_given_back_when_sessions_change() {
    let answers = (0..4).map(|_| vec![ChatChunk::Token("ok".into())]);
    let backend = Arc::new(FakeBackend::new(answers));
    let client = InProcess(Core::new(backend.clone()));
    let opts: SessionOpts = serde_json::from_value(serde_json::json!({"workspace": "",
        "mode": "manual", "language": "pt-BR", "on_question": "skip", "allow": [], "deny": []}))
    .expect("opts");
    let first = client.start_session(opts.clone()).await.expect("first");
    let second = client.start_session(opts).await.expect("second");
    turn(&client, &first).await;
    turn(&client, &first).await;
    turn(&client, &second).await;
    client.0.save_cache().await;

    let (a, b) = (first.0, second.0);
    let expected = [
        format!("restore {a}"),
        format!("save {a}"),
        format!("restore {b}"),
        format!("save {b}"),
    ];
    assert_eq!(backend.cache_calls(), expected);
}

#[tokio::test]
async fn nothing_is_saved_before_any_turn() {
    let backend = Arc::new(FakeBackend::new([]));
    Core::new(backend.clone()).save_cache().await;
    assert!(backend.cache_calls().is_empty());
}
