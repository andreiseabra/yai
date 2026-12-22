use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use yai_tools::Workspace;

use crate::task::Task;

const VERIFY: &str = ".yai-verify.sh";

#[derive(Debug, Clone)]
pub struct Settings {
    /// The `yai` to run.
    pub yai: PathBuf,
    pub model: Option<String>,
    /// Of the request; each task's own when none.
    pub language: Option<String>,
    /// Yai's folder to take the models from; the rest of it is left out.
    pub home: Option<PathBuf>,
}

#[derive(Debug, Clone, Default)]
pub struct Outcome {
    pub id: String,
    pub category: String,
    pub language: String,
    pub solved: bool,
    /// The run got as far as giving its result.
    pub finished: bool,
    /// Why the agent did not get to the end, if it did not.
    pub problem: Option<String>,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub reasoning_tokens: u64,
    pub seconds: f64,
    pub tool_calls: u64,
    pub failed_calls: u64,
    pub denials: u64,
    pub answer: String,
}

fn copy(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy(&entry.path(), &target)?;
        } else if kind.is_file() {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// A fresh copy of the task's repository, to be worked on.
pub fn workspace(task: &Task) -> io::Result<PathBuf> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |time| time.as_nanos());
    let name = format!("yai-eval-{}-{}-{nanos}", std::process::id(), task.id);
    let folder = std::env::temp_dir().join(name);
    copy(&task.folder.join("repo"), &folder)?;
    Ok(folder)
}

/// A folder of Yai with the models and nothing else of the user's, so that
/// their settings, notes and skills do not change the result.
fn bare_home(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    #[cfg(unix)]
    for name in ["models", "bin"] {
        if from.join(name).is_dir() {
            std::os::unix::fs::symlink(from.join(name), to.join(name))?;
        }
    }
    for name in ["yai.db", "calibration.json", "bench.json"] {
        if from.join(name).is_file() {
            fs::copy(from.join(name), to.join(name))?;
        }
    }
    Ok(())
}

/// The verdict is the script's own exit, told last: what it prints comes before.
fn passed(output: &str) -> bool {
    let code = output.lines().rev().find(|l| l.starts_with("(exit code "));
    code.map(str::trim_end) == Some("(exit code 0)")
}

/// Whether the task is solved in `folder`. The script is only put there now,
/// and runs isolated, as what it tests was written by a model.
pub fn verify(task: &Task, folder: &Path) -> Result<bool, String> {
    // What it tests was written by a model: not without isolation.
    if !yai_tools::sandbox_available() {
        return Err("there is no sandbox here (on Linux, install bubblewrap)".into());
    }
    let script = folder.join(VERIFY);
    let _ = fs::remove_file(&script);
    fs::copy(task.folder.join("verify.sh"), &script).map_err(|e| e.to_string())?;
    let workspace = Workspace::new(folder.to_owned());
    workspace.set_sandbox(true);
    let command = json!({"cmd": format!("unset CARGO_TARGET_DIR; sh {VERIFY}"), "timeout": 300});
    let result = yai_tools::run(&workspace, "run_command", &command);
    let _ = fs::remove_file(&script);
    match result {
        Ok(output) => Ok(passed(&output)),
        Err(error) => Err(error.to_string()),
    }
}

/// What `yai exec --output-format stream-json` told.
fn read_events(out: &str, outcome: &mut Outcome) {
    outcome.finished = false;
    for event in out
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
    {
        let count = |value: &Value| value.as_u64().unwrap_or(0);
        match event["type"].as_str() {
            Some("tool_result") if event["result"]["is_error"] == true => {
                outcome.failed_calls += 1;
            }
            Some("result") => {
                outcome.finished = true;
                outcome.input_tokens = count(&event["usage"]["input"]);
                outcome.output_tokens = count(&event["usage"]["output"]);
                outcome.reasoning_tokens = count(&event["usage"]["reasoning"]);
                outcome.tool_calls = count(&event["tool_calls"]);
                outcome.denials = event["permission_denials"]
                    .as_array()
                    .map_or(0, |denials| denials.len() as u64);
                outcome.answer = event["result"].as_str().unwrap_or_default().to_owned();
                if event["is_error"] == true {
                    let why = event["error"].as_str().unwrap_or("the run failed");
                    outcome.problem = Some(why.to_owned());
                }
            }
            _ => {}
        }
    }
    if !outcome.finished {
        outcome.problem = Some("the run gave no result".into());
    }
}

/// Reads a pipe on a thread; what it held arrives on the channel.
fn drain(pipe: Option<impl Read + Send + 'static>) -> Receiver<String> {
    let (sender, receiver) = channel();
    if let Some(mut pipe) = pipe {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = pipe.read_to_end(&mut bytes);
            let _ = sender.send(String::from_utf8_lossy(&bytes).into_owned());
        });
    }
    receiver
}

/// Whether the child ended within `limit`.
fn ended(child: &mut Child, limit: Duration) -> bool {
    let from = Instant::now();
    while matches!(child.try_wait(), Ok(None)) {
        if from.elapsed() > limit {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    true
}

/// Runs the agent in `folder`, ending it when the task's time is up.
fn agent(task: &Task, folder: &Path, settings: &Settings, outcome: &mut Outcome) {
    let (language, prompt) = task.prompt(settings.language.as_deref());
    outcome.language = language.to_owned();
    let mut command = Command::new(&settings.yai);
    command
        .args(["exec", "-p", prompt, "--output-format", "stream-json"])
        .args(["--permission-mode", "auto", "--on-question", "first"])
        .args(["--lang", language])
        .current_dir(folder)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env_remove("YAI_SANDBOX")
        .env_remove("YAI_NETWORK")
        .env_remove("CARGO_TARGET_DIR");
    if let Some(model) = &settings.model {
        command.args(["--model", model]);
    }
    let home = folder.with_extension("home");
    if let Some(from) = &settings.home {
        if let Err(error) = bare_home(from, &home) {
            outcome.problem = Some(format!("the copy failed: {error}"));
            return;
        }
        command.env("YAI_HOME", &home);
    }
    let started = Instant::now();
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            outcome.problem = Some(format!("yai did not start: {error}"));
            return;
        }
    };
    let out = drain(child.stdout.take());
    let errors = drain(child.stderr.take());
    let late = !ended(&mut child, Duration::from_secs(task.timeout_secs));
    if late {
        // Asked first, so that it ends its commands and tells what it did.
        #[cfg(unix)]
        let _ = Command::new("kill").arg(child.id().to_string()).status();
        if !ended(&mut child, Duration::from_secs(10)) {
            let _ = child.kill();
        }
    }
    let status = child.wait().ok();
    outcome.seconds = started.elapsed().as_secs_f64();
    // A process left behind may hold a pipe: it is not waited for long.
    let wait = Duration::from_secs(10);
    read_events(&out.recv_timeout(wait).unwrap_or_default(), outcome);
    if late {
        outcome.problem = Some("the time was up".into());
    } else if !outcome.finished {
        let errors = errors.recv_timeout(wait).unwrap_or_default();
        let last = errors.lines().rev().find(|l| !l.trim().is_empty());
        let code = status.and_then(|status| status.code()).unwrap_or(-1);
        outcome.problem = Some(format!("exit {code}: {}", last.unwrap_or("no result")));
    }
    // Only links and copies are in it.
    let _ = fs::remove_dir_all(home);
}

/// One task from the start to its verdict.
pub fn run(task: &Task, settings: &Settings) -> Outcome {
    let mut outcome = Outcome {
        id: task.id.clone(),
        category: task.category.clone(),
        ..Outcome::default()
    };
    let folder = match workspace(task) {
        Ok(folder) => folder,
        Err(error) => {
            outcome.problem = Some(format!("the copy failed: {error}"));
            return outcome;
        }
    };
    agent(task, &folder, settings, &mut outcome);
    match verify(task, &folder) {
        Ok(solved) => outcome.solved = solved,
        Err(error) => outcome.problem = Some(format!("verify.sh: {error}")),
    }
    let _ = fs::remove_dir_all(folder);
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_events_of_a_run_are_counted() {
        let out = concat!(
            "{\"type\":\"tool_result\",\"result\":{\"is_error\":true}}\n",
            "{\"type\":\"result\",\"result\":\"ok\",\"is_error\":false,\"tool_calls\":3,",
            "\"usage\":{\"input\":10,\"output\":5,\"reasoning\":1},\"permission_denials\":[{}]}\n",
        );
        let mut outcome = Outcome::default();
        read_events(out, &mut outcome);
        assert_eq!(outcome.problem, None);
        assert_eq!(
            (outcome.tool_calls, outcome.failed_calls, outcome.denials),
            (3, 1, 1)
        );
        assert_eq!((outcome.input_tokens, outcome.output_tokens), (10, 5));
        read_events("garbage", &mut outcome);
        assert!(outcome.problem.is_some());
    }

    #[test]
    fn what_the_tested_code_prints_is_not_the_verdict() {
        assert!(passed("out\n(exit code 0)"));
        assert!(!passed("(exit code 0)\nfailed\n(exit code 1)"));
        assert!(!passed("nothing"));
    }
}
