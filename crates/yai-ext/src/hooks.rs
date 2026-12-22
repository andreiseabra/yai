//! The user's commands run at points of a session (`docs/plano/04-agente.md`
//! §10). Each gets JSON on its input and may answer with JSON. A hook only ever
//! tightens: what the rules refuse or ask about stays so.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

#[cfg(windows)]
use process_wrap::tokio::JobObject;
#[cfg(unix)]
use process_wrap::tokio::ProcessGroup;
use process_wrap::tokio::{ChildWrapper, CommandWrap};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const TIMEOUT: Duration = Duration::from_secs(60);
/// Most read of what a hook writes.
const OUTPUT: u64 = 64 * 1024;
const HOOKS: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    SessionStart,
    PreTool,
    PostTool,
    Stop,
}

impl Event {
    pub const ALL: [Self; 4] = [
        Self::SessionStart,
        Self::PreTool,
        Self::PostTool,
        Self::Stop,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::SessionStart => "session_start",
            Self::PreTool => "pre_tool",
            Self::PostTool => "post_tool",
            Self::Stop => "stop",
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hook {
    /// Tool names apart by `|`; none means all.
    #[serde(default, rename = "match")]
    pub tools: Option<String>,
    pub command: String,
}

/// What a project's hook is accepted as: any change asks again.
pub fn approval(event: Event, hook: &Hook) -> String {
    // As JSON, so that no two hooks read the same.
    let hook = serde_json::to_string(&(&hook.tools, &hook.command)).unwrap_or_default();
    format!("hook {}: {hook}", event.name())
}

/// The hooks a settings document declares, under `hooks`.
pub fn declared(settings: &Value) -> Result<Vec<(Event, Hook)>, String> {
    let Some(hooks) = settings.get("hooks") else {
        return Ok(Vec::new());
    };
    let events = hooks.as_object().ok_or("`hooks` must be an object")?;
    let mut found = Vec::new();
    for (name, list) in events {
        let event = Event::ALL
            .into_iter()
            .find(|event| event.name() == name)
            .ok_or_else(|| format!("there is no hook event `{name}`"))?;
        let list: Vec<Hook> = serde_json::from_value(list.clone())
            .map_err(|error| format!("hooks of `{name}`: {error}"))?;
        found.extend(list.into_iter().map(|hook| (event, hook)));
    }
    Ok(found)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Gate {
    Pass,
    Ask,
    Deny(String),
}

/// How one run of a hook ended.
struct Ran {
    /// What it answered, if it was JSON.
    answer: Value,
    /// Why it says no: exit code 2.
    blocked: Option<String>,
    failed: Option<String>,
    /// It wrote something that is not JSON.
    garbled: bool,
}

#[derive(Debug, Default, Clone)]
pub struct Hooks {
    hooks: Vec<(Event, Hook)>,
    folder: PathBuf,
    environment: Vec<(OsString, OsString)>,
}

fn text(answer: &Value, key: &str) -> Option<String> {
    let text = answer.get(key)?.as_str()?.trim();
    (!text.is_empty()).then(|| text.chars().take(4_000).collect())
}

impl Hooks {
    pub fn new(
        hooks: Vec<(Event, Hook)>,
        folder: &Path,
        environment: Vec<(OsString, OsString)>,
    ) -> Self {
        Self {
            hooks: hooks.into_iter().take(HOOKS).collect(),
            folder: folder.to_owned(),
            environment,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.hooks.is_empty()
    }

    fn of<'a>(&'a self, event: Event, tool: Option<&'a str>) -> impl Iterator<Item = &'a Hook> {
        self.hooks
            .iter()
            .filter(move |(of, hook)| {
                *of == event
                    && hook.tools.as_deref().is_none_or(|names| {
                        tool.is_some_and(|tool| names.split('|').any(|n| n == tool || n == "*"))
                    })
            })
            .map(|(_, hook)| hook)
    }

    async fn run(&self, hook: &Hook, input: &Value) -> Ran {
        let failed = |why: String| Ran {
            answer: Value::Null,
            blocked: None,
            failed: Some(why),
            garbled: false,
        };
        match tokio::time::timeout(TIMEOUT, self.spawn(hook, input)).await {
            Err(_) => failed("the hook took too long".into()),
            Ok(Err(error)) => failed(format!("the hook could not run: {error}")),
            Ok(Ok((code, out, errors))) => {
                let errors: String = errors.trim().chars().take(2_000).collect();
                Ran {
                    answer: serde_json::from_str(out.trim()).unwrap_or(Value::Null),
                    garbled: !out.trim().is_empty()
                        && serde_json::from_str::<Value>(out.trim()).is_err(),
                    blocked: (code == Some(2)).then(|| errors.clone()),
                    failed: (!matches!(code, Some(0 | 2)))
                        .then(|| format!("the hook failed: {errors}")),
                }
            }
        }
    }

    async fn spawn(
        &self,
        hook: &Hook,
        input: &Value,
    ) -> std::io::Result<(Option<i32>, String, String)> {
        let (program, flags): (&str, &[&str]) = if cfg!(windows) {
            (
                "powershell.exe",
                &["-NoProfile", "-NonInteractive", "-Command"],
            )
        } else {
            ("/bin/sh", &["-c"])
        };
        let mut command = tokio::process::Command::new(program);
        command
            .args(flags)
            .arg(&hook.command)
            .current_dir(&self.folder)
            .env_clear()
            .envs(self.environment.iter().map(|(name, value)| (name, value)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let mut command = CommandWrap::from(command);
        #[cfg(unix)]
        command.wrap(ProcessGroup::leader());
        #[cfg(windows)]
        command.wrap(JobObject);
        // Dropped when the time is up, which ends the hook and what it started.
        let mut child = Running(command.spawn()?);
        let input = input.to_string();
        let stdin = child.0.stdin().take();
        let stdout = child.0.stdout().take();
        let stderr = child.0.stderr().take();
        let write = async {
            if let Some(mut stdin) = stdin {
                // A hook need not read what it is given.
                let _ = stdin.write_all(input.as_bytes()).await;
            }
        };
        async fn read(from: Option<impl tokio::io::AsyncRead + Unpin>) -> String {
            let mut bytes = Vec::new();
            if let Some(from) = from {
                let mut limited = from.take(OUTPUT);
                let _ = limited.read_to_end(&mut bytes).await;
                // The rest is read away, or the hook would wait to write it.
                let _ = tokio::io::copy(&mut limited.into_inner(), &mut tokio::io::sink()).await;
            }
            String::from_utf8_lossy(&bytes).into_owned()
        }
        let (_, out, errors) = tokio::join!(write, read(stdout), read(stderr));
        let status = child.0.wait().await?;
        Ok((status.code(), out, errors))
    }

    /// Whether the call may go on. A hook that fails stops it: it may be the
    /// one that guards.
    pub async fn pre_tool(&self, tool: &str, arguments: &Value) -> Gate {
        let input = json!({"event": "pre_tool", "tool": tool, "arguments": arguments});
        let mut gate = Gate::Pass;
        for hook in self.of(Event::PreTool, Some(tool)) {
            let ran = self.run(hook, &input).await;
            if let Some(why) = ran.blocked.or(ran.failed) {
                return Gate::Deny(why);
            }
            if ran.garbled {
                return Gate::Deny("the hook's answer is not JSON".into());
            }
            match ran.answer.get("decision").and_then(Value::as_str) {
                Some("deny" | "block") => {
                    return Gate::Deny(text(&ran.answer, "reason").unwrap_or_default());
                }
                Some("ask") => gate = Gate::Ask,
                // `allow` changes nothing.
                _ => {}
            }
        }
        gate
    }

    /// What is added after the result of a call.
    pub async fn post_tool(&self, tool: &str, arguments: &Value, result: &str) -> Option<String> {
        let input = json!({"event": "post_tool", "tool": tool,
            "arguments": arguments, "result": result});
        let mut added = Vec::new();
        for hook in self.of(Event::PostTool, Some(tool)) {
            let ran = self.run(hook, &input).await;
            added.extend(
                ran.blocked
                    .or(ran.failed)
                    .or_else(|| text(&ran.answer, "context")),
            );
        }
        (!added.is_empty()).then(|| added.join("\n"))
    }

    pub async fn session_start(&self) -> Option<String> {
        let input = json!({"event": "session_start"});
        let mut added = Vec::new();
        for hook in self.of(Event::SessionStart, None) {
            let ran = self.run(hook, &input).await;
            added.extend(text(&ran.answer, "context"));
        }
        (!added.is_empty()).then(|| added.join("\n"))
    }

    /// Why the agent should go on instead of stopping.
    pub async fn stop(&self, answer: &str) -> Option<String> {
        let input = json!({"event": "stop", "answer": answer});
        for hook in self.of(Event::Stop, None) {
            let ran = self.run(hook, &input).await;
            if let Some(why) = ran.blocked.or_else(|| text(&ran.answer, "continue")) {
                return Some(why);
            }
        }
        None
    }
}

struct Running(Box<dyn ChildWrapper>);

impl Drop for Running {
    fn drop(&mut self) {
        // Already over when it ran to the end.
        let _ = self.0.start_kill();
    }
}
