//! The loop with a scripted model and real tools.

use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{Value, json};
use yai_agent::{Host, Limits, run_turn, tools};
use yai_inference::{ChatChunk, FakeBackend, FakeReply, FinishReason, InferenceError};
use yai_protocol::{Decision, Event, Message, PermissionRule, Role, ToolCall, ToolCallId, Usage};
use yai_tools::Workspace;

struct Fake {
    messages: Mutex<Vec<Message>>,
    events: Mutex<Vec<Event>>,
    permission: PermissionRule,
    answer: Decision,
}

impl Fake {
    fn new(permission: PermissionRule, answer: Decision) -> Self {
        let ask = Message {
            role: Role::User,
            content: "faça".into(),
            tool_calls: Vec::new(),
            tool_call_id: None,
            attachments: Vec::new(),
        };
        Self {
            messages: Mutex::new(vec![ask]),
            events: Mutex::default(),
            permission,
            answer,
        }
    }

    fn allow() -> Self {
        Self::new(PermissionRule::Allow, Decision::AllowOnce)
    }

    /// The content of each tool message, in order.
    fn results(&self) -> Vec<String> {
        let messages = self.messages.lock().expect("lock");
        messages
            .iter()
            .filter(|m| m.role == Role::Tool)
            .map(|m| m.content.clone())
            .collect()
    }
}

#[async_trait]
impl Host for Fake {
    fn messages(&self) -> Vec<Message> {
        self.messages.lock().expect("lock").clone()
    }
    fn push(&self, message: Message) {
        self.messages.lock().expect("lock").push(message);
    }
    fn emit(&self, event: Event) {
        self.events.lock().expect("lock").push(event);
    }
    fn decide(&self, _call: &ToolCall) -> PermissionRule {
        self.permission
    }
    async fn approve(&self, _call: &ToolCall) -> Decision {
        self.answer.clone()
    }
}

fn workspace(name: &str) -> (Workspace, PathBuf) {
    let base = std::env::temp_dir().join(format!("yai-loop-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let root = base.join("project");
    fs::create_dir_all(&root).expect("dir");
    fs::write(root.join("a.txt"), "alfa\n").expect("write");
    fs::write(root.join("b.txt"), "beta\n").expect("write");
    (
        Workspace::new(root.clone()).checkpoints_in(base.join("yai")),
        root,
    )
}

fn done(finish: FinishReason) -> ChatChunk {
    let usage = Usage {
        input: 10,
        output: 2,
        reasoning: 0,
        ..Usage::default()
    };
    ChatChunk::Done { finish, usage }
}

fn calls(list: &[(&str, &str, Value)]) -> Vec<ChatChunk> {
    let mut chunks: Vec<ChatChunk> = list
        .iter()
        .map(|(id, name, arguments)| {
            ChatChunk::ToolCall(ToolCall {
                id: ToolCallId((*id).into()),
                name: (*name).into(),
                arguments: arguments.clone(),
            })
        })
        .collect();
    chunks.push(done(FinishReason::ToolCalls));
    chunks
}

fn says(text: &str) -> Vec<ChatChunk> {
    vec![ChatChunk::Token(text.into()), done(FinishReason::Stop)]
}

fn read(id: &'static str, path: &str) -> (&'static str, &'static str, Value) {
    (id, "read_file", json!({"path": path}))
}

#[tokio::test]
async fn calls_tools_feeds_the_results_back_and_answers() {
    let (ws, _) = workspace("ok");
    let backend = FakeBackend::new(vec![
        calls(&[read("1", "a.txt"), read("2", "b.txt")]),
        says("pronto"),
    ]);
    let host = Fake::allow();
    let outcome = run_turn(&backend, &ws, tools(), &host, Limits::default())
        .await
        .expect("turn");
    assert_eq!(
        (outcome.text.as_str(), outcome.truncated),
        ("pronto", false)
    );
    assert_eq!((outcome.usage.input, outcome.usage.output), (20, 4));
    assert_eq!(host.results(), ["1: alfa", "1: beta"]);
    let requests = backend.requests();
    // Append-only: the second request starts with everything the first had.
    assert_eq!(requests[1].messages[..1], requests[0].messages[..]);
    assert_eq!(requests[1].messages.len(), 4);
    assert_eq!(requests[1].messages[1].tool_calls.len(), 2);
    assert_eq!(
        requests[1].messages[3].tool_call_id,
        Some(ToolCallId("2".into()))
    );
    let events = host.events.lock().expect("lock");
    let kinds: Vec<_> = events
        .iter()
        .filter(|e| !matches!(e, Event::Progress { .. }))
        .map(|e| match e {
            Event::ToolCall { .. } => "call",
            Event::ToolResult { .. } => "result",
            Event::Token { .. } => "token",
            _ => "other",
        })
        .collect();
    assert_eq!(kinds, ["call", "call", "result", "result", "token"]);
}

#[tokio::test]
async fn a_tool_error_goes_back_to_the_model() {
    let (ws, _) = workspace("error");
    let backend = FakeBackend::new(vec![
        calls(&[read("1", "no.txt"), ("2", "nope", json!({}))]),
        says("ok"),
    ]);
    let host = Fake::allow();
    run_turn(&backend, &ws, tools(), &host, Limits::default())
        .await
        .expect("turn");
    let results = host.results();
    assert!(results[0].contains("no.txt does not exist"), "{results:?}");
    assert!(results[1].contains("unknown tool `nope`"), "{results:?}");
}

#[tokio::test]
async fn a_denied_call_does_not_run_and_the_model_is_told_why() {
    let (ws, root) = workspace("deny");
    let write = [(
        "1",
        "write_file",
        json!({"path": "c.txt", "content": "x\n"}),
    )];
    for (host, expected) in [
        (
            Fake::new(PermissionRule::Deny, Decision::AllowOnce),
            "not allowed",
        ),
        (
            Fake::new(
                PermissionRule::Ask,
                Decision::Deny {
                    instruction: Some("use d.txt".into()),
                },
            ),
            "use d.txt",
        ),
    ] {
        let backend = FakeBackend::new(vec![calls(&write), says("ok")]);
        run_turn(&backend, &ws, tools(), &host, Limits::default())
            .await
            .expect("turn");
        assert!(host.results()[0].contains(expected), "{:?}", host.results());
        assert!(!root.join("c.txt").exists());
    }
    let host = Fake::new(PermissionRule::Ask, Decision::AllowOnce);
    let backend = FakeBackend::new(vec![calls(&write), says("ok")]);
    run_turn(&backend, &ws, tools(), &host, Limits::default())
        .await
        .expect("turn");
    assert!(root.join("c.txt").exists());
}

#[tokio::test]
async fn the_same_call_three_times_is_stopped() {
    let (ws, _) = workspace("loop");
    let same = || calls(&[read("x", "a.txt")]);
    let backend = FakeBackend::new(vec![same(), same(), same(), says("mudei de ideia")]);
    let host = Fake::allow();
    let outcome = run_turn(&backend, &ws, tools(), &host, Limits::default())
        .await
        .expect("turn");
    assert_eq!(outcome.text, "mudei de ideia");
    assert!(
        host.results()[2].contains("different approach"),
        "{:?}",
        host.results()
    );

    let backend = FakeBackend::new(vec![same(), same(), same(), same(), says("never")]);
    let error = run_turn(&backend, &ws, tools(), &Fake::allow(), Limits::default())
        .await
        .expect_err("stop")
        .to_string();
    assert!(error.contains("repeat"), "{error}");
}

#[tokio::test]
async fn a_turn_has_a_limit_of_steps() {
    let (ws, _) = workspace("steps");
    let backend = FakeBackend::new((0..5).map(|n| calls(&[read("x", &format!("{n}.txt"))])));
    let limits = Limits {
        max_steps: 3,
        ..Limits::default()
    };
    let host = Fake::allow();
    let error = run_turn(&backend, &ws, tools(), &host, limits)
        .await
        .expect_err("stop")
        .to_string();
    assert!(error.contains("3 steps"), "{error}");
    // Every call that was made has its result.
    assert_eq!(host.results().len(), 3);
}

#[tokio::test]
async fn todo_write_keeps_the_task_list() {
    let (ws, _) = workspace("todo");
    let items = json!({"items": [{"content": "ler", "status": "completed"}, {"content": "editar", "status": "in_progress"}]});
    let backend = FakeBackend::new(vec![
        calls(&[("1", "todo_write", items)]),
        calls(&[(
            "2",
            "todo_write",
            json!({"items": [{"content": "x", "status": "later"}]}),
        )]),
        says("ok"),
    ]);
    let host = Fake::allow();
    run_turn(&backend, &ws, tools(), &host, Limits::default())
        .await
        .expect("turn");
    assert_eq!(host.results()[0], "[x] ler\n[~] editar");
    assert!(
        host.results()[1].starts_with("invalid arguments"),
        "{:?}",
        host.results()
    );
}

#[tokio::test]
async fn dropping_the_turn_stops_the_running_command() {
    let (ws, root) = workspace("interrupt");
    let cmd = if cfg!(windows) {
        "Start-Sleep 8; Set-Content marker x"
    } else {
        "sleep 4; echo x > marker"
    };
    let backend = Arc::new(FakeBackend::new(vec![calls(&[(
        "1",
        "run_command",
        json!({"cmd": cmd}),
    )])]));
    let task = tokio::spawn(async move {
        let host = Fake::allow();
        let _ = run_turn(backend.as_ref(), &ws, tools(), &host, Limits::default()).await;
    });
    tokio::time::sleep(Duration::from_secs(1)).await;
    task.abort();
    tokio::time::sleep(Duration::from_secs(if cfg!(windows) { 10 } else { 5 })).await;
    assert!(!root.join("marker").exists());
}

#[tokio::test]
async fn repeats_in_one_answer_are_warned_before_the_turn_is_stopped() {
    let (ws, _) = workspace("burst");
    let four = calls(&[
        read("1", "a.txt"),
        read("2", "a.txt"),
        read("3", "a.txt"),
        read("4", "a.txt"),
    ]);
    let backend = FakeBackend::new(vec![four, says("ok")]);
    let host = Fake::allow();
    let outcome = run_turn(&backend, &ws, tools(), &host, Limits::default())
        .await
        .expect("turn");
    assert_eq!(outcome.text, "ok");
}

#[tokio::test]
async fn a_tool_that_does_not_exist_is_not_put_to_the_user() {
    let (ws, _) = workspace("unknown");
    let backend = FakeBackend::new(vec![calls(&[("1", "nope", json!({}))]), says("ok")]);
    let host = Fake::new(
        PermissionRule::Ask,
        Decision::Deny {
            instruction: Some("asked".into()),
        },
    );
    run_turn(&backend, &ws, tools(), &host, Limits::default())
        .await
        .expect("turn");
    assert!(
        host.results()[0].contains("unknown tool"),
        "{:?}",
        host.results()
    );
}

/// The user stops the turn while being asked.
struct Stopped(Fake, std::sync::atomic::AtomicBool);

#[async_trait]
impl Host for Stopped {
    fn messages(&self) -> Vec<Message> {
        self.0.messages()
    }
    fn push(&self, message: Message) {
        self.0.push(message);
    }
    fn emit(&self, event: Event) {
        self.0.emit(event);
    }
    fn decide(&self, _call: &ToolCall) -> PermissionRule {
        PermissionRule::Ask
    }
    async fn approve(&self, _call: &ToolCall) -> Decision {
        self.1.store(true, std::sync::atomic::Ordering::SeqCst);
        Decision::Deny { instruction: None }
    }
    fn interrupted(&self) -> bool {
        self.1.load(std::sync::atomic::Ordering::SeqCst)
    }
}

#[tokio::test]
async fn a_stopped_turn_does_not_call_the_model_again() {
    let (ws, _) = workspace("stopped");
    let write = [(
        "1",
        "write_file",
        json!({"path": "c.txt", "content": "x\n"}),
    )];
    let backend = FakeBackend::new(vec![calls(&write), says("belongs to the next turn")]);
    let host = Stopped(Fake::allow(), Default::default());
    assert!(
        run_turn(&backend, &ws, tools(), &host, Limits::default())
            .await
            .is_err()
    );
    assert_eq!(backend.requests().len(), 1);
}

#[tokio::test]
async fn a_long_task_runs_past_thirty_steps() {
    let (ws, root) = workspace("long");
    for n in 0..45 {
        fs::write(root.join(format!("{n}.txt")), format!("{n}\n")).expect("write");
    }
    let mut script: Vec<_> = (0..45)
        .map(|n| calls(&[read("x", &format!("{n}.txt"))]))
        .collect();
    script.push(says("pronto"));
    let backend = FakeBackend::new(script);
    let outcome = run_turn(&backend, &ws, tools(), &Fake::allow(), Limits::default())
        .await
        .expect("turn");
    assert_eq!(outcome.text, "pronto");
}

#[tokio::test]
async fn going_round_two_calls_is_told_and_then_stopped() {
    let (ws, _) = workspace("cycle");
    let backend = FakeBackend::new((0..40).map(|n| {
        let path = if n % 2 == 0 { "a.txt" } else { "b.txt" };
        calls(&[read("x", path)])
    }));
    let host = Fake::allow();
    let error = run_turn(&backend, &ws, tools(), &host, Limits::default())
        .await
        .expect_err("stop");
    assert_eq!(error.code(), "repeating_call");
    let results = host.results();
    assert!(results.len() < 20, "{}", results.len());
    assert!(
        results.iter().any(|r| r.contains("same result")),
        "{results:?}"
    );
}

#[tokio::test]
async fn a_call_cut_by_the_token_limit_is_asked_for_again() {
    let (ws, _) = workspace("cut");
    let cut = vec![
        ChatChunk::ToolCallDelta {
            index: 0,
            name: "write_file".into(),
            target: None,
            chars: 10,
        },
        done(FinishReason::Length),
    ];
    let backend = FakeBackend::new(vec![cut.clone(), cut, says("pronto")]);
    let host = Fake::allow();
    let outcome = run_turn(&backend, &ws, tools(), &host, Limits::default())
        .await
        .expect("turn");
    assert_eq!(outcome.text, "pronto");
    let messages = host.messages();
    assert!(
        messages.iter().any(|m| m.content.starts_with("[yai] ")),
        "{messages:?}"
    );
    let events = host.events.lock().expect("lock");
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::ToolPreparing { .. }))
    );
}

#[tokio::test]
async fn a_malformed_call_and_an_empty_answer_do_not_end_the_task() {
    let (ws, _) = workspace("bad");
    let bad = InferenceError::InvalidToolCall {
        name: "write_file".into(),
    };
    let backend = FakeBackend::replies([
        FakeReply::Broken(Vec::new(), bad),
        FakeReply::Answer(calls(&[read("1", "a.txt")])),
        FakeReply::Answer(says("")),
        FakeReply::Answer(says("pronto")),
    ]);
    let outcome = run_turn(&backend, &ws, tools(), &Fake::allow(), Limits::default())
        .await
        .expect("turn");
    assert_eq!(outcome.text, "pronto");
}

#[tokio::test]
async fn a_full_window_that_cannot_be_compacted_has_its_own_code() {
    let (ws, _) = workspace("full");
    let full = InferenceError::Status {
        status: 400,
        body: "exceed_context_size_error".into(),
    };
    let backend = FakeBackend::replies([FakeReply::Fail(full)]);
    let error = run_turn(&backend, &ws, tools(), &Fake::allow(), Limits::default())
        .await
        .expect_err("full");
    assert_eq!(error.code(), "context_full");
}

/// A host whose user sends a message while the first answer is being written.
struct Late {
    inner: Fake,
    waiting: Mutex<bool>,
}

#[async_trait]
impl Host for Late {
    async fn requesting(&self) {
        let answered = self
            .inner
            .messages()
            .iter()
            .any(|m| m.role == Role::Assistant);
        let mut waiting = self.waiting.lock().expect("lock");
        if answered && *waiting {
            *waiting = false;
            let mut message = self.inner.messages()[0].clone();
            message.content = "depois".into();
            self.inner.push(message);
        }
    }
    fn has_queued(&self) -> bool {
        *self.waiting.lock().expect("lock")
    }
    fn messages(&self) -> Vec<Message> {
        self.inner.messages()
    }
    fn push(&self, message: Message) {
        self.inner.push(message);
    }
    fn emit(&self, event: Event) {
        self.inner.emit(event);
    }
    fn decide(&self, call: &ToolCall) -> PermissionRule {
        self.inner.decide(call)
    }
    async fn approve(&self, call: &ToolCall) -> Decision {
        self.inner.approve(call).await
    }
}

#[tokio::test]
async fn a_message_queued_during_the_last_answer_still_gets_one() {
    let (ws, _) = workspace("late");
    let backend = FakeBackend::new(vec![says("um"), says("dois")]);
    let host = Late {
        inner: Fake::allow(),
        waiting: Mutex::new(true),
    };
    let outcome = run_turn(&backend, &ws, tools(), &host, Limits::default())
        .await
        .expect("turn");
    assert_eq!(outcome.text, "dois");
    let roles: Vec<Role> = host.messages().iter().map(|m| m.role).collect();
    assert_eq!(roles, [Role::User, Role::Assistant, Role::User]);
}

fn writing(index: u32) -> ChatChunk {
    ChatChunk::ToolCallDelta {
        index,
        name: "write_file".into(),
        target: None,
        chars: 10,
    }
}

#[tokio::test]
async fn what_is_asked_for_again_is_discarded_on_screen_too() {
    let (ws, _) = workspace("discard");
    let cut = vec![writing(0), done(FinishReason::Length)];
    let backend = FakeBackend::new(vec![cut, says("pronto")]);
    let host = Fake::allow();
    run_turn(&backend, &ws, tools(), &host, Limits::default())
        .await
        .expect("turn");
    let events = host.events.lock().expect("lock");
    assert!(events.iter().any(|e| matches!(e, Event::Discarded)));
}

#[tokio::test]
async fn a_cut_call_beside_whole_ones_is_told_after_their_results() {
    let (ws, _) = workspace("cut-beside");
    let mut first = vec![writing(0), writing(1)];
    first.extend(calls(&[read("1", "a.txt")]));
    *first.last_mut().expect("done") = done(FinishReason::Length);
    let backend = FakeBackend::new(vec![first, says("pronto")]);
    let host = Fake::allow();
    run_turn(&backend, &ws, tools(), &host, Limits::default())
        .await
        .expect("turn");
    let messages = host.messages();
    let at = messages
        .iter()
        .position(|m| m.role == Role::Tool)
        .expect("result");
    assert!(
        messages[at + 1].content.starts_with("[yai] "),
        "{messages:?}"
    );
}

#[tokio::test]
async fn an_accepted_request_forgets_earlier_overflows() {
    struct Roomy(Fake);
    #[async_trait]
    impl Host for Roomy {
        async fn compact_now(&self) -> bool {
            true
        }
        fn messages(&self) -> Vec<Message> {
            self.0.messages()
        }
        fn push(&self, message: Message) {
            self.0.push(message);
        }
        fn emit(&self, event: Event) {
            self.0.emit(event);
        }
        fn decide(&self, call: &ToolCall) -> PermissionRule {
            self.0.decide(call)
        }
        async fn approve(&self, call: &ToolCall) -> Decision {
            self.0.approve(call).await
        }
    }
    let (ws, _) = workspace("overflows");
    let full = || {
        FakeReply::Fail(InferenceError::Status {
            status: 400,
            body: "exceed_context_size_error".into(),
        })
    };
    let step = |path: &str| FakeReply::Answer(calls(&[read("1", path)]));
    let backend = FakeBackend::replies([
        full(),
        full(),
        step("a.txt"),
        full(),
        step("b.txt"),
        FakeReply::Answer(says("pronto")),
    ]);
    let outcome = run_turn(
        &backend,
        &ws,
        tools(),
        &Roomy(Fake::allow()),
        Limits::default(),
    )
    .await
    .expect("turn");
    assert_eq!(outcome.text, "pronto");
}
