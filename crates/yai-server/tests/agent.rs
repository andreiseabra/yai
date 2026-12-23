//! What the desktop app does, through a real server: a task of ten steps
//! followed and approved, then picked up again. The model is scripted.

use std::collections::BTreeMap;
use std::fs;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::mpsc;
use yai_core::{Core, CoreClient};
use yai_inference::{ChatChunk, FakeBackend, FinishReason};
use yai_protocol::*;
use yai_server::Server;
use yai_server::client::Remote;
use yai_server::feed::Feed;

fn done(finish: FinishReason) -> ChatChunk {
    ChatChunk::Done {
        finish,
        usage: Usage::default(),
    }
}

fn calls(step: usize, name: &str, arguments: Value) -> Vec<ChatChunk> {
    let call = ToolCall {
        id: ToolCallId(step.to_string()),
        name: name.into(),
        arguments,
    };
    vec![ChatChunk::ToolCall(call), done(FinishReason::ToolCalls)]
}

fn todos(step: usize, status: &str) -> Vec<ChatChunk> {
    calls(
        step,
        "todo_write",
        json!({"items": [{"content": "os arquivos", "status": status}]}),
    )
}

fn write(step: usize, path: &str) -> Vec<ChatChunk> {
    calls(step, "write_file", json!({"path": path, "content": "um\n"}))
}

fn script() -> Vec<Vec<ChatChunk>> {
    let question = json!({"questions": [{
        "id": "q", "header": "Nome", "question": "Qual nome?",
        "options": [{"label": "a"}, {"label": "b"}],
    }]});
    vec![
        todos(1, "in_progress"),
        calls(2, "list_dir", json!({"path": "."})),
        write(3, "a.txt"),
        calls(4, "read_file", json!({"path": "a.txt"})),
        calls(
            5,
            "edit_file",
            json!({"path": "a.txt", "old_string": "um", "new_string": "dois"}),
        ),
        write(6, "b.txt"),
        calls(7, "grep", json!({"pattern": "dois"})),
        calls(8, "ask_user", question),
        write(9, "negado.txt"),
        todos(10, "completed"),
        vec![ChatChunk::Token("Feito.".into()), done(FinishReason::Stop)],
    ]
}

async fn next(events: &mut mpsc::UnboundedReceiver<Event>) -> Event {
    tokio::time::timeout(Duration::from_secs(30), events.recv())
        .await
        .expect("in time")
        .expect("event")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_task_of_ten_steps_is_followed_and_approved_through_the_feed() {
    let base = std::env::temp_dir().join(format!("yai-server-agent-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let (root, home) = (base.join("project"), base.join("yai"));
    fs::create_dir_all(&root).expect("dir");
    let core = Core::new(Arc::new(FakeBackend::new(script()))).with_home(home.clone());
    let server = Server::bind(core, &home).await.expect("bind");
    let url = format!("http://{}", server.addr());
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let running = tokio::spawn(server.run(async {
        let _ = stopped.await;
    }));
    let remote = Remote::connect(&url, &home).await.expect("connect");

    let opts = SessionOpts {
        workspace: root.to_string_lossy().into_owned(),
        ..SessionOpts::default()
    };
    let id = remote.start_session(opts.clone()).await.expect("start");
    let feed = Feed::default();
    let (sender, mut events) = mpsc::unbounded_channel();
    assert!(
        feed.watch(&remote, id.clone(), feed.generation(), move |event| {
            sender.send(event).is_ok()
        })
    );
    let input = UserInput {
        text: "faça os arquivos".into(),
    };
    remote.send(id.clone(), input).await.expect("send");

    let (mut results, mut approvals, mut diffs, mut progressed) = (0, 0, 0, false);
    loop {
        match next(&mut events).await {
            Event::ApprovalNeeded { request } => {
                approvals += 1;
                let refuse = request.call.arguments["path"] == "negado.txt";
                let decision = match refuse {
                    true => Decision::Deny {
                        instruction: Some("não crie".into()),
                    },
                    false => Decision::AllowOnce,
                };
                remote
                    .respond_approval(id.clone(), request.id, decision)
                    .await
                    .expect("approve");
            }
            Event::QuestionRequested { request } => {
                let answer = Answer {
                    selected: vec!["a".into()],
                    ..Answer::default()
                };
                remote
                    .respond_question(
                        id.clone(),
                        request.question_id,
                        BTreeMap::from([("q".into(), answer)]),
                    )
                    .await
                    .expect("answer");
            }
            Event::ToolResult { result } => {
                results += 1;
                diffs += usize::from(result.diff.is_some());
            }
            Event::Progress { .. } => progressed = true,
            Event::Result { text, .. } => {
                assert_eq!(text, "Feito.");
                break;
            }
            Event::Error { message, .. } => panic!("{message}"),
            _ => {}
        }
    }
    assert_eq!(results, 10);
    assert!(approvals >= 4, "{approvals}");
    assert!(diffs >= 3, "{diffs}");
    assert!(progressed);
    assert_eq!(fs::read_to_string(root.join("a.txt")).expect("a"), "dois\n");
    assert!(root.join("b.txt").is_file());
    assert!(!root.join("negado.txt").exists());

    // Picked up again, as after closing the app.
    let history = remote.history(id.clone()).await.expect("history");
    assert_eq!(history[0].role, Role::User);
    assert_eq!(history[0].content, "faça os arquivos");
    assert_eq!(history.iter().filter(|m| m.role == Role::Tool).count(), 10);
    assert_eq!(remote.sessions().await.expect("sessions")[0].id, id);
    assert!(remote.context_use(id).await.expect("context").total() > 0);

    // A page loaded again while the events were being opened gets nothing.
    let before = feed.generation();
    feed.close();
    let gone = SessionId("x".into());
    assert!(!feed.watch(&remote, gone, before, |_| true));

    let _ = stop.send(());
    running.await.expect("join").expect("serve");
    let _ = fs::remove_dir_all(&base);
}

/// For driving the app's screen by hand or by script against this same model:
/// `YAI_DEMO=<dir> cargo test -p yai-server --test agent demo -- --ignored`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "serves until killed"]
async fn demo() {
    let Some(base) = std::env::var_os("YAI_DEMO").map(std::path::PathBuf::from) else {
        return;
    };
    let (root, home) = (base.join("project"), base.join("yai"));
    fs::create_dir_all(&root).expect("dir");
    let core = Core::new(Arc::new(FakeBackend::new(script()))).with_home(home.clone());
    let server = Server::bind(core, &home).await.expect("bind");
    fs::write(base.join("url"), format!("http://{}", server.addr())).expect("url");
    let ten_minutes = tokio::time::sleep(Duration::from_secs(600));
    server.run(ten_minutes).await.expect("serve");
}

/// The app watches again before each message.
#[tokio::test(flavor = "multi_thread")]
async fn watching_again_before_sending_stops_nothing() {
    let base = std::env::temp_dir().join(format!("yai-server-rewatch-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let home = base.join("yai");
    let says = vec![ChatChunk::Token("oi".into()), done(FinishReason::Stop)];
    let core = Core::new(Arc::new(FakeBackend::new(vec![says; 20]))).with_home(home.clone());
    let server = Server::bind(core, &home).await.expect("bind");
    let url = format!("http://{}", server.addr());
    let running = tokio::spawn(server.run(std::future::pending()));
    let remote = Remote::connect(&url, &home).await.expect("connect");
    let id = remote
        .start_session(SessionOpts::default())
        .await
        .expect("start");
    let feed = Feed::default();
    for _ in 0..20 {
        let (sender, mut events) = mpsc::unbounded_channel();
        feed.watch(&remote, id.clone(), feed.generation(), move |event| {
            sender.send(event).is_ok()
        });
        let input = UserInput { text: "oi".into() };
        remote.send(id.clone(), input).await.expect("send");
        loop {
            match next(&mut events).await {
                Event::Result { .. } => break,
                Event::Token { .. } | Event::Progress { .. } => {}
                other => panic!("{other:?}"),
            }
        }
    }
    running.abort();
    let _ = fs::remove_dir_all(&base);
}
