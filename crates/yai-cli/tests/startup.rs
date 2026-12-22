//! The interface opens before the model loads (task 02.9).

use std::io::{Read, Write};
use std::process::Command;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use portable_pty::{CommandBuilder, PtySize, native_pty_system};

/// How long until the input is on screen, and what was shown.
fn open(root: &std::path::Path, wanted: &[&str]) -> (Duration, String) {
    let pair = native_pty_system()
        .openpty(PtySize {
            rows: 30,
            cols: 100,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("pty");
    let mut command = CommandBuilder::new(env!("CARGO_BIN_EXE_yai"));
    command.cwd(root);
    command.env("YAI_HOME", root.join("home"));
    // Never there: loading fails, in the background.
    command.env("YAI_LLAMA_SERVER", root.join("sem-llama-server"));
    command.env("TERM", "xterm-256color");
    command.env_remove("YAI_LANG");
    command.env_remove("YAI_MODEL");
    let mut reader = pair.master.try_clone_reader().expect("reader");
    let mut writer = pair.master.take_writer().expect("writer");
    let (sender, output) = mpsc::channel();
    std::thread::spawn(move || {
        let mut buffer = [0; 4096];
        while let Ok(read) = reader.read(&mut buffer) {
            if read == 0 || sender.send(buffer[..read].to_vec()).is_err() {
                break;
            }
        }
    });
    let started = Instant::now();
    let mut child = pair.slave.spawn_command(command).expect("spawn");
    drop(pair.slave);
    let mut all = Vec::new();
    let mut shown = None;
    let mut waiting: Vec<&str> = wanted.to_vec();
    let mut answered = [0, 0];
    while started.elapsed() < Duration::from_secs(30) && !waiting.is_empty() {
        let Ok(bytes) = output.recv_timeout(Duration::from_millis(100)) else {
            continue;
        };
        all.extend_from_slice(&bytes);
        // What a terminal would answer. Looked for in everything read, since a
        // question may come in two pieces.
        let seen = String::from_utf8_lossy(&all);
        for (count, question, answer) in [(0, "\x1b[6n", "\x1b[1;1R"), (1, "\x1b[c", "\x1b[?62c")] {
            while answered[count] < seen.matches(question).count() {
                let _ = writer.write_all(answer.as_bytes());
                answered[count] += 1;
            }
        }
        let _ = writer.flush();
        let text = String::from_utf8_lossy(&all);
        if shown.is_none() && text.contains("Enter") {
            shown = Some(started.elapsed());
        }
        waiting.retain(|part| !text.contains(part));
    }
    let _ = child.kill();
    let _ = child.wait();
    let text = String::from_utf8_lossy(&all).into_owned();
    assert!(waiting.is_empty(), "missing {waiting:?} in {text:?}");
    (shown.expect("the input"), text)
}

#[test]
fn the_input_is_there_at_once_and_a_failed_load_is_said() {
    let root = std::env::temp_dir().join(format!("yai-startup-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("dir");
    std::fs::write(root.join("falso.gguf"), "GGUF").expect("model");
    let imported = Command::new(env!("CARGO_BIN_EXE_yai"))
        .args(["models", "import", "falso.gguf"])
        .current_dir(&root)
        .env("YAI_HOME", root.join("home"))
        .status()
        .expect("import");
    assert!(imported.success());

    // The load ends in an error that reaches the screen.
    // Whether there is a server on this machine or not: this is no model.
    open(&root, &["\u{2717}", "Enter"]);
    // The best of a few: a busy machine must not decide.
    let best = (0..5)
        .map(|_| open(&root, &["Enter"]).0)
        .min()
        .expect("runs");
    println!("the interface opened in {best:?}");
    // The shared Windows machines of the CI start programs much slower.
    let limit = if cfg!(windows) { 600 } else { 150 };
    assert!(best < Duration::from_millis(limit), "{best:?}");
    let _ = std::fs::remove_dir_all(&root);
}
