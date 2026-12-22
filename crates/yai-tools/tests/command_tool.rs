//! `run_command`: what the model sees, and that nothing is left running.

use std::fs;
use std::path::PathBuf;
use std::thread::sleep;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use yai_tools::{Workspace, run};

fn workspace(name: &str) -> (Workspace, PathBuf) {
    let root = std::env::temp_dir().join(format!("yai-cmd-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("sub")).expect("dir");
    (Workspace::new(root.clone()), root)
}

fn call(ws: &Workspace, args: Value) -> String {
    match run(ws, "run_command", &args) {
        Ok(output) => output,
        Err(error) => format!("ERROR: {error}"),
    }
}

/// The same thing in `sh` and in PowerShell.
fn shell<'a>(unix: &'a str, windows: &'a str) -> &'a str {
    if cfg!(windows) { windows } else { unix }
}

fn wait_for(limit: u64, mut done: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(limit);
    while Instant::now() < end {
        if done() {
            return true;
        }
        sleep(Duration::from_millis(100));
    }
    false
}

#[test]
fn shows_output_and_exit_code() {
    let (ws, _) = workspace("ok");
    assert_eq!(call(&ws, json!({"cmd": "echo olá"})), "olá\n(exit code 0)");
    assert_eq!(
        call(&ws, json!({"cmd": "exit 3"})),
        "(no output)\n(exit code 3)"
    );
}

#[test]
fn runs_in_the_workspace_and_never_outside_it() {
    let (ws, root) = workspace("cwd");
    fs::write(root.join("sub/here.txt"), "x").expect("write");
    let out = call(
        &ws,
        json!({"cmd": shell("ls", "Get-ChildItem -Name"), "cwd": "sub"}),
    );
    assert_eq!(out, "here.txt\n(exit code 0)");
    let out = call(&ws, json!({"cmd": "echo x", "cwd": ".."}));
    assert!(
        out.starts_with("ERROR: cwd must be a directory inside the workspace"),
        "{out}"
    );
    let out = call(&ws, json!({"cmd": "echo x", "cwd": "missing"}));
    assert!(
        out.starts_with("ERROR: cwd must be a directory inside the workspace"),
        "{out}"
    );
}

#[test]
fn colors_and_redrawn_lines_are_cleaned() {
    let (ws, _) = workspace("ansi");
    let out = call(
        &ws,
        json!({"cmd": shell(
            "printf '\\033[31mred\\033[0m\\n10%%\\r100%%\\n'",
            "$e=[char]27; \"$e[31mred$e[0m\"; \"10%`r100%\""
        )}),
    );
    assert_eq!(out, "red\n100%\n(exit code 0)");
}

#[test]
fn ten_thousand_lines_keep_the_head_the_tail_and_a_readable_file() {
    let (ws, _) = workspace("long");
    let out = call(
        &ws,
        json!({"cmd": shell(
            "i=1; while [ $i -le 10000 ]; do echo line $i; i=$((i+1)); done",
            "1..10000 | ForEach-Object { \"line $_\" }"
        )}),
    );
    assert!(
        out.starts_with("line 1\nline 2\n"),
        "{}",
        &out[..200.min(out.len())]
    );
    assert!(
        out.ends_with("line 9999\nline 10000\n(exit code 0)"),
        "{out}"
    );
    assert!(out.lines().count() < 220 && out.len() < 35_000);
    let note = out
        .lines()
        .find(|line| line.starts_with("(... "))
        .expect("note");
    assert!(note.contains("9800 lines omitted"), "{note}");
    let path = note
        .split("full output in ")
        .nth(1)
        .and_then(|p| p.split(';').next())
        .expect("path");
    let page = run(
        &ws,
        "read_file",
        &json!({"path": path, "offset": 5000, "limit": 1}),
    )
    .expect("read");
    assert!(page.starts_with("5000: line 5000"), "{page}");
}

#[test]
fn secrets_do_not_reach_the_command() {
    let (ws, _) = workspace("env");
    // Cargo sets CARGO_PKG_NAME for tests; the secret one is filtered by its name.
    let out = call(
        &ws,
        json!({"cmd": shell(
            "echo [$CARGO_PKG_NAME]; env | grep -c -i -E 'token|secret|password' ; true",
            "\"[$env:CARGO_PKG_NAME]\"; @(Get-ChildItem env: | Where-Object Name -match 'token|secret|password').Count"
        )}),
    );
    assert_eq!(out, "[yai-tools]\n0\n(exit code 0)");
}

#[test]
fn a_command_waiting_for_input_does_not_hang() {
    let (ws, _) = workspace("stdin");
    let started = Instant::now();
    let out = call(
        &ws,
        json!({"cmd": shell("cat; echo done", "$null = $input; 'done'"), "timeout": 20}),
    );
    assert!(
        out.contains("done") && started.elapsed() < Duration::from_secs(15),
        "{out}"
    );
}

#[test]
fn a_timeout_kills_the_whole_process_tree() {
    let (ws, root) = workspace("tree");
    // A grandchild that writes a file later, unless it dies with the rest.
    let cmd = shell(
        "sh -c 'sleep 4; echo x > marker' & echo started; wait",
        "Start-Process -NoNewWindow powershell -ArgumentList '-NoProfile','-Command','Start-Sleep 10; Set-Content marker x'; 'started'; Start-Sleep 60",
    );
    let limit = if cfg!(windows) { 6 } else { 1 };
    let started = Instant::now();
    let out = call(&ws, json!({"cmd": cmd, "timeout": limit}));
    assert!(
        started.elapsed() < Duration::from_secs(limit + 8),
        "{:?}",
        started.elapsed()
    );
    assert!(
        out.starts_with("ERROR: ") && out.contains("started"),
        "{out}"
    );
    assert!(out.contains("timed out after"), "{out}");
    sleep(Duration::from_secs(if cfg!(windows) { 8 } else { 5 }));
    assert!(!root.join("marker").exists());
}

#[test]
fn a_background_command_returns_at_once_and_dies_with_the_workspace() {
    let (ws, root) = workspace("background");
    let cmd = shell(
        "echo up; sleep 8; echo x > marker",
        "'up'; Start-Sleep 8; Set-Content marker x",
    );
    let started = Instant::now();
    let out = call(&ws, json!({"cmd": cmd, "background": true}));
    assert!(started.elapsed() < Duration::from_secs(5), "{out}");
    assert!(out.starts_with("Running in the background"), "{out}");
    let path = out
        .split("Output goes to ")
        .nth(1)
        .and_then(|p| p.split(';').next())
        .expect("path")
        .to_owned();
    assert!(wait_for(6, || fs::read_to_string(&path)
        .is_ok_and(|log| log.contains("up"))));
    drop(ws);
    sleep(Duration::from_secs(9));
    assert!(!root.join("marker").exists());
}

#[test]
fn an_empty_command_is_rejected() {
    let (ws, _) = workspace("empty");
    assert_eq!(call(&ws, json!({"cmd": "  "})), "ERROR: cmd is empty");
}

#[test]
fn log_files_do_not_outlive_their_use() {
    let (ws, _) = workspace("logs");
    let long = shell("seq 1 1000", "1..1000");
    let out = call(&ws, json!({"cmd": long}));
    let path = out
        .split("full output in ")
        .nth(1)
        .and_then(|p| p.split(';').next())
        .expect("path")
        .to_owned();
    assert!(fs::metadata(&path).is_ok());
    drop(ws);
    assert!(fs::metadata(&path).is_err(), "removed with the session");
}

#[test]
fn only_so_many_commands_can_run_in_the_background() {
    let (ws, _) = workspace("many");
    let sleep = shell("sleep 30", "Start-Sleep 30");
    for _ in 0..8 {
        let out = call(&ws, json!({"cmd": sleep, "background": true}));
        assert!(out.starts_with("Running in the background"), "{out}");
    }
    let out = call(&ws, json!({"cmd": sleep, "background": true}));
    assert!(
        out.starts_with("ERROR: 8 commands are already running in the background"),
        "{out}"
    );
}

#[test]
fn aligned_text_and_blank_lines_survive() {
    let (ws, _) = workspace("align");
    let out = call(
        &ws,
        json!({"cmd": shell("printf 'a      b\\n\\nc\\033[3Cd\\n'", "'a      b'; ''; \"c$([char]27)[3Cd\"")}),
    );
    assert_eq!(out, "a      b\n\nc   d\n(exit code 0)");
}
