use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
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
}

#[derive(Debug, Clone, Default)]
pub struct Outcome {
    pub id: String,
    pub category: String,
    pub language: String,
    pub solved: bool,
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

/// Whether the task is solved in `folder`. The script is only put there now,
/// and runs isolated, as what it tests was written by a model.
pub fn verify(task: &Task, folder: &Path) -> Result<bool, String> {
    let script = folder.join(VERIFY);
    let _ = fs::remove_file(&script);
    fs::copy(task.folder.join("verify.sh"), &script).map_err(|e| e.to_string())?;
    let workspace = Workspace::new(folder.to_owned());
    workspace.set_sandbox(true);
    let command = json!({"cmd": format!("sh {VERIFY}"), "timeout": 300});
    let result = yai_tools::run(&workspace, "run_command", &command);
    let _ = fs::remove_file(&script);
    match result {
        Ok(output) => Ok(output
            .lines()
            .any(|line| line.trim_end() == "(exit code 0)")),
        Err(error) => Err(error.to_string()),
    }
}

/// What `yai exec --output-format stream-json` told.
fn read_events(out: &str, outcome: &mut Outcome) {
    let mut finished = false;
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
                finished = true;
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
    if !finished {
        outcome.problem = Some("the run gave no result".into());
    }
}

/// Runs the agent in `folder`, killing it when the task's time is up.
fn agent(task: &Task, folder: &Path, settings: &Settings, outcome: &mut Outcome) {
    let (language, prompt) = task.prompt(settings.language.as_deref());
    outcome.language = language.to_owned();
    let mut command = Command::new(&settings.yai);
    command
        .args(["exec", "-p", prompt, "--output-format", "stream-json"])
        .args(["--permission-mode", "auto", "--on-question", "first"])
        .args(["--bare", "--lang", language])
        .current_dir(folder)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if let Some(model) = &settings.model {
        command.args(["--model", model]);
    }
    let started = Instant::now();
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            outcome.problem = Some(format!("yai did not start: {error}"));
            return;
        }
    };
    let reader = child.stdout.take().map(|mut stdout| {
        std::thread::spawn(move || {
            let mut out = Vec::new();
            let _ = stdout.read_to_end(&mut out);
            String::from_utf8_lossy(&out).into_owned()
        })
    });
    let limit = Duration::from_secs(task.timeout_secs);
    let mut late = false;
    while matches!(child.try_wait(), Ok(None)) {
        if started.elapsed() > limit {
            late = true;
            let _ = child.kill();
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = child.wait();
    outcome.seconds = started.elapsed().as_secs_f64();
    // A process left behind may hold the pipe: it is not waited for.
    let out = match reader {
        Some(reader) if !late => reader.join().unwrap_or_default(),
        _ => String::new(),
    };
    read_events(&out, outcome);
    if late {
        outcome.problem = Some("the time was up".into());
    }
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
}
