//! Sessions are kept on disk and can be picked up again.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use serde_json::json;
use yai_core::{Core, CoreClient, InProcess};
use yai_inference::{ChatChunk, FakeBackend, FakeReply, FinishReason, InferenceError};
use yai_protocol::{
    Event, OnQuestion, PermissionMode, Role, SessionId, SessionOpts, ToolCall, ToolCallId, Usage,
    UserInput,
};

fn project(name: &str) -> (PathBuf, PathBuf) {
    let base = std::env::temp_dir().join(format!("yai-resume-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(base.join("project")).expect("dir");
    fs::write(base.join("project/a.txt"), "alfa\n").expect("write");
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

fn calls(name: &str, arguments: serde_json::Value) -> Vec<ChatChunk> {
    let call = ToolCall {
        id: ToolCallId("1".into()),
        name: name.into(),
        arguments,
    };
    vec![ChatChunk::ToolCall(call), done(FinishReason::ToolCalls)]
}

type Client = InProcess;

fn client(backend: &Arc<FakeBackend>, home: &Path) -> Client {
    InProcess(Core::new(backend.clone()).with_home(home.to_owned()))
}

async fn start(client: &Client, root: &Path) -> SessionId {
    let opts = SessionOpts {
        workspace: root.to_string_lossy().into_owned(),
        ..SessionOpts::default()
    };
    client.start_session(opts).await.expect("session")
}

/// Sends `text` and waits for the event `wanted` accepts.
async fn turn(client: &Client, id: &SessionId, text: &str, wanted: fn(&Event) -> bool) {
    let mut events = client.events(id.clone());
    client
        .send(id.clone(), UserInput { text: text.into() })
        .await
        .expect("send");
    loop {
        let event = tokio::time::timeout(Duration::from_secs(30), events.next())
            .await
            .expect("in time")
            .expect("event");
        if wanted(&event) {
            return;
        }
    }
}

fn finished(event: &Event) -> bool {
    matches!(event, Event::Result { .. } | Event::Error { .. })
}

/// The task of the last turn may hold the transcript for a moment more.
async fn resume(client: &Client, id: &SessionId) -> SessionId {
    for _ in 0..100 {
        match client
            .resume_session(id.clone(), PermissionMode::default(), OnQuestion::Ask)
            .await
        {
            Ok(id) => return id,
            Err(error) if error.to_string().contains("in use") => {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            Err(error) => panic!("{error}"),
        }
    }
    panic!("still in use");
}

fn transcript(home: &Path, id: &SessionId) -> PathBuf {
    home.join("sessions").join(format!("{}.jsonl", id.0))
}

/// Waits for the last turn to let go of the file: Windows locks are enforced.
async fn released(path: &Path) {
    for _ in 0..200 {
        let file = fs::File::open(path).expect("open");
        if file.try_lock().is_ok() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("still locked");
}

fn roles(backend: &FakeBackend, request: usize) -> Vec<Role> {
    backend.requests()[request]
        .messages
        .iter()
        .map(|m| m.role)
        .collect()
}

use Role::{Assistant, System, Tool, User};

#[tokio::test(flavor = "multi_thread")]
async fn a_resumed_session_continues_with_the_same_history() {
    let (root, home) = project("same");
    let first = Arc::new(FakeBackend::new(vec![
        calls("read_file", json!({"path": "a.txt"})),
        says("li"),
    ]));
    let before = client(&first, &home);
    let id = start(&before, &root).await;
    turn(&before, &id, "leia o arquivo\ndetalhes", finished).await;
    drop(before);

    let second = Arc::new(FakeBackend::new(vec![says("de novo")]));
    let after = client(&second, &home);
    let listed = after.sessions().await.expect("list");
    assert_eq!(listed.len(), 1);
    assert_eq!(
        (&listed[0].id, listed[0].title.as_deref()),
        (&id, Some("leia o arquivo"))
    );
    assert_eq!(resume(&after, &id).await, id);
    turn(&after, &id, "e agora?", finished).await;
    assert_eq!(
        roles(&second, 0),
        [System, User, Assistant, Tool, Assistant, User]
    );
    let sent = second.requests()[0].messages.clone();
    // Byte for byte what the model already saw.
    assert_eq!(sent[..4], first.requests()[1].messages[..]);
    assert_eq!(sent[4].content, "li");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_turn_cut_short_by_a_crash_is_closed_when_resumed() {
    let (root, home) = project("crash");
    let first = Arc::new(FakeBackend::new(vec![
        calls("read_file", json!({"path": "a.txt"})),
        says("li"),
    ]));
    let before = client(&first, &home);
    let id = start(&before, &root).await;
    turn(&before, &id, "leia", finished).await;
    drop(before);
    released(&transcript(&home, &id)).await;
    // As if the program died while the tool ran, in the middle of a write.
    let path = transcript(&home, &id);
    let text = fs::read_to_string(&path).expect("read");
    let kept: Vec<_> = text.lines().take(3).collect();
    fs::write(&path, format!("{}\n{{\"role\":\"to", kept.join("\n"))).expect("write");

    let second = Arc::new(FakeBackend::new(vec![says("ok"), says("ok")]));
    let after = client(&second, &home);
    resume(&after, &id).await;
    turn(&after, &id, "continue", finished).await;
    assert_eq!(roles(&second, 0), [System, User, Assistant, Tool, User]);
    assert!(
        second.requests()[0].messages[3]
            .content
            .contains("interrupted")
    );
    drop(after);
    // The repair was written too, so it holds the next time.
    let third = Arc::new(FakeBackend::new(vec![says("ok")]));
    let again = client(&third, &home);
    resume(&again, &id).await;
    turn(&again, &id, "mais", finished).await;
    assert_eq!(
        roles(&third, 0),
        [System, User, Assistant, Tool, User, Assistant, User]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_question_without_an_answer_is_not_kept() {
    let (root, home) = project("unanswered");
    let first = Arc::new(FakeBackend::replies([FakeReply::Fail(
        InferenceError::Unavailable,
    )]));
    let before = client(&first, &home);
    let id = start(&before, &root).await;
    turn(&before, &id, "falha", finished).await;
    drop(before);
    // The same when the program died before any answer.
    released(&transcript(&home, &id)).await;
    let mut file = fs::OpenOptions::new()
        .append(true)
        .open(transcript(&home, &id))
        .expect("open");
    writeln!(file, "{{\"role\":\"user\",\"content\":\"perdida\"}}").expect("write");
    drop(file);

    let second = Arc::new(FakeBackend::new(vec![says("ok")]));
    let after = client(&second, &home);
    resume(&after, &id).await;
    turn(&after, &id, "outra", finished).await;
    assert_eq!(roles(&second, 0), [System, User]);
    assert_eq!(second.requests()[0].messages[1].content, "outra");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_interrupted_turn_is_resumed_as_it_was_left() {
    let (root, home) = project("interrupt");
    let first = Arc::new(FakeBackend::new(vec![calls(
        "write_file",
        json!({"path": "b", "content": "x"}),
    )]));
    let before = client(&first, &home);
    let id = start(&before, &root).await;
    turn(&before, &id, "crie", |e| {
        matches!(e, Event::ApprovalNeeded { .. })
    })
    .await;
    before.interrupt(id.clone()).await.expect("interrupt");
    drop(before);

    let second = Arc::new(FakeBackend::new(vec![says("ok")]));
    let after = client(&second, &home);
    resume(&after, &id).await;
    turn(&after, &id, "e?", finished).await;
    assert_eq!(roles(&second, 0), [System, User, Assistant, Tool, User]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_session_cannot_be_open_twice_or_named_by_a_path() {
    let (root, home) = project("guard");
    let backend = Arc::new(FakeBackend::new(vec![]));
    let one = client(&backend, &home);
    let id = start(&one, &root).await;
    // In the same program it is simply the session already open.
    assert_eq!(resume(&one, &id).await, id);
    let other = client(&backend, &home);
    let mode = PermissionMode::default();
    let error = other
        .resume_session(id.clone(), mode, OnQuestion::Ask)
        .await
        .expect_err("in use");
    assert!(error.to_string().contains("in use"), "{error}");
    for bad in ["../../x", "", "nope"] {
        let error = other
            .resume_session(SessionId(bad.into()), mode, OnQuestion::Ask)
            .await
            .expect_err("unknown");
        assert!(
            error.to_string().contains("unknown session"),
            "{bad}: {error}"
        );
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: PathBuf| fs::metadata(p).expect("meta").permissions().mode() & 0o777;
        assert_eq!(mode(home.join("sessions")), 0o700);
        assert_eq!(mode(transcript(&home, &id)), 0o600);
        // The titles in it may quote a secret.
        assert_eq!(mode(home.join("sessions.db")), 0o600);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_folder_is_saved_by_its_real_path() {
    let (root, home) = project("real");
    let one = client(&Arc::new(FakeBackend::new(vec![])), &home);
    start(&one, &root.join("..").join("project")).await;
    let saved = one.sessions().await.expect("list").remove(0).workspace;
    assert_eq!(PathBuf::from(saved), root.canonicalize().expect("real"));
}
