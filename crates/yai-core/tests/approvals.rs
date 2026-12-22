//! An approval goes out as an event and comes back as a decision.

use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use serde_json::json;
use yai_core::{Core, CoreClient, InProcess};
use yai_inference::FakeBackend;
use yai_protocol::{Decision, Event, SessionOpts, ToolCall, ToolCallId};

fn call() -> ToolCall {
    ToolCall {
        id: ToolCallId("1".into()),
        name: "run_command".into(),
        arguments: json!({"cmd": "make"}),
    }
}

#[tokio::test]
async fn the_answer_reaches_whoever_asked_and_only_once() {
    let core = Core::new(Arc::new(FakeBackend::new(vec![])));
    let client = InProcess(core.clone());
    let session = client
        .start_session(SessionOpts::default())
        .await
        .expect("session");
    let mut events = client.events(session.clone());
    let answer = core
        .request_approval(&session, call(), "make".into(), Some("Shell(make)".into()))
        .expect("request");
    let Some(Event::ApprovalNeeded { request }) = events.next().await else {
        panic!("no request");
    };
    assert_eq!(request.allow_always_pattern.as_deref(), Some("Shell(make)"));
    let decision = Decision::AllowOnce;
    client
        .respond_approval(session.clone(), request.id.clone(), decision.clone())
        .await
        .expect("respond");
    assert_eq!(answer.await, decision);
    assert!(
        client
            .respond_approval(session.clone(), request.id, decision)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn interrupting_counts_as_a_refusal() {
    let core = Core::new(Arc::new(FakeBackend::new(vec![])));
    let client = InProcess(core.clone());
    let session = client
        .start_session(SessionOpts::default())
        .await
        .expect("session");
    let answer = core
        .request_approval(&session, call(), "make".into(), None)
        .expect("request");
    client.interrupt(session.clone()).await.expect("interrupt");
    let decision = tokio::time::timeout(Duration::from_secs(2), answer)
        .await
        .expect("no hang");
    assert!(matches!(decision, Decision::Deny { .. }));
}
