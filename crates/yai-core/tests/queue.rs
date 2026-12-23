//! Sending while a turn runs, and the codes of what goes wrong.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use serde_json::json;
use yai_core::{Attachment, Core, CoreClient, InProcess};
use yai_inference::{ChatChunk, FakeBackend};
use yai_protocol::{
    Decision, Event, Role, SessionId, SessionOpts, ToolCall, ToolCallId, UserInput,
};

fn folder(name: &str) -> (PathBuf, PathBuf) {
    let base = std::env::temp_dir().join(format!("yai-queue-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(base.join("ws")).expect("folder");
    (base.join("ws"), base.join("home"))
}

fn writes() -> Vec<ChatChunk> {
    vec![ChatChunk::ToolCall(ToolCall {
        id: ToolCallId("w".into()),
        name: "write_file".into(),
        arguments: json!({"path": "x.txt", "content": "x"}),
    })]
}

fn says(text: &str) -> Vec<ChatChunk> {
    vec![ChatChunk::Token(text.into())]
}

fn input(text: &str) -> UserInput {
    UserInput { text: text.into() }
}

type Events = futures_util::stream::BoxStream<'static, Event>;

async fn until(events: &mut Events, wanted: fn(&Event) -> bool) -> Vec<Event> {
    let mut all = Vec::new();
    loop {
        let event = tokio::time::timeout(Duration::from_secs(30), events.next())
            .await
            .expect("in time")
            .expect("event");
        let found = wanted(&event);
        all.push(event);
        if found {
            return all;
        }
    }
}

/// A turn stopped at the question whether it may write.
async fn waiting(
    name: &str,
    script: Vec<Vec<ChatChunk>>,
) -> (
    Core,
    Arc<FakeBackend>,
    SessionId,
    Events,
    yai_protocol::ApprovalId,
) {
    let (root, home) = folder(name);
    let backend = Arc::new(FakeBackend::new(script));
    let core = Core::new(backend.clone()).with_home(home);
    let client = InProcess(core.clone());
    let opts: SessionOpts = serde_json::from_value(json!({"workspace": root, "mode": "manual",
            "language": "pt-BR", "on_question": "skip", "allow": [], "deny": []}))
    .expect("opts");
    let id = client.start_session(opts).await.expect("session");
    let mut events = client.events(id.clone());
    client.send(id.clone(), input("faça")).await.expect("send");
    let seen = until(&mut events, |e| matches!(e, Event::ApprovalNeeded { .. })).await;
    let Some(Event::ApprovalNeeded { request }) = seen.last() else {
        panic!("{seen:?}");
    };
    let approval = request.id.clone();
    (core, backend, id, events, approval)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_sent_while_busy_reaches_the_model_at_the_next_step() {
    let (core, backend, id, mut events, approval) =
        waiting("next", vec![writes(), says("pronto")]).await;
    let files = [Attachment::Upload {
        name: "n.md".into(),
        body: "nota".into(),
    }];
    let queued = core.send_or_queue(id.clone(), input("e mais isto"), &files);
    assert!(queued.expect("queued"));
    InProcess(core.clone())
        .respond_approval(id.clone(), approval, Decision::AllowOnce)
        .await
        .expect("approve");
    let seen = until(&mut events, |e| matches!(e, Event::Result { .. })).await;
    assert!(
        seen.iter()
            .any(|e| matches!(e, Event::UserMessage { text, attachments }
            if text == "e mais isto" && attachments == &["n.md"])),
        "{seen:?}"
    );
    let messages = &backend.requests()[1].messages;
    let last = messages.last().expect("last");
    assert_eq!(last.role, Role::User);
    assert!(last.content.starts_with("e mais isto") && last.content.contains("nota"));
    // Appended only: what was sent before is the start of what is sent after.
    let before = &backend.requests()[0].messages;
    assert_eq!(&messages[..before.len()], &before[..]);
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelling_drops_what_was_queued_and_says_so() {
    let (core, _, id, mut events, _) = waiting("drop", vec![writes()]).await;
    core.send_or_queue(id.clone(), input("esquece"), &[])
        .expect("queued");
    InProcess(core.clone())
        .interrupt(id.clone())
        .await
        .expect("interrupt");
    let seen = until(&mut events, |e| matches!(e, Event::Interrupted)).await;
    assert!(
        seen.iter()
            .any(|e| matches!(e, Event::QueuedDropped { messages }
            if messages == &["esquece"])),
        "{seen:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_turn_has_a_code() {
    let (core, _, id, mut events, approval) = waiting("code", vec![writes()]).await;
    InProcess(core.clone())
        .respond_approval(id, approval, Decision::AllowOnce)
        .await
        .expect("approve");
    let seen = until(&mut events, |e| matches!(e, Event::Error { .. })).await;
    assert!(
        matches!(seen.last(), Some(Event::Error { code, .. }) if code == "model_error"),
        "{seen:?}"
    );
}

/// What the next request holds of a conversation after a turn that was
/// stopped or failed.
async fn kept(name: &str, stop: bool) -> Vec<String> {
    let (core, backend, id, mut events, approval) = waiting(name, vec![writes()]).await;
    let client = InProcess(core.clone());
    if stop {
        core.send_or_queue(id.clone(), input("e mais"), &[])
            .expect("queued");
    }
    client
        .respond_approval(id.clone(), approval, Decision::AllowOnce)
        .await
        .expect("approve");
    until(&mut events, |e| matches!(e, Event::Error { .. })).await;
    client.send(id.clone(), input("fim")).await.expect("send");
    until(&mut events, |e| matches!(e, Event::Error { .. })).await;
    let last = backend.requests().pop().expect("request");
    last.messages.into_iter().map(|m| m.content).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_delivered_message_survives_a_turn_that_fails() {
    let messages = kept("survive", true).await;
    assert!(messages.iter().any(|m| m == "e mais"), "{messages:?}");
}
