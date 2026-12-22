//! The agent's questions: asked, validated, answered, and kept across restarts.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use futures_util::stream::BoxStream;
use serde_json::{Value, json};
use yai_core::{Core, CoreClient, InProcess};
use yai_inference::{ChatChunk, FakeBackend, FinishReason};
use yai_protocol::{
    Answer, Event, OnQuestion, QuestionRequest, Role, SessionId, SessionOpts, ToolCall, ToolCallId,
    Usage, UserInput,
};

fn project(name: &str) -> (PathBuf, PathBuf) {
    let base = std::env::temp_dir().join(format!("yai-ask-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(base.join("project")).expect("dir");
    (base.join("project"), base.join("yai"))
}

fn done(finish: FinishReason) -> ChatChunk {
    ChatChunk::Done {
        finish,
        usage: Usage::default(),
    }
}

fn says(text: &str) -> Vec<ChatChunk> {
    vec![ChatChunk::Token(text.into()), done(FinishReason::Stop)]
}

fn question() -> Value {
    json!({"id": "q1", "header": "Auth", "question": "Qual login?",
        "options": [{"label": "Cookie (Recomendado)"}, {"label": "JWT", "description": "móvel"}]})
}

fn asks(questions: Value) -> Vec<ChatChunk> {
    let call = ToolCall {
        id: ToolCallId("1".into()),
        name: "ask_user".into(),
        arguments: json!({ "questions": questions }),
    };
    vec![ChatChunk::ToolCall(call), done(FinishReason::ToolCalls)]
}

fn answers(id: &str, selected: &[&str], other: Option<&str>) -> BTreeMap<String, Answer> {
    let answer = Answer {
        selected: selected.iter().map(|s| (*s).to_owned()).collect(),
        other_text: other.map(str::to_owned),
        skipped: false,
    };
    BTreeMap::from([(id.to_owned(), answer)])
}

type Events = BoxStream<'static, Event>;

async fn next(events: &mut Events) -> Event {
    tokio::time::timeout(Duration::from_secs(30), events.next())
        .await
        .expect("in time")
        .expect("event")
}

async fn asked(events: &mut Events) -> QuestionRequest {
    loop {
        match next(events).await {
            Event::QuestionRequested { request } => return request,
            Event::Result { .. } | Event::Error { .. } => panic!("ended without asking"),
            _ => {}
        }
    }
}

/// Everything up to the end of the turn.
async fn rest(events: &mut Events) -> Vec<Event> {
    let mut seen = Vec::new();
    loop {
        let event = next(events).await;
        let over = matches!(
            event,
            Event::Result { .. } | Event::Error { .. } | Event::Interrupted
        );
        seen.push(event);
        if over {
            return seen;
        }
    }
}

async fn begin(
    client: &InProcess,
    root: &std::path::Path,
    on_question: OnQuestion,
) -> (SessionId, Events) {
    let opts = SessionOpts {
        workspace: root.to_string_lossy().into_owned(),
        on_question,
        ..SessionOpts::default()
    };
    let id = client.start_session(opts).await.expect("session");
    let events = client.events(id.clone());
    client
        .send(
            id.clone(),
            UserInput {
                text: "faça o login".into(),
            },
        )
        .await
        .expect("send");
    (id, events)
}

/// The content of the last tool message the model got.
fn told(backend: &FakeBackend) -> String {
    let requests = backend.requests();
    let messages = &requests.last().expect("request").messages;
    messages
        .iter()
        .rev()
        .find(|m| m.role == Role::Tool)
        .expect("tool")
        .content
        .clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_answer_goes_back_to_the_model_and_bad_ones_are_refused() {
    let (root, home) = project("answer");
    let backend = Arc::new(FakeBackend::new(vec![
        asks(json!([question()])),
        says("feito"),
    ]));
    let client = InProcess(Core::new(backend.clone()).with_home(home));
    let (id, mut events) = begin(&client, &root, OnQuestion::Ask).await;
    let request = asked(&mut events).await;
    assert_eq!(request.questions[0].question, "Qual login?");
    assert!(request.questions[0].allow_other);

    for bad in [
        BTreeMap::new(),
        answers("q2", &["JWT"], None),
        answers("q1", &["SAML"], None),
        answers("q1", &["JWT", "Cookie (Recomendado)"], None),
        answers("q1", &["JWT"], Some("e mais")),
        answers("q1", &[], None),
    ] {
        let refused = client
            .respond_question(id.clone(), request.question_id.clone(), bad.clone())
            .await;
        assert!(refused.is_err(), "{bad:?}");
    }
    client
        .respond_question(
            id.clone(),
            request.question_id.clone(),
            answers("q1", &["JWT"], None),
        )
        .await
        .expect("answer");
    // The first valid answer wins.
    let late = answers("q1", &["JWT"], None);
    assert!(
        client
            .respond_question(id, request.question_id.clone(), late)
            .await
            .is_err()
    );
    let seen = rest(&mut events).await;
    assert!(seen.iter().any(|e| matches!(e, Event::QuestionAnswered { question_id, .. } if *question_id == request.question_id)));
    let result: Value = serde_json::from_str(&told(&backend)).expect("json");
    assert_eq!(
        result,
        json!({"answers": {"q1": {"selected": ["JWT"], "other_text": null, "skipped": false}}})
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn malformed_questions_go_back_to_the_model() {
    let (root, home) = project("malformed");
    let one_option =
        json!([{"id": "q", "header": "H", "question": "?", "options": [{"label": "a"}]}]);
    let twice = json!([question(), question()]);
    let long = json!([{"id": "q", "header": "um cabeçalho longo", "question": "?", "options": [{"label": "a"}, {"label": "b"}]}]);
    let backend = Arc::new(FakeBackend::new(vec![
        asks(one_option),
        asks(twice),
        asks(long),
        says("ok"),
    ]));
    let client = InProcess(Core::new(backend.clone()).with_home(home));
    let (_, mut events) = begin(&client, &root, OnQuestion::Ask).await;
    let seen = rest(&mut events).await;
    assert!(
        !seen
            .iter()
            .any(|e| matches!(e, Event::QuestionRequested { .. })),
        "{seen:?}"
    );
    let results = seen
        .iter()
        .filter(|e| matches!(e, Event::ToolResult { result } if result.is_error))
        .count();
    assert_eq!(results, 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn without_anyone_to_answer_the_policy_decides() {
    for (policy, selected, skipped) in [
        (OnQuestion::First, json!(["Cookie (Recomendado)"]), false),
        (OnQuestion::Skip, json!([]), true),
    ] {
        let (root, home) = project(&format!("policy-{skipped}"));
        let backend = Arc::new(FakeBackend::new(vec![
            asks(json!([question()])),
            says("ok"),
        ]));
        let client = InProcess(Core::new(backend.clone()).with_home(home));
        let (_, mut events) = begin(&client, &root, policy).await;
        let seen = rest(&mut events).await;
        assert!(
            matches!(seen.last(), Some(Event::Result { .. })),
            "{seen:?}"
        );
        let result: Value = serde_json::from_str(&told(&backend)).expect("json");
        assert_eq!(result["answers"]["q1"]["selected"], selected);
        assert_eq!(result["answers"]["q1"]["skipped"], skipped);
    }
    let (root, home) = project("policy-fail");
    let backend = Arc::new(FakeBackend::new(vec![
        asks(json!([question()])),
        says("never"),
    ]));
    let client = InProcess(Core::new(backend.clone()).with_home(home));
    let (_, mut events) = begin(&client, &root, OnQuestion::Fail).await;
    let seen = rest(&mut events).await;
    // The question is shown, so that a script can print it.
    assert!(
        seen.iter()
            .any(|e| matches!(e, Event::QuestionRequested { .. }))
    );
    assert!(
        seen.iter()
            .any(|e| matches!(e, Event::QuestionCancelled { .. }))
    );
    assert!(matches!(seen.last(), Some(Event::Error { .. })), "{seen:?}");
    assert_eq!(backend.requests().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn interrupting_cancels_the_question() {
    let (root, home) = project("cancel");
    let backend = Arc::new(FakeBackend::new(vec![asks(json!([question()]))]));
    let client = InProcess(Core::new(backend).with_home(home));
    let (id, mut events) = begin(&client, &root, OnQuestion::Ask).await;
    let request = asked(&mut events).await;
    client.interrupt(id.clone()).await.expect("interrupt");
    let seen = rest(&mut events).await;
    assert!(
        seen.iter()
            .any(|e| matches!(e, Event::QuestionCancelled { .. })),
        "{seen:?}"
    );
    let late = answers("q1", &["JWT"], None);
    assert!(
        client
            .respond_question(id, request.question_id, late)
            .await
            .is_err()
    );
}

/// A runtime of its own, so that dropping it is like closing the program.
fn program() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("runtime")
}

#[test]
fn a_pending_question_survives_reopening_the_session() {
    let (root, home) = project("reopen");
    let first = program();
    let id = first.block_on(async {
        let backend = Arc::new(FakeBackend::new(vec![asks(json!([question()]))]));
        let client = InProcess(Core::new(backend).with_home(home.clone()));
        let (id, mut events) = begin(&client, &root, OnQuestion::Ask).await;
        asked(&mut events).await;
        id
    });
    drop(first);

    program().block_on(async {
        let backend = Arc::new(FakeBackend::new(vec![says("feito")]));
        let client = InProcess(Core::new(backend.clone()).with_home(home.clone()));
        client
            .resume_session(id.clone(), SessionOpts::default())
            .await
            .expect("resume");
        // Whoever connects now sees it again.
        let mut events = client.events(id.clone());
        let request = asked(&mut events).await;
        assert_eq!(request.questions[0].question, "Qual login?");
        client
            .respond_question(
                id.clone(),
                request.question_id,
                answers("q1", &[], Some("SAML")),
            )
            .await
            .expect("answer");
        rest(&mut events).await;
        let roles: Vec<Role> = backend.requests()[0]
            .messages
            .iter()
            .map(|m| m.role)
            .collect();
        assert_eq!(
            roles,
            [Role::System, Role::User, Role::Assistant, Role::Tool]
        );
        assert!(told(&backend).contains("SAML"));
    });
}

#[test]
fn a_new_message_drops_a_question_left_from_before() {
    let (root, home) = project("moved-on");
    let first = program();
    let id = first.block_on(async {
        let backend = Arc::new(FakeBackend::new(vec![asks(json!([question()]))]));
        let client = InProcess(Core::new(backend).with_home(home.clone()));
        let (id, mut events) = begin(&client, &root, OnQuestion::Ask).await;
        asked(&mut events).await;
        id
    });
    drop(first);

    program().block_on(async {
        let backend = Arc::new(FakeBackend::new(vec![says("ok")]));
        let client = InProcess(Core::new(backend.clone()).with_home(home.clone()));
        client
            .resume_session(id.clone(), SessionOpts::default())
            .await
            .expect("resume");
        let mut events = client.events(id.clone());
        asked(&mut events).await;
        client
            .send(
                id.clone(),
                UserInput {
                    text: "deixa pra lá".into(),
                },
            )
            .await
            .expect("send");
        let seen = rest(&mut events).await;
        assert!(
            seen.iter()
                .any(|e| matches!(e, Event::QuestionCancelled { .. })),
            "{seen:?}"
        );
        let roles: Vec<Role> = backend.requests()[0]
            .messages
            .iter()
            .map(|m| m.role)
            .collect();
        assert_eq!(
            roles,
            [
                Role::System,
                Role::User,
                Role::Assistant,
                Role::Tool,
                Role::User
            ]
        );
    });
}

/// Opens the saved session again, as after restarting the program.
async fn reopen(backend: &Arc<FakeBackend>, home: &std::path::Path, id: &SessionId) -> InProcess {
    let client = InProcess(Core::new(backend.clone()).with_home(home.to_owned()));
    client
        .resume_session(id.clone(), SessionOpts::default())
        .await
        .expect("resume");
    client
}

#[test]
fn a_question_interrupted_after_reopening_stays_interrupted() {
    let (root, home) = project("cancel-saved");
    let first = program();
    let (id, before) = first.block_on(async {
        // The second question of the session is the one left pending.
        let backend = Arc::new(FakeBackend::new(vec![
            asks(json!([question()])),
            asks(json!([question()])),
        ]));
        let client = InProcess(Core::new(backend).with_home(home.clone()));
        let (id, mut events) = begin(&client, &root, OnQuestion::Ask).await;
        let one = asked(&mut events).await;
        client
            .respond_question(
                id.clone(),
                one.question_id.clone(),
                answers("q1", &["JWT"], None),
            )
            .await
            .expect("answer");
        let two = asked(&mut events).await;
        assert_ne!(one.question_id, two.question_id);
        (id, two.question_id)
    });
    drop(first);

    let second = program();
    second.block_on(async {
        let backend = Arc::new(FakeBackend::default());
        let client = reopen(&backend, &home, &id).await;
        let mut events = client.events(id.clone());
        // A late answer must reach the same question and no other.
        assert_eq!(asked(&mut events).await.question_id, before);
        client.interrupt(id.clone()).await.expect("interrupt");
    });
    drop(second);

    program().block_on(async {
        let backend = Arc::new(FakeBackend::new(vec![says("ok")]));
        let client = reopen(&backend, &home, &id).await;
        let mut events = client.events(id.clone());
        client
            .send(id.clone(), UserInput { text: "e?".into() })
            .await
            .expect("send");
        let seen = rest(&mut events).await;
        assert!(
            !seen
                .iter()
                .any(|e| matches!(e, Event::QuestionRequested { .. })),
            "{seen:?}"
        );
        assert!(told(&backend).contains("interrupted"));
    });
}

#[tokio::test]
async fn an_answer_is_kept_when_the_turn_is_interrupted_right_after() {
    // One thread: the turn cannot run between the two calls.
    let (root, home) = project("late-interrupt");
    let backend = Arc::new(FakeBackend::new(vec![
        asks(json!([question()])),
        says("ok"),
    ]));
    let client = InProcess(Core::new(backend.clone()).with_home(home));
    let (id, mut events) = begin(&client, &root, OnQuestion::Ask).await;
    let request = asked(&mut events).await;
    let answer = answers("q1", &["JWT"], None);
    client
        .respond_question(id.clone(), request.question_id, answer)
        .await
        .expect("answer");
    client.interrupt(id.clone()).await.expect("interrupt");
    rest(&mut events).await;
    client
        .send(
            id,
            UserInput {
                text: "siga".into(),
            },
        )
        .await
        .expect("send");
    rest(&mut events).await;
    assert!(told(&backend).contains("JWT"), "{}", told(&backend));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_session_waiting_on_a_question_can_be_picked_up_again() {
    let (root, home) = project("pickup");
    let backend = Arc::new(FakeBackend::new(vec![
        asks(json!([question()])),
        says("feito"),
    ]));
    let client = InProcess(Core::new(backend).with_home(home));
    let (id, mut events) = begin(&client, &root, OnQuestion::Ask).await;
    let request = asked(&mut events).await;

    // Left for another conversation and opened again, as the app does.
    drop(events);
    let opts = SessionOpts::default();
    client
        .resume_session(id.clone(), opts.clone())
        .await
        .expect("resume");
    let mut events = client.events(id.clone());
    assert_eq!(asked(&mut events).await, request);
    // Whoever is already listening is told again.
    client
        .resume_session(id.clone(), opts)
        .await
        .expect("resume");
    assert_eq!(asked(&mut events).await, request);

    client
        .respond_question(id, request.question_id, answers("q1", &["JWT"], None))
        .await
        .expect("answer");
    let seen = rest(&mut events).await;
    assert!(matches!(seen.last(), Some(Event::Result { .. })));
}
