//! The core against scripted backends.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use futures_util::{StreamExt, stream};
use yai_core::*;
use yai_inference::*;
use yai_protocol::*;

fn client(script: Vec<FakeReply>) -> (InProcess, Arc<FakeBackend>) {
    let backend = Arc::new(FakeBackend::replies(script));
    (InProcess(Core::new(backend.clone())), backend)
}

fn answer(parts: &[&str]) -> FakeReply {
    FakeReply::Answer(
        parts
            .iter()
            .map(|p| ChatChunk::Token((*p).into()))
            .collect(),
    )
}

async fn turn(client: &InProcess, id: &SessionId, text: &str) -> Vec<Event> {
    let mut events = client.events(id.clone());
    client
        .send(id.clone(), UserInput { text: text.into() })
        .await
        .expect("send");
    let mut got = Vec::new();
    while let Some(event) = events.next().await {
        let last = matches!(
            event,
            Event::Result { .. } | Event::Error { .. } | Event::Interrupted
        );
        got.push(event);
        if last {
            break;
        }
    }
    got
}

#[tokio::test]
async fn a_turn_streams_tokens_then_the_result_and_history_only_grows() {
    let (client, backend) = client(vec![answer(&["Olá", "!"]), answer(&["tchau"])]);
    let id = client
        .start_session(SessionOpts::default())
        .await
        .expect("session");
    assert_eq!(
        turn(&client, &id, "oi").await,
        [
            Event::Token {
                text: "Olá".into()
            },
            Event::Token { text: "!".into() },
            Event::Result {
                text: "Olá!".into(),
                usage: Usage::default(),
                truncated: false,
            },
        ]
    );
    turn(&client, &id, "até").await;
    let requests = backend.requests();
    assert_eq!(requests[1].messages[..1], requests[0].messages[..]);
    let history: Vec<_> = requests[1]
        .messages
        .iter()
        .map(|m| (m.role, m.content.as_str()))
        .collect();
    assert_eq!(
        history,
        [
            (Role::User, "oi"),
            (Role::Assistant, "Olá!"),
            (Role::User, "até")
        ]
    );
}

#[tokio::test]
async fn a_failed_turn_reports_the_error_and_leaves_history_clean() {
    let (client, backend) = client(vec![
        FakeReply::Fail(InferenceError::Unavailable),
        FakeReply::Broken(
            vec![ChatChunk::Token("meio".into())],
            InferenceError::Truncated,
        ),
        answer(&["ok"]),
    ]);
    let id = client
        .start_session(SessionOpts::default())
        .await
        .expect("session");
    for text in ["um", "dois"] {
        let events = turn(&client, &id, text).await;
        assert!(
            matches!(events.last(), Some(Event::Error { .. })),
            "{events:?}"
        );
    }
    turn(&client, &id, "três").await;
    assert_eq!(backend.requests()[2].messages.len(), 1);
}

/// Sends one token and then never finishes.
struct Endless;

#[async_trait]
impl InferenceBackend for Endless {
    async fn chat(&self, _: ChatRequest) -> Result<ChatStream, InferenceError> {
        let first = stream::iter([Ok(ChatChunk::Token("a".into()))]);
        Ok(Box::pin(first.chain(stream::pending())))
    }
    async fn embed(&self, _: &[String]) -> Result<Vec<Vec<f32>>, InferenceError> {
        Err(InferenceError::Unsupported("embeddings"))
    }
    async fn tokenize(&self, _: &str) -> Result<Vec<u32>, InferenceError> {
        Err(InferenceError::Unsupported("tokenization"))
    }
    fn capabilities(&self) -> BackendCaps {
        BackendCaps {
            context: None,
            vision: false,
            native_tools: false,
            grammar: false,
        }
    }
}

#[tokio::test]
async fn interrupting_ends_the_turn_and_frees_the_session() {
    let client = InProcess(Core::new(Arc::new(Endless)));
    let id = client
        .start_session(SessionOpts::default())
        .await
        .expect("session");
    let mut events = client.events(id.clone());
    let input = |text: &str| UserInput { text: text.into() };
    client.send(id.clone(), input("oi")).await.expect("send");
    assert_eq!(events.next().await, Some(Event::Token { text: "a".into() }));
    assert!(matches!(
        client.send(id.clone(), input("de novo")).await,
        Err(CoreError::Busy)
    ));

    client.interrupt(id.clone()).await.expect("interrupt");
    let ended = tokio::time::timeout(Duration::from_secs(1), events.next()).await;
    assert_eq!(ended.expect("in time"), Some(Event::Interrupted));
    client
        .send(id.clone(), input("agora"))
        .await
        .expect("free again");
}

#[tokio::test]
async fn unknown_sessions_and_approvals_are_errors() {
    let (client, _) = client(vec![]);
    let nobody = SessionId("x".into());
    assert!(matches!(
        client
            .send(nobody.clone(), UserInput { text: "oi".into() })
            .await,
        Err(CoreError::UnknownSession)
    ));
    assert!(client.events(nobody).next().await.is_none());
    let id = client
        .start_session(SessionOpts::default())
        .await
        .expect("session");
    let result = client
        .respond_approval(id, ApprovalId("a".into()), Decision::AllowOnce)
        .await;
    assert!(matches!(result, Err(CoreError::NoSuchApproval)));
}

#[tokio::test]
async fn chat_once_returns_the_whole_answer() {
    let core = Core::new(Arc::new(FakeBackend::new([vec![ChatChunk::Token(
        "oi".into(),
    )]])));
    assert_eq!(core.chat_once("olá").await.expect("answer"), "oi");
}

#[test]
fn picks_the_profile_model_when_installed_and_otherwise_what_there_is() {
    let installed = ["a".to_owned(), "b".to_owned()];
    assert_eq!(pick_model(None, "b", &installed), Some("b"));
    assert_eq!(pick_model(None, "z", &installed), Some("a"));
    assert_eq!(pick_model(Some("b"), "a", &installed), Some("b"));
    assert_eq!(pick_model(Some("z"), "a", &installed), None);
    assert_eq!(pick_model(None, "a", &[]), None);
}

#[tokio::test]
async fn an_answer_cut_by_the_limit_says_so() {
    let (client, _) = client(vec![FakeReply::Answer(vec![
        ChatChunk::Token("meio".into()),
        ChatChunk::Done {
            finish: FinishReason::Length,
            usage: Usage::default(),
        },
    ])]);
    let id = client
        .start_session(SessionOpts::default())
        .await
        .expect("session");
    let events = turn(&client, &id, "oi").await;
    assert!(
        matches!(
            events.last(),
            Some(Event::Result {
                truncated: true,
                ..
            })
        ),
        "{events:?}"
    );
}

/// Never answers the first request, then behaves.
struct Silent(Arc<FakeBackend>, std::sync::atomic::AtomicBool);

#[async_trait]
impl InferenceBackend for Silent {
    async fn chat(&self, request: ChatRequest) -> Result<ChatStream, InferenceError> {
        if !self.1.swap(true, std::sync::atomic::Ordering::SeqCst) {
            std::future::pending::<()>().await;
        }
        self.0.chat(request).await
    }
    async fn embed(&self, inputs: &[String]) -> Result<Vec<Vec<f32>>, InferenceError> {
        self.0.embed(inputs).await
    }
    async fn tokenize(&self, text: &str) -> Result<Vec<u32>, InferenceError> {
        self.0.tokenize(text).await
    }
    fn capabilities(&self) -> BackendCaps {
        self.0.capabilities()
    }
}

#[tokio::test]
async fn interrupting_before_any_answer_leaves_no_trace_in_history() {
    let fake = Arc::new(FakeBackend::new([vec![ChatChunk::Token("ok".into())]]));
    let silent = Arc::new(Silent(fake.clone(), false.into()));
    let client = InProcess(Core::new(silent.clone()));
    let id = client
        .start_session(SessionOpts::default())
        .await
        .expect("session");
    client
        .send(id.clone(), UserInput { text: "um".into() })
        .await
        .expect("send");
    // Interrupt only once the request is in the backend's hands.
    while !silent.1.load(std::sync::atomic::Ordering::SeqCst) {
        tokio::task::yield_now().await;
    }
    client.interrupt(id.clone()).await.expect("interrupt");
    turn(&client, &id, "dois").await;
    let messages = &fake.requests()[0].messages;
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].content, "dois");
}

struct Panics;

#[async_trait]
impl InferenceBackend for Panics {
    async fn chat(&self, _: ChatRequest) -> Result<ChatStream, InferenceError> {
        panic!("backend bug")
    }
    async fn embed(&self, _: &[String]) -> Result<Vec<Vec<f32>>, InferenceError> {
        Err(InferenceError::Unsupported("embeddings"))
    }
    async fn tokenize(&self, _: &str) -> Result<Vec<u32>, InferenceError> {
        Err(InferenceError::Unsupported("tokenization"))
    }
    fn capabilities(&self) -> BackendCaps {
        BackendCaps {
            context: None,
            vision: false,
            native_tools: false,
            grammar: false,
        }
    }
}

#[tokio::test]
async fn a_crashing_turn_ends_with_an_error_instead_of_hanging() {
    let core = Core::new(Arc::new(Panics));
    let answer = tokio::time::timeout(Duration::from_secs(2), core.chat_once("oi")).await;
    assert!(matches!(answer, Ok(Err(CoreError::Turn(_)))), "{answer:?}");
}
