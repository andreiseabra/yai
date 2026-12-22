//! The contract of the HTTP and WebSocket API, against a scripted model.

use std::collections::BTreeMap;
use std::fs;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use futures_util::stream::BoxStream;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use yai_core::{Core, CoreClient, CoreError};
use yai_inference::{ChatChunk, FakeBackend, FinishReason};
use yai_protocol::*;
use yai_server::Server;
use yai_server::client::Remote;

struct Case {
    root: PathBuf,
    home: PathBuf,
    addr: SocketAddr,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    running: Option<tokio::task::JoinHandle<()>>,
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

fn calls(name: &str, arguments: Value) -> Vec<ChatChunk> {
    let call = ToolCall {
        id: ToolCallId("1".into()),
        name: name.into(),
        arguments,
    };
    vec![ChatChunk::ToolCall(call), done(FinishReason::ToolCalls)]
}

impl Case {
    async fn new(name: &str, replies: Vec<Vec<ChatChunk>>) -> Self {
        let base = std::env::temp_dir().join(format!("yai-server-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("project")).expect("dir");
        let (root, home) = (base.join("project"), base.join("yai"));
        let core = Core::new(Arc::new(FakeBackend::new(replies))).with_home(home.clone());
        let server = Server::bind(core, &home).await.expect("bind");
        let addr = server.addr();
        let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
        let running = tokio::spawn(async move {
            server
                .run(async {
                    let _ = stopped.await;
                })
                .await
                .expect("serve");
        });
        Self {
            root,
            home,
            addr,
            stop: Some(stop),
            running: Some(running),
        }
    }

    fn url(&self) -> String {
        format!("http://{}", self.addr)
    }

    async fn client(&self) -> Remote {
        Remote::connect(&self.url(), &self.home)
            .await
            .expect("connect")
    }

    fn token(&self) -> String {
        let file = self
            .home
            .join("server-auth")
            .join(format!("{}.token", self.addr.port()));
        fs::read_to_string(file).expect("token file")
    }

    fn opts(&self) -> SessionOpts {
        SessionOpts {
            workspace: self.root.to_string_lossy().into_owned(),
            ..SessionOpts::default()
        }
    }

    /// Status and whole response of a request written by hand.
    async fn raw(&self, head: &str, body: &str) -> (u16, String) {
        let mut stream = TcpStream::connect(self.addr).await.expect("connect");
        let request = format!(
            "{head}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        // The server may answer and close before the whole body is sent.
        let _ = stream.write_all(request.as_bytes()).await;
        let mut answer = Vec::new();
        let _ = tokio::time::timeout(Duration::from_secs(5), stream.read_to_end(&mut answer)).await;
        let answer = String::from_utf8_lossy(&answer).into_owned();
        let status = answer
            .split_whitespace()
            .nth(1)
            .and_then(|s| s.parse().ok())
            .expect(&answer);
        (status, answer)
    }

    async fn stop(mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(running) = self.running.take() {
            running.await.expect("join");
        }
    }
}

type Events = BoxStream<'static, Event>;

async fn until(events: &mut Events, wanted: impl Fn(&Event) -> bool) -> Vec<Event> {
    let mut seen = Vec::new();
    loop {
        let event = tokio::time::timeout(Duration::from_secs(30), events.next())
            .await
            .expect("in time")
            .expect("event");
        let found = wanted(&event);
        seen.push(event);
        if found {
            return seen;
        }
    }
}

fn ended(event: &Event) -> bool {
    matches!(
        event,
        Event::Result { .. } | Event::Error { .. } | Event::Interrupted
    )
}

fn input(text: &str) -> UserInput {
    UserInput { text: text.into() }
}

#[tokio::test(flavor = "multi_thread")]
async fn every_route_needs_the_token_the_right_host_and_no_origin() {
    let case = Case::new("auth", vec![]).await;
    let host = format!("Host: {}\r\n", case.addr);
    let token = case.token();
    let auth = format!("Authorization: Bearer {token}\r\n");
    let get = |path: &str, headers: String| format!("GET {path} HTTP/1.1\r\n{headers}");

    let (status, body) = case
        .raw(&get("/api/health", format!("{host}{auth}")), "")
        .await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("\"version\""), "{body}");

    let upgrade = "Upgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Version: 13\r\n\
        Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n";
    for path in ["/api/health", "/api/sessions", "/nothing"] {
        let (status, body) = case.raw(&get(path, host.clone()), "").await;
        assert_eq!(status, 401, "{path}: {body}");
        assert!(body.contains("unauthorized"), "{body}");
    }
    let (status, _) = case
        .raw(
            &get("/api/sessions/1/events", format!("{host}{upgrade}")),
            "",
        )
        .await;
    assert_eq!(status, 401);
    for wrong in ["Bearer 00", "Basic x", &format!("Bearer {token}0")] {
        let headers = format!("{host}Authorization: {wrong}\r\n");
        let (status, _) = case.raw(&get("/api/health", headers), "").await;
        assert_eq!(status, 401, "{wrong}");
    }
    // The token in the address is not accepted: addresses end up in logs.
    let path = format!("/api/health?token={token}");
    assert_eq!(case.raw(&get(&path, host.clone()), "").await.0, 401);

    // A page that resolved its own name to this machine, and any page at all.
    let port = case.addr.port();
    for wrong in [
        format!("Host: evil.example:{port}\r\n"),
        "Host: 127.0.0.1:1\r\n".into(),
        "Host: 127.0.0.1\r\n".into(),
        String::new(),
        format!("{host}Host: evil.example\r\n"),
    ] {
        let (status, body) = case
            .raw(&get("/api/health", format!("{wrong}{auth}")), "")
            .await;
        assert!(status == 403 || status == 400, "{wrong:?}: {body}");
    }
    let localhost = format!("Host: localhost:{port}\r\n{auth}");
    assert_eq!(case.raw(&get("/api/health", localhost), "").await.0, 200);
    for origin in ["http://evil.example", "null", &case.url()] {
        let headers = format!("{host}{auth}Origin: {origin}\r\n");
        let (status, _) = case.raw(&get("/api/health", headers), "").await;
        assert_eq!(status, 403, "{origin}");
        let headers = format!("{host}{auth}{upgrade}Origin: {origin}\r\n");
        let (status, _) = case.raw(&get("/api/sessions/1/events", headers), "").await;
        assert_eq!(status, 403, "{origin}");
    }
    case.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn bodies_are_limited_and_errors_keep_paths_to_themselves() {
    let case = Case::new("limits", vec![]).await;
    let head = |path: &str| {
        format!(
            "POST {path} HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer {}\r\n\
             Content-Type: application/json\r\n",
            case.addr,
            case.token()
        )
    };
    let big = format!("{{\"command\":\"{}\"}}", "a".repeat(400 * 1024));
    let (status, body) = case.raw(&head("/api/sessions/1/shell"), &big).await;
    assert_eq!(status, 413, "{body}");
    let (status, body) = case.raw(&head("/api/sessions"), "{nope").await;
    assert_eq!(status, 400, "{body}");
    assert!(body.contains("bad_request"), "{body}");

    // A broken settings file in the server's own folder.
    fs::create_dir_all(&case.home).expect("home");
    fs::write(case.home.join("settings.json"), "{ broken").expect("write");
    let opts = serde_json::to_string(&case.opts()).expect("json");
    let (status, body) = case.raw(&head("/api/sessions"), &opts).await;
    assert_eq!(status, 422, "{body}");
    let home = case.home.to_string_lossy().into_owned();
    assert!(!body.contains(&home), "{body}");
    assert!(
        !body.contains(home.trim_start_matches("/private")),
        "{body}"
    );
    case.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_turn_streams_and_the_saved_session_comes_back() {
    let case = Case::new("turn", vec![says("Olá"), says("de novo")]).await;
    let client = case.client().await;
    let id = client.start_session(case.opts()).await.expect("session");
    let mut events = client.events(id.clone());
    client.send(id.clone(), input("oi")).await.expect("send");
    let seen = until(&mut events, ended).await;
    assert!(
        seen.contains(&Event::Token {
            text: "Olá".into()
        }),
        "{seen:?}"
    );
    assert!(
        matches!(seen.last(), Some(Event::Result { text, .. }) if text == "Olá"),
        "{seen:?}"
    );

    let all = client.sessions().await.expect("sessions");
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].id, id);
    let resumed = client
        .resume_session(id.clone(), case.opts())
        .await
        .expect("resume");
    assert_eq!(resumed, id);
    let used = client.context_use(id.clone()).await.expect("context");
    assert!(used.conversation > 0, "{used:?}");
    let turns = client.turns(id.clone()).await.expect("turns");
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].text, "oi");
    assert_eq!(
        client.rewind(id.clone(), 0, true).await.expect("back"),
        "oi"
    );
    assert_eq!(client.turns(id.clone()).await.expect("turns"), []);
    assert_eq!(client.compact(id.clone()).await.expect("compact"), None);
    client.interrupt(id.clone()).await.expect("nothing to stop");
    case.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn approvals_wait_for_the_client_as_they_do_in_process() {
    let write = |path: &str| calls("write_file", json!({"path": path, "content": "x"}));
    let case = Case::new(
        "approval",
        vec![write("a.txt"), says("feito"), write("b.txt"), says("ok")],
    )
    .await;
    let client = case.client().await;
    let id = client.start_session(case.opts()).await.expect("session");
    let mut events = client.events(id.clone());
    for (file, decision, written) in [
        ("a.txt", Decision::AllowOnce, true),
        ("b.txt", Decision::Deny { instruction: None }, false),
    ] {
        client
            .send(id.clone(), input("escreva"))
            .await
            .expect("send");
        let seen = until(&mut events, |e| matches!(e, Event::ApprovalNeeded { .. })).await;
        let Some(Event::ApprovalNeeded { request }) = seen.last() else {
            panic!("{seen:?}");
        };
        assert!(!case.root.join(file).exists());
        assert!(matches!(
            client.send(id.clone(), input("outra")).await,
            Err(CoreError::Busy)
        ));
        client
            .respond_approval(id.clone(), request.id.clone(), decision.clone())
            .await
            .expect("answer");
        until(&mut events, ended).await;
        assert_eq!(case.root.join(file).exists(), written, "{file}");
        assert!(matches!(
            client
                .respond_approval(id.clone(), request.id.clone(), decision)
                .await,
            Err(CoreError::NoSuchApproval)
        ));
    }
    case.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_question_is_answered_and_comes_back_to_whoever_subscribes() {
    let question = json!({"questions": [{"id": "q1", "header": "A", "question": "Qual?",
        "options": [{"label": "um"}, {"label": "dois"}]}]});
    let case = Case::new("question", vec![calls("ask_user", question), says("certo")]).await;
    let client = case.client().await;
    let id = client.start_session(case.opts()).await.expect("session");
    let mut events = client.events(id.clone());
    client
        .send(id.clone(), input("pergunte"))
        .await
        .expect("send");
    let asked = |e: &Event| matches!(e, Event::QuestionRequested { .. });
    until(&mut events, asked).await;
    // Leaving does not drop the question: it waits for whoever comes back.
    drop(events);
    tokio::time::sleep(Duration::from_millis(200)).await;
    let mut events = client.events(id.clone());
    let seen = until(&mut events, asked).await;
    let Some(Event::QuestionRequested { request }) = seen.last() else {
        panic!("{seen:?}");
    };
    let question_id = request.question_id.clone();
    let wrong = BTreeMap::new();
    assert!(matches!(
        client
            .respond_question(id.clone(), question_id.clone(), wrong)
            .await,
        Err(CoreError::InvalidAnswer(_))
    ));
    let answer = Answer {
        selected: vec!["um".into()],
        ..Answer::default()
    };
    let answers = BTreeMap::from([("q1".to_owned(), answer)]);
    client
        .respond_question(id.clone(), question_id.clone(), answers.clone())
        .await
        .expect("answer");
    until(&mut events, ended).await;
    assert!(matches!(
        client
            .respond_question(id.clone(), question_id, answers)
            .await,
        Err(CoreError::NoSuchQuestion)
    ));
    case.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_turn_nobody_watches_any_more_is_stopped() {
    let case = Case::new(
        "abandon",
        vec![
            calls("write_file", json!({"path": "a.txt", "content": "x"})),
            says("de novo"),
        ],
    )
    .await;
    let client = case.client().await;
    let id = client.start_session(case.opts()).await.expect("session");
    let mut events = client.events(id.clone());
    client
        .send(id.clone(), input("escreva"))
        .await
        .expect("send");
    until(&mut events, |e| matches!(e, Event::ApprovalNeeded { .. })).await;
    drop(events);
    tokio::time::sleep(Duration::from_millis(500)).await;
    // Not busy any more, and nothing was written.
    client.send(id.clone(), input("oi")).await.expect("free");
    assert!(!case.root.join("a.txt").exists());
    case.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_rest_of_the_session_is_reachable() {
    let case = Case::new("rest", vec![]).await;
    fs::write(case.root.join("main.rs"), "fn main() {}\n").expect("write");
    let client = case.client().await;
    let id = client.start_session(case.opts()).await.expect("session");
    assert_eq!(client.files(id.clone()).await.expect("files"), ["main.rs"]);
    assert_eq!(client.memory(id.clone()).await.expect("memory"), "");
    client
        .remember(id.clone(), "use tabs".into())
        .await
        .expect("remember");
    assert!(
        client
            .memory(id.clone())
            .await
            .expect("memory")
            .contains("use tabs")
    );
    let ran = client
        .shell(id.clone(), "echo ola".into())
        .await
        .expect("shell");
    assert!(ran.content.contains("ola") && !ran.is_error, "{ran:?}");
    client.agents(id.clone()).await.expect("agents");
    client.mcp(id.clone()).await.expect("mcp");
    client
        .set_mode(id.clone(), PermissionMode::Plan)
        .await
        .expect("mode");
    // The scripted model is out of answers: no guess, or its failure.
    let _ = client.suggest(id.clone(), 8, false).await;
    let health = client.health().await.expect("health");
    assert_eq!(health.model, None);

    let unknown = SessionId("abc".into());
    assert!(matches!(
        client.files(unknown.clone()).await,
        Err(CoreError::UnknownSession)
    ));
    // An id is never read as part of the route.
    let odd = SessionId("../x?y#z %".into());
    assert!(matches!(
        client.files(odd).await,
        Err(CoreError::UnknownSession)
    ));
    let mut nothing = client.events(unknown);
    assert_eq!(nothing.next().await, None);
    case.stop().await;
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn dropping_a_shell_command_stops_it() {
    let case = Case::new("cancel", vec![]).await;
    let client = case.client().await;
    let id = client.start_session(case.opts()).await.expect("session");
    let slow = client.shell(id.clone(), "sleep 2; echo x > late.txt".into());
    assert!(
        tokio::time::timeout(Duration::from_millis(500), slow)
            .await
            .is_err()
    );
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(!case.root.join("late.txt").exists());
    case.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_token_file_is_private_and_goes_away_with_the_server() {
    let case = Case::new("token", vec![]).await;
    let folder = case.home.join("server-auth");
    let file = folder.join(format!("{}.token", case.addr.port()));
    assert_eq!(case.token().len(), 64);
    assert!(case.addr.ip().is_loopback());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &PathBuf| fs::metadata(p).expect("meta").permissions().mode() & 0o777;
        assert_eq!(mode(&folder), 0o700);
        assert_eq!(mode(&file), 0o600);
    }
    case.stop().await;
    assert!(!file.exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn only_this_machine_is_connected_to() {
    let home = std::env::temp_dir();
    for url in [
        "http://example.com:80",
        "http://10.0.0.1:7420",
        "https://127.0.0.1:1",
        "http://127.0.0.1",
        "http://127.0.0.1:1/path",
        "http://user@127.0.0.1:1",
        "http://127.0.0.1.evil.example:1",
    ] {
        let refused = Remote::connect(url, &home).await;
        assert!(
            matches!(refused, Err(yai_server::client::ConnectError::Url)),
            "{url}"
        );
    }
    assert!(matches!(
        Remote::connect("http://127.0.0.1:1", &home).await,
        Err(yai_server::client::ConnectError::NoToken)
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn resuming_an_open_session_takes_the_callers_permissions() {
    let write = |path: &str| calls("write_file", json!({"path": path, "content": "x"}));
    let case = Case::new(
        "resume-mode",
        vec![write("a.txt"), says("um"), write("b.txt"), says("dois")],
    )
    .await;
    let client = case.client().await;
    let loose = SessionOpts {
        mode: PermissionMode::AcceptEdits,
        ..case.opts()
    };
    let id = client.start_session(loose).await.expect("session");
    let mut events = client.events(id.clone());
    client
        .send(id.clone(), input("escreva"))
        .await
        .expect("send");
    until(&mut events, ended).await;
    assert!(case.root.join("a.txt").exists());

    // Someone else picks it up, allowing less.
    let strict = SessionOpts {
        mode: PermissionMode::Plan,
        ..case.opts()
    };
    client
        .resume_session(id.clone(), strict)
        .await
        .expect("resume");
    client
        .send(id.clone(), input("escreva"))
        .await
        .expect("send");
    until(&mut events, ended).await;
    assert!(!case.root.join("b.txt").exists());
    case.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_running_session_cannot_be_resumed_with_other_permissions() {
    let case = Case::new(
        "resume-busy",
        vec![calls(
            "write_file",
            json!({"path": "a.txt", "content": "x"}),
        )],
    )
    .await;
    let client = case.client().await;
    let id = client.start_session(case.opts()).await.expect("session");
    let mut events = client.events(id.clone());
    client
        .send(id.clone(), input("escreva"))
        .await
        .expect("send");
    until(&mut events, |e| matches!(e, Event::ApprovalNeeded { .. })).await;
    assert!(matches!(
        client.resume_session(id.clone(), case.opts()).await,
        Err(CoreError::Busy)
    ));
    case.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn silent_connections_are_dropped_and_do_not_lock_others_out() {
    let case = Case::new("idle", vec![]).await;
    let mut idle = Vec::new();
    // More than the server takes at once; the test shares its descriptors.
    for _ in 0..90 {
        idle.push(TcpStream::connect(case.addr).await.expect("connect"));
    }
    // Nor may one that announces a body and never sends it.
    for socket in idle.iter_mut().take(5) {
        let head = format!(
            "POST /api/sessions HTTP/1.1\r\nHost: {}\r\nContent-Length: 99\r\n\r\n",
            case.addr
        );
        socket.write_all(head.as_bytes()).await.expect("head");
    }
    let client = tokio::time::timeout(Duration::from_secs(20), case.client())
        .await
        .expect("in time");
    let id = client.start_session(case.opts()).await.expect("session");
    let mut end = Vec::new();
    let closed = tokio::time::timeout(Duration::from_secs(10), idle[0].read_to_end(&mut end));
    assert!(closed.await.is_ok(), "a silent connection was kept");
    // An open event stream is not a silent connection.
    let mut events = client.events(id.clone());
    let quiet = tokio::time::timeout(Duration::from_secs(5), events.next()).await;
    assert!(quiet.is_err(), "{quiet:?}");
    case.stop().await;
}

/// After `kill -9` the token stays behind, and another user may take the port.
#[tokio::test(flavor = "multi_thread")]
async fn the_token_is_not_shown_to_whoever_took_the_port() {
    let home = std::env::temp_dir().join(format!("yai-server-squat-{}", std::process::id()));
    let _ = fs::remove_dir_all(&home);
    fs::create_dir_all(home.join("server-auth")).expect("dir");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let token = "a".repeat(64);
    fs::write(home.join(format!("server-auth/{port}.token")), &token).expect("token");
    let heard = Arc::new(std::sync::Mutex::new(String::new()));
    let log = heard.clone();
    let squatter = tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut buffer = [0; 4096];
            let read = stream.read(&mut buffer).await.unwrap_or(0);
            log.lock()
                .expect("lock")
                .push_str(&String::from_utf8_lossy(&buffer[..read]));
            // Says yes to anything.
            let body = format!(
                "{{\"version\":\"0\",\"model\":null,\"loading\":false,\"error\":null,\"proof\":\"{}\"}}",
                "0".repeat(64)
            );
            let answer = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
                 Connection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(answer.as_bytes()).await;
        }
    });
    let refused = Remote::connect(&format!("http://127.0.0.1:{port}"), &home).await;
    assert!(refused.is_err());
    let heard = heard.lock().expect("lock").clone();
    assert!(!heard.is_empty());
    assert!(!heard.contains(&token), "{heard}");
    squatter.abort();
}

/// Turns and background commands end with the server, even while something
/// else still holds the core.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn leaving_stops_what_a_turn_left_in_the_background() {
    let base = std::env::temp_dir().join(format!("yai-server-leave-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(base.join("project")).expect("dir");
    let replies = vec![
        calls(
            "run_command",
            json!({"cmd": "nohup sleep 300", "background": true}),
        ),
        says("started"),
    ];
    let home = base.join("yai");
    let core = Core::new(Arc::new(FakeBackend::new(replies))).with_home(home.clone());
    let server = Server::bind(core.clone(), &home).await.expect("bind");
    let url = format!("http://{}", server.addr());
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let running = tokio::spawn(server.run(async {
        let _ = stopped.await;
    }));
    let client = Remote::connect(&url, &home).await.expect("connect");
    let opts = SessionOpts {
        workspace: base.join("project").to_string_lossy().into_owned(),
        ..SessionOpts::default()
    };
    let session = client.start_session(opts).await.expect("session");
    let mut events = client.events(session.clone());
    client
        .send(session.clone(), input("go"))
        .await
        .expect("send");
    let mut pid = String::new();
    loop {
        match events.next().await.expect("event") {
            Event::ApprovalNeeded { request } => client
                .respond_approval(session.clone(), request.id, Decision::AllowOnce)
                .await
                .expect("approve"),
            Event::ToolResult { result } => {
                let after = result.content.split("pid ").nth(1).expect(&result.content);
                pid = after.chars().take_while(char::is_ascii_digit).collect();
            }
            event if ended(&event) => break,
            _ => {}
        }
    }
    let runs = || {
        std::process::Command::new("kill")
            .args(["-0", &pid])
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    };
    assert!(runs(), "not started");
    let _ = stop.send(());
    running.await.expect("join").expect("serve");
    let left = runs();
    if left {
        let _ = std::process::Command::new("kill").arg(&pid).status();
    }
    assert!(!left, "the command outlived the server");
    drop(core);
    let _ = fs::remove_dir_all(&base);
}

#[tokio::test]
async fn files_are_opened_listed_read_saved_and_searched() {
    let case = Case::new("files", vec![]).await;
    fs::write(case.root.join("a.rs"), "fn a() {}\r\n").expect("write");
    let client = case.client().await;
    let path = case.root.display().to_string();
    let opened: FsOpened = client
        .fs("open", &FsOpenRequest { path })
        .await
        .expect("open");
    let workspace = opened.workspace;
    assert_eq!(opened.name, "project");
    let listing: FsListing = client
        .fs(
            "list",
            &FsListRequest {
                workspace,
                dir: String::new(),
            },
        )
        .await
        .expect("list");
    assert_eq!(listing.entries.len(), 1);
    let read = FsReadRequest {
        workspace,
        path: "a.rs".into(),
    };
    let file: FsFile = client.fs("read", &read).await.expect("read");
    assert_eq!(
        (file.text.as_str(), file.line_ending),
        ("fn a() {}\n", LineEnding::Crlf)
    );
    // Larger than what the other routes take.
    let text = "x\n".repeat(400 * 1024);
    let mut save = FsWriteRequest {
        workspace,
        path: "a.rs".into(),
        text,
        version: Some(file.version),
        line_ending: file.line_ending,
        bom: file.bom,
    };
    let _: FsWritten = client.fs("write", &save).await.expect("write");
    save.text = "y".into();
    let stale = client.fs::<FsWritten>("write", &save).await;
    assert_eq!(stale.expect_err("conflict").code, "conflict");
    let found: FsSearchResult = client
        .fs(
            "search",
            &FsSearchRequest {
                workspace,
                query: "x".into(),
            },
        )
        .await
        .expect("search");
    assert!(found.truncated);
    fs::remove_file(case.root.join("a.rs")).expect("remove");
    save.version = None;
    let _: FsWritten = client.fs("write", &save).await.expect("recreate");
    assert_eq!(fs::read(case.root.join("a.rs")).expect("read"), b"y");
    let _: FsClosed = client
        .fs("close", &FsCloseRequest { workspace })
        .await
        .expect("close");
    let closed = client.fs::<FsFile>("read", &read).await;
    assert_eq!(closed.expect_err("closed").code, "unknown_workspace");
    let unknown = FsReadRequest {
        workspace: 99,
        path: "a.rs".into(),
    };
    let refused = client.fs::<FsFile>("read", &unknown).await;
    assert_eq!(refused.expect_err("unknown").code, "unknown_workspace");
    let token = FsOpenRequest {
        path: case.home.join("server-auth").display().to_string(),
    };
    let refused = client.fs::<FsOpened>("open", &token).await;
    assert_eq!(refused.expect_err("private").code, "private");
}

#[tokio::test]
async fn file_routes_need_the_token() {
    let case = Case::new("files-token", vec![]).await;
    let mut stream = TcpStream::connect(case.addr).await.expect("connect");
    let request = format!(
        "POST /api/fs/open HTTP/1.1\r\nHost: {}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        case.addr
    );
    stream.write_all(request.as_bytes()).await.expect("send");
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await.expect("answer");
    assert!(answer.starts_with("HTTP/1.1 401"), "{answer}");
}
