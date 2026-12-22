//! The user's terminal over the API (`07` task 07.4).

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use yai_core::Core;
use yai_inference::FakeBackend;
use yai_protocol::*;
use yai_server::Server;
use yai_server::client::{Remote, TerminalMessage, TerminalOutput, TerminalSender};
use yai_server::relay::Relays;

struct Case {
    root: PathBuf,
    remote: Remote,
    addr: std::net::SocketAddr,
    workspace: u32,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    running: tokio::task::JoinHandle<()>,
}

impl Case {
    async fn new(name: &str) -> Self {
        let id = format!("yai-terminal-{name}-{}", std::process::id());
        // Windows refuses a home outside the profile.
        let base = match cfg!(windows) {
            true => std::env::home_dir()
                .expect("profile")
                .join(format!(".{id}")),
            false => std::env::temp_dir().join(id),
        };
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("project")).expect("dir");
        let (root, home) = (base.join("project"), base.join("yai"));
        let core = Core::new(Arc::new(FakeBackend::new(Vec::new()))).with_home(home.clone());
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
        let remote = Remote::connect(&format!("http://{addr}"), &home)
            .await
            .expect("connect");
        let opened: FsOpened = remote
            .fs(
                "open",
                &FsOpenRequest {
                    path: root.display().to_string(),
                },
            )
            .await
            .expect("open folder");
        Self {
            root,
            remote,
            addr,
            workspace: opened.workspace,
            stop: Some(stop),
            running,
        }
    }

    async fn terminal(&self) -> (Screen, TerminalSender) {
        let (input, output) = self
            .remote
            .terminal(self.workspace, 120, 40)
            .await
            .expect("terminal");
        let screen = Screen {
            output,
            input: input.clone(),
            seen: String::new(),
            exit: None,
        };
        (screen, input)
    }

    async fn stop(mut self) {
        let _ = self.stop.take().expect("running").send(());
        tokio::time::timeout(Duration::from_secs(20), self.running)
            .await
            .expect("stopped in time")
            .expect("server");
        let _ = fs::remove_dir_all(self.root.parent().expect("base"));
    }
}

struct Screen {
    output: TerminalOutput,
    input: TerminalSender,
    seen: String,
    exit: Option<u32>,
}

impl Screen {
    async fn next(&mut self) -> bool {
        match tokio::time::timeout(Duration::from_secs(30), self.output.next()).await {
            Ok(Some(TerminalMessage::Output(bytes))) => {
                // ConPTY asks where the cursor is and waits for the answer.
                if cfg!(windows) && bytes.windows(4).any(|w| w == b"\x1b[6n") {
                    self.input.input(b"\x1b[1;1R".to_vec()).await;
                }
                self.seen.push_str(&String::from_utf8_lossy(&bytes));
                true
            }
            Ok(Some(TerminalMessage::Exit(code))) => {
                self.exit = Some(code);
                true
            }
            Ok(None) => false,
            Err(_) => panic!("nothing more after {:?}", self.seen),
        }
    }

    async fn wait_for(&mut self, wanted: &str) {
        while !self.seen.contains(wanted) {
            assert!(self.next().await, "no {wanted:?} in {:?}", self.seen);
        }
    }

    /// The process id of the shell, as it says itself.
    async fn shell_pid(&mut self) -> u32 {
        let ask = if cfg!(windows) {
            "echo \"pid=$PID.\""
        } else {
            "echo pid=$$."
        };
        self.input.input(format!("{ask}\r").into_bytes()).await;
        loop {
            let found = self.seen.match_indices("pid=").find_map(|(at, _)| {
                let rest = &self.seen[at + 4..];
                let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
                rest[digits.len()..]
                    .starts_with('.')
                    .then(|| digits.parse().ok())
                    .flatten()
            });
            if let Some(found) = found {
                return found;
            }
            assert!(self.next().await, "no pid in {:?}", self.seen);
        }
    }
}

async fn dies(pid: u32) -> bool {
    let pid = sysinfo::Pid::from_u32(pid);
    for _ in 0..500 {
        let mut system = sysinfo::System::new().expect("system");
        system.refresh_processes(sysinfo::ProcessesToUpdate::Some(&[pid]), true);
        let alive = system
            .process(pid)
            .is_some_and(|p| p.status() != sysinfo::ProcessStatus::Zombie);
        if !alive {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    false
}

#[tokio::test(flavor = "multi_thread")]
async fn typing_output_resize_and_exit() {
    let case = Case::new("basic").await;
    let (mut screen, input) = case.terminal().await;
    input.resize(90, 30).await;
    let ask = if cfg!(windows) {
        "echo ('hel' + 'lo'); exit 5\r"
    } else {
        "stty size; echo hel'l'o; exit 5\r"
    };
    input.input(ask.as_bytes().to_vec()).await;
    screen.wait_for("hello").await;
    if cfg!(unix) {
        screen.wait_for("30 90").await;
    }
    while screen.next().await {}
    assert_eq!(screen.exit, Some(5));
    case.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn hanging_up_kills_the_shell() {
    let case = Case::new("hangup").await;
    let (mut screen, input) = case.terminal().await;
    let pid = screen.shell_pid().await;
    drop((screen, input));
    assert!(dies(pid).await, "{pid} is still running");
    case.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_server_leaves_nothing_running() {
    let case = Case::new("shutdown").await;
    let (mut screen, _input) = case.terminal().await;
    let pid = screen.shell_pid().await;
    case.stop().await;
    assert!(dies(pid).await, "{pid} is still running");
}

#[tokio::test(flavor = "multi_thread")]
async fn refusals_have_their_codes() {
    let case = Case::new("refused").await;
    let unknown = case.remote.terminal(9999, 80, 24).await;
    assert_eq!(unknown.err().expect("refused").code, "unknown_workspace");

    let mut open = Vec::new();
    for _ in 0..yai_tools_limit() {
        open.push(case.terminal().await);
    }
    let too_many = case.remote.terminal(case.workspace, 80, 24).await;
    assert_eq!(too_many.err().expect("refused").code, "too_many_terminals");

    // Without the token there is no terminal.
    let mut stream = TcpStream::connect(case.addr).await.expect("connect");
    let request = format!(
        "GET /api/terminal?workspace={}&cols=80&rows=24 HTTP/1.1\r\nHost: {}\r\n\
         Connection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\n\
         Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n",
        case.workspace, case.addr
    );
    stream.write_all(request.as_bytes()).await.expect("send");
    let mut answer = [0; 32];
    let read = stream.read(&mut answer).await.expect("answer");
    assert!(String::from_utf8_lossy(&answer[..read]).starts_with("HTTP/1.1 401"));
    drop(open);
    case.stop().await;
}

fn yai_tools_limit() -> usize {
    8
}

#[tokio::test(flavor = "multi_thread")]
async fn the_relay_holds_output_until_it_is_acknowledged() {
    let case = Case::new("relay").await;
    let relays = Relays::default();
    let (sender, mut messages) = tokio::sync::mpsc::unbounded_channel();
    let id = relays
        .open(&case.remote, case.workspace, 80, 24, move |message| {
            sender.send(message).is_ok()
        })
        .await
        .expect("open");
    // Far more than the relay lets through unacknowledged.
    let flood = if cfg!(windows) {
        "1..200000 | % { 'x' * 70 }\r"
    } else {
        "yes xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx | head -c 8000000; echo do'n'e\r"
    };
    relays.write(id, flood.as_bytes().to_vec());
    let mut held = 0usize;
    let mut asked = false;
    loop {
        match tokio::time::timeout(Duration::from_secs(3), messages.recv()).await {
            Ok(Some(TerminalMessage::Output(bytes))) => {
                if cfg!(windows) && !asked && bytes.windows(4).any(|w| w == b"\x1b[6n") {
                    asked = true;
                    relays.write(id, b"\x1b[1;1R".to_vec());
                }
                held += bytes.len();
            }
            Ok(other) => panic!("{other:?}"),
            Err(_) => break,
        }
    }
    assert!(held <= yai_server::relay::WINDOW, "{held}");
    if cfg!(unix) {
        // Acknowledged, the rest arrives, down to the last line.
        relays.ack(id, held);
        let mut tail = String::new();
        loop {
            let message = tokio::time::timeout(Duration::from_secs(30), messages.recv()).await;
            let Ok(Some(TerminalMessage::Output(bytes))) = message else {
                panic!("stopped after {tail:?}");
            };
            relays.ack(id, bytes.len());
            tail.push_str(&String::from_utf8_lossy(&bytes));
            // Before cutting: a long prompt may follow in the same message.
            if tail.contains("done\r") {
                break;
            }
            let from = tail.len().saturating_sub(64);
            tail = tail.split_off(tail.floor_char_boundary(from));
        }
    }
    relays.close(id);
    case.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn closing_the_app_ends_its_shells() {
    let case = Case::new("app").await;
    let home = case.root.with_file_name("app-home");
    let server = yai_server::host::Hosted::start(
        std::path::Path::new(env!("CARGO_BIN_EXE_yai-server")),
        &home,
        false,
    )
    .await
    .expect("start");
    let remote = server.remote().expect("remote");
    let opened: FsOpened = remote
        .fs(
            "open",
            &FsOpenRequest {
                path: case.root.display().to_string(),
            },
        )
        .await
        .expect("open folder");
    let (input, output) = remote
        .terminal(opened.workspace, 80, 24)
        .await
        .expect("terminal");
    let mut screen = Screen {
        output,
        input,
        seen: String::new(),
        exit: None,
    };
    let pid = screen.shell_pid().await;
    server.stop().await;
    assert!(dies(pid).await, "{pid} is still running");
    case.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_terminal_opened_across_a_reload_does_not_stay() {
    let case = Case::new("reload").await;
    let relays = Relays::default();
    let mut opening = Box::pin(relays.open(&case.remote, case.workspace, 80, 24, |_| true));
    assert!(futures_util::poll!(&mut opening).is_pending());
    // The page is loaded again while the shell is starting.
    relays.close_all();
    assert_eq!(opening.await.expect_err("refused").code, "unavailable");
    case.stop().await;
}
