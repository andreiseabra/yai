//! No process is left behind, on the real binary (`07` task 07.2).

use std::path::{Path, PathBuf};
use std::time::Duration;

#[cfg(unix)]
use yai_core::CoreClient;
#[cfg(unix)]
use yai_protocol::SessionOpts;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use yai_server::client::Remote;
use yai_server::host::Hosted;

const SERVER: &str = env!("CARGO_BIN_EXE_yai-server");

fn home(name: &str) -> PathBuf {
    let base = std::env::temp_dir().join(format!("yai-life-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("dir");
    // Windows refuses a home outside the profile.
    if cfg!(windows) {
        let inside = std::env::home_dir()
            .expect("profile")
            .join(format!(".yai-life-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&inside).expect("dir");
        return inside;
    }
    base
}

async fn start(home: &Path, keep: bool) -> Hosted {
    Hosted::start(Path::new(SERVER), home, keep)
        .await
        .expect("start")
}

/// The server removes its token when it leaves in order.
async fn gone(remote: &Remote, home: &Path) -> bool {
    for _ in 0..200 {
        let tokens = std::fs::read_dir(home.join("server-auth")).map_or(0, Iterator::count);
        if tokens == 0 && remote.health().await.is_err() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    false
}

#[tokio::test(flavor = "multi_thread")]
async fn stopping_ends_the_server() {
    let home = home("stop");
    let server = start(&home, false).await;
    let remote = server.remote().expect("remote");
    remote.health().await.expect("health");
    server.stop().await;
    assert!(gone(&remote, &home).await);
    let _ = std::fs::remove_dir_all(&home);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_whose_parent_is_gone_leaves() {
    let home = home("orphan");
    let server = start(&home, false).await;
    let remote = server.remote().expect("remote");
    // All the system does for a program that dies is close its pipes.
    drop(server);
    assert!(gone(&remote, &home).await);
    let _ = std::fs::remove_dir_all(&home);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_kept_server_is_found_again_and_ended_when_no_longer_kept() {
    let home = home("keep");
    let first = start(&home, true).await;
    assert!(first.pid().is_some());
    let remote = first.remote().expect("remote");
    first.stop().await;
    remote.health().await.expect("still there");

    let second = start(&home, true).await;
    assert!(second.pid().is_none(), "a second server was started");
    second.stop().await;
    remote.health().await.expect("still there");

    start(&home, false).await.stop().await;
    assert!(gone(&remote, &home).await);
    let _ = std::fs::remove_dir_all(&home);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_of_the_app_cannot_be_ended_from_outside() {
    let home = home("closed");
    let server = start(&home, false).await;
    let remote = server.remote().expect("remote");
    assert!(remote.stop_server().await.is_err());
    remote.health().await.expect("health");
    server.stop().await;
    let _ = std::fs::remove_dir_all(&home);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_port_taken_over_never_sees_the_token() {
    let home = home("taken");
    start(&home, true).await.stop().await;
    let mut adopted = start(&home, true).await;
    assert!(adopted.pid().is_none());
    adopted.health().await.expect("health");
    let url = std::fs::read_to_string(home.join("app").join("server-url")).expect("url");
    let port: u16 = url
        .rsplit(':')
        .next()
        .and_then(|p| p.parse().ok())
        .expect("port");
    // The server dies, and someone else takes its port.
    let remote = adopted.remote().expect("remote");
    remote.stop_server().await.expect("stop");
    assert!(gone(&remote, &home).await);
    // Its token is left behind, as after a crash.
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port))
        .await
        .expect("bind");
    let heard = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let log = heard.clone();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut bytes = [0; 2048];
            let read = stream.read(&mut bytes).await.unwrap_or(0);
            log.lock()
                .expect("log")
                .push_str(&String::from_utf8_lossy(&bytes[..read]).to_lowercase());
            let _ = stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}")
                .await;
        }
    });
    assert!(adopted.health().await.is_err());
    assert!(adopted.remote().is_none());
    assert!(adopted.health().await.is_err());
    adopted.stop().await;
    let heard = heard.lock().expect("log").clone();
    assert!(heard.contains("/api/handshake"), "{heard}");
    assert!(!heard.contains("authorization"), "{heard}");
    let _ = std::fs::remove_dir_all(&home);
}

#[tokio::test(flavor = "multi_thread")]
async fn two_apps_starting_at_once_share_one_background_server() {
    let home = home("race");
    let (one, two) = tokio::join!(start(&home, true), start(&home, true));
    let started = [one.pid(), two.pid()].iter().flatten().count();
    assert_eq!(started, 1, "one server per folder");
    let remote = one.remote().expect("remote");
    two.stop().await;
    start(&home, false).await.stop().await;
    assert!(gone(&remote, &home).await);
    // Removed as the process ends, a moment after it stops answering.
    let url = home.join("app").join("server-url");
    for _ in 0..100 {
        if !url.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(!url.exists());
    let _ = std::fs::remove_dir_all(&home);
}

/// A command still running when the app closes goes with the server, even one
/// that ignores the hangup of its terminal.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_running_command_does_not_outlive_the_server() {
    for keep in [false, true] {
        let home = home(if keep { "cmd-kept" } else { "cmd" });
        let project = home.join("project");
        std::fs::create_dir_all(&project).expect("dir");
        let server = start(&home, keep).await;
        let remote = server.remote().expect("remote");
        let opts = SessionOpts {
            workspace: project.to_string_lossy().into_owned(),
            ..SessionOpts::default()
        };
        let session = remote.start_session(opts).await.expect("session");
        let shell = remote.clone();
        let command = "nohup sleep 300 >/dev/null 2>&1 & echo $! > pid; sleep 300";
        let running = tokio::spawn(async move { shell.shell(session, command.into()).await });
        let pid = written(&project.join("pid")).await;
        assert!(runs(&pid), "the command did not start");
        if keep {
            server.stop().await;
            start(&home, false).await.stop().await;
        } else {
            server.stop().await;
        }
        assert!(gone(&remote, &home).await);
        let mut left = true;
        for _ in 0..100 {
            left = runs(&pid);
            if !left {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        if left {
            let _ = std::process::Command::new("kill").arg(&pid).status();
        }
        assert!(!left, "the command outlived the server (keep: {keep})");
        running.abort();
        let _ = std::fs::remove_dir_all(&home);
    }
}

#[cfg(unix)]
async fn written(file: &Path) -> String {
    for _ in 0..200 {
        let text = std::fs::read_to_string(file).unwrap_or_default();
        if text.ends_with('\n') {
            return text.trim().to_owned();
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the command wrote no pid");
}

#[cfg(unix)]
fn runs(pid: &str) -> bool {
    std::process::Command::new("kill")
        .args(["-0", pid])
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}
