//! `yai --connect` against a running server, and `yai serve`.

use std::fs;
use std::io::Write;
#[cfg(unix)]
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::Arc;

use yai_core::Core;
use yai_inference::{ChatChunk, FakeBackend, FinishReason};
use yai_protocol::Usage;
use yai_server::Server;

fn says(text: &str) -> Vec<ChatChunk> {
    vec![
        ChatChunk::Token(text.into()),
        ChatChunk::Done {
            finish: FinishReason::Stop,
            usage: Usage::default(),
        },
    ]
}

fn folder(name: &str) -> PathBuf {
    let base = std::env::temp_dir().join(format!("yai-connect-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(base.join("project")).expect("dir");
    base
}

fn yai(base: &std::path::Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_yai"));
    command
        .current_dir(base.join("project"))
        .env("YAI_HOME", base.join("home"))
        // Never there: a command that tried to load a model would fail.
        .env("YAI_LLAMA_SERVER", base.join("sem-llama-server"))
        .env_remove("YAI_LANG")
        .env_remove("YAI_MODEL")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// Runs `yai` with `args` and `input` while the server answers.
async fn run(base: PathBuf, args: Vec<String>, input: &'static str) -> Output {
    tokio::task::spawn_blocking(move || {
        let mut child = yai(&base)
            .args(args)
            .stdin(Stdio::piped())
            .spawn()
            .expect("yai");
        let mut stdin = child.stdin.take().expect("stdin");
        let _ = stdin.write_all(input.as_bytes());
        drop(stdin);
        child.wait_with_output().expect("output")
    })
    .await
    .expect("join")
}

#[tokio::test(flavor = "multi_thread")]
async fn exec_and_plain_talk_to_the_server() {
    let base = folder("use");
    let home = base.join("home");
    let model = Arc::new(FakeBackend::new([says("pelo servidor"), says("de novo")]));
    let core = Core::new(model.clone()).with_home(home.clone());
    let server = Server::bind(core, &home).await.expect("bind");
    let url = format!("http://{}", server.addr());
    let running = tokio::spawn(server.run(std::future::pending()));

    let connect = |rest: &[&str]| {
        let mut args = vec!["--connect".to_owned(), url.clone()];
        args.extend(rest.iter().map(|s| (*s).to_owned()));
        args
    };
    let out = run(base.clone(), connect(&["exec", "-p", "oi"]), "").await;
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "pelo servidor\n");

    let out = run(base.clone(), connect(&["--plain"]), "oi\n/sair\n").await;
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(
        text(&out.stdout).contains("de novo"),
        "{}",
        text(&out.stdout)
    );
    assert_eq!(model.requests().len(), 2);

    // The server chose its model; asking for another would be ignored.
    let out = run(
        base.clone(),
        connect(&["--model", "outro", "exec", "-p", "x"]),
        "",
    )
    .await;
    assert_eq!(out.status.code(), Some(2));
    assert!(
        text(&out.stderr).contains("--model"),
        "{}",
        text(&out.stderr)
    );
    running.abort();
}

#[test]
fn a_server_that_is_not_there_is_said_in_the_users_language() {
    let base = folder("none");
    for (lang, expected) in [("pt-BR", "yai serve"), ("en", "yai serve")] {
        let out = yai(&base)
            .args(["--lang", lang, "--connect", "http://127.0.0.1:1"])
            .args(["exec", "-p", "oi"])
            .output()
            .expect("yai");
        assert_eq!(out.status.code(), Some(3));
        assert!(
            text(&out.stderr).contains(expected),
            "{}",
            text(&out.stderr)
        );
    }
    let out = yai(&base)
        .args(["--connect", "http://example.com:80", "exec", "-p", "oi"])
        .output()
        .expect("yai");
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
    assert!(text(&out.stderr).contains("127.0.0.1"));
}

/// The whole thing with the real `yai serve`: no llama-server, so the model
/// fails to load, which the clients are told.
#[cfg(unix)]
#[test]
fn serve_says_its_address_and_takes_the_token_with_it() {
    use std::os::unix::fs::PermissionsExt;

    let base = folder("serve");
    fs::write(base.join("falso.gguf"), "GGUF").expect("model");
    let imported = yai(&base)
        .args(["models", "import"])
        .arg(base.join("falso.gguf"))
        .output()
        .expect("import");
    assert!(imported.status.success(), "{}", text(&imported.stderr));

    let mut server = yai(&base).arg("serve").spawn().expect("serve");
    let mut first = String::new();
    BufReader::new(server.stdout.take().expect("stdout"))
        .read_line(&mut first)
        .expect("address");
    let url = first.trim().to_owned();
    let port = url.strip_prefix("http://127.0.0.1:").expect(&first);
    let token = base.join(format!("home/server-auth/{port}.token"));
    let secret = fs::read_to_string(&token).expect("token");
    assert_eq!(
        fs::metadata(&token).expect("meta").permissions().mode() & 0o777,
        0o600
    );

    // The load fails a moment after the address is out.
    std::thread::sleep(std::time::Duration::from_secs(3));
    let out = yai(&base)
        .args(["--connect", &url, "exec", "-p", "oi"])
        .output()
        .expect("exec");
    assert_eq!(out.status.code(), Some(3), "{}", text(&out.stderr));
    assert!(
        text(&out.stderr).contains("llama-server"),
        "{}",
        text(&out.stderr)
    );

    // Only our own child is signalled.
    let killed = Command::new("kill")
        .args(["-TERM", &server.id().to_string()])
        .status()
        .expect("kill");
    assert!(killed.success());
    let ended = server.wait_with_output().expect("end");
    assert!(ended.status.success(), "{:?}", ended.status);
    assert!(!token.exists());
    let log = text(&ended.stderr);
    assert!(log.contains("/api/health"), "{log}");
    assert!(!log.contains(&secret), "the token was logged");
}

/// Bare `yai --connect`: the TUI, on a real pseudo terminal.
#[tokio::test(flavor = "multi_thread")]
async fn the_interface_works_over_the_server() {
    let base = folder("tui");
    let home = base.join("home");
    let core =
        Core::new(Arc::new(FakeBackend::new([says("pelo servidor")]))).with_home(home.clone());
    let server = Server::bind(core, &home).await.expect("bind");
    let url = format!("http://{}", server.addr());
    let running = tokio::spawn(server.run(std::future::pending()));
    tokio::task::spawn_blocking(move || screen(&base, &["--connect", &url, "oi"], "pelo servidor"))
        .await
        .expect("join");
    running.abort();
}

/// Runs `yai` on a terminal until `wanted` is on it.
fn screen(base: &std::path::Path, args: &[&str], wanted: &str) {
    use portable_pty::{CommandBuilder, PtySize, native_pty_system};
    use std::io::Read;
    use std::time::{Duration, Instant};

    let pair = native_pty_system()
        .openpty(PtySize {
            rows: 30,
            cols: 100,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("pty");
    let mut command = CommandBuilder::new(env!("CARGO_BIN_EXE_yai"));
    command.args(args);
    command.cwd(base.join("project"));
    command.env("YAI_HOME", base.join("home"));
    command.env("TERM", "xterm-256color");
    command.env_remove("YAI_LANG");
    command.env_remove("YAI_MODEL");
    let mut reader = pair.master.try_clone_reader().expect("reader");
    let mut writer = pair.master.take_writer().expect("writer");
    let (sender, output) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut buffer = [0; 4096];
        while let Ok(read) = reader.read(&mut buffer) {
            if read == 0 || sender.send(buffer[..read].to_vec()).is_err() {
                break;
            }
        }
    });
    let mut child = pair.slave.spawn_command(command).expect("spawn");
    drop(pair.slave);
    let started = Instant::now();
    let mut all = Vec::new();
    let mut answered = [0, 0];
    let mut found = false;
    while !found && started.elapsed() < Duration::from_secs(30) {
        let Ok(bytes) = output.recv_timeout(Duration::from_millis(100)) else {
            continue;
        };
        all.extend_from_slice(&bytes);
        let seen = String::from_utf8_lossy(&all);
        // What a terminal would answer.
        for (count, question, answer) in [(0, "\x1b[6n", "\x1b[1;1R"), (1, "\x1b[c", "\x1b[?62c")] {
            while answered[count] < seen.matches(question).count() {
                let _ = writer.write_all(answer.as_bytes());
                answered[count] += 1;
            }
        }
        let _ = writer.flush();
        // Words may be drawn apart: each one has to show up.
        found = wanted.split(' ').all(|word| seen.contains(word));
    }
    let _ = child.kill();
    let _ = child.wait();
    assert!(found, "{:?}", String::from_utf8_lossy(&all));
}
