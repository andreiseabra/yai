//! `yai exec`: one run without anyone at the keyboard (`docs/plano/12-cli.md` §5).
//! The shape of the JSON output is in `docs/exec-output.md`.

use std::future::Future;
use std::io::Write;
use std::time::Instant;

use futures_util::StreamExt;
use serde::Serialize;
use serde_json::{Value, json};
use yai_core::{CoreClient, CoreError};
use yai_protocol::{
    Decision, Event, QuestionRequest, SessionId, SessionOpts, ToolCall, Usage, UserInput,
};

/// Exit codes of the plan's table; 130 and 143 come from the signal.
pub const FAILED: u8 = 1;
pub const USAGE: u8 = 2;
pub const UNAVAILABLE: u8 = 3;
pub const UNANSWERED: u8 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Text,
    Json,
    StreamJson,
}

#[derive(Debug, Clone)]
pub enum Resume {
    /// The last session of this folder.
    Latest,
    Id(String),
}

#[derive(Debug)]
pub struct Options {
    /// One turn each.
    pub prompts: Vec<String>,
    pub format: Format,
    pub resume: Option<Resume>,
    /// Someone is reading: show progress, keep the answer from driving the screen.
    pub terminal: bool,
    pub opts: SessionOpts,
}

#[derive(Serialize)]
struct Report {
    session_id: String,
    result: String,
    is_error: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    structured_output: Option<Value>,
    usage: Usage,
    duration_ms: u64,
    tool_calls: usize,
    permission_denials: Vec<ToolCall>,
    #[serde(skip_serializing_if = "Option::is_none")]
    question: Option<QuestionRequest>,
}

const NOBODY: &str = "nobody can approve this run; do not try this call again";

fn printable(text: &str) -> String {
    text.replace(|c: char| c.is_control() && c != '\n' && c != '\t', "?")
}

/// Stdout may be closed by whoever reads it: that is not our failure.
fn line(out: &mut dyn Write, value: &impl Serialize) {
    if let Ok(text) = serde_json::to_string(value) {
        // JSON leaves DEL and C1 raw, and a terminal obeys them.
        let text: String = text
            .chars()
            .map(|c| match c.is_control() {
                true => format!("\\u{:04x}", u32::from(c)),
                false => c.to_string(),
            })
            .collect();
        let _ = writeln!(out, "{text}").and_then(|()| out.flush());
    }
}

async fn open(client: &dyn CoreClient, options: &Options) -> Result<SessionId, CoreError> {
    let opts = options.opts.clone();
    let id = match &options.resume {
        None => return client.start_session(opts).await,
        Some(Resume::Id(id)) => SessionId(id.clone()),
        Some(Resume::Latest) => {
            let here = std::fs::canonicalize(&opts.workspace).ok();
            client
                .sessions()
                .await?
                .into_iter()
                .find(|s| std::fs::canonicalize(&s.workspace).ok() == here)
                .ok_or(CoreError::UnknownSession)?
                .id
        }
    };
    client.resume_session(id, opts).await
}

/// Runs the prompts and returns the exit code. `stop` ends with the code of the
/// signal that asked for it.
pub async fn run(
    client: &dyn CoreClient,
    options: Options,
    out: &mut dyn Write,
    err: &mut dyn Write,
    stop: impl Future<Output = u8>,
) -> u8 {
    let id = match open(client, &options).await {
        Ok(id) => id,
        Err(error) => {
            let _ = writeln!(err, "{}", printable(&error.to_string()));
            return match error {
                CoreError::Rule(_) | CoreError::UnknownSession | CoreError::Session(_) => USAGE,
                _ => FAILED,
            };
        }
    };
    if options.format == Format::StreamJson {
        line(out, &json!({"type": "init", "session_id": id.0}));
    }
    let mut stop = std::pin::pin!(stop);
    let mut events = client.events(id.clone());
    let mut report = Report {
        session_id: id.0.clone(),
        result: String::new(),
        is_error: false,
        error: None,
        structured_output: None,
        usage: Usage::default(),
        duration_ms: 0,
        tool_calls: 0,
        permission_denials: Vec::new(),
        question: None,
    };
    let started = Instant::now();
    let mut code = 0;
    let mut signal = None;
    for prompt in &options.prompts {
        report.result.clear();
        report.structured_output = None;
        // A question saved by an earlier run is dropped by the new request.
        let mut fresh = true;
        let input = UserInput {
            text: prompt.clone(),
        };
        if let Err(error) = client.send(id.clone(), input).await {
            report.error = Some(error.to_string());
            code = FAILED;
            break;
        }
        loop {
            let event = tokio::select! {
                asked = &mut stop, if signal.is_none() => {
                    signal = Some(asked);
                    let _ = client.interrupt(id.clone()).await;
                    continue;
                }
                event = events.next() => event,
            };
            let Some(event) = event else {
                report.error = Some("the turn ended early".into());
                code = FAILED;
                break;
            };
            if options.format == Format::StreamJson && !matches!(event, Event::Result { .. }) {
                line(out, &event);
            }
            if matches!(event, Event::Token { .. } | Event::ToolCall { .. }) {
                fresh = false;
            }
            match event {
                Event::ToolCall { call } => {
                    report.tool_calls += 1;
                    if options.terminal && options.format == Format::Text {
                        let _ = writeln!(err, "● {}", printable(&call.name));
                    }
                }
                Event::PermissionDenied { call } => report.permission_denials.push(call),
                Event::ApprovalNeeded { request } => {
                    report.permission_denials.push(request.call);
                    let decision = Decision::Deny {
                        instruction: Some(NOBODY.into()),
                    };
                    let _ = client
                        .respond_approval(id.clone(), request.id, decision)
                        .await;
                }
                // Stays only if nothing answers it.
                Event::QuestionRequested { request } => report.question = Some(request),
                Event::QuestionAnswered { .. } => report.question = None,
                Event::QuestionCancelled { .. } if fresh => report.question = None,
                Event::Result {
                    text,
                    usage,
                    truncated,
                } => {
                    report.usage.input += usage.input;
                    report.usage.output += usage.output;
                    report.usage.reasoning += usage.reasoning;
                    report.result = text;
                    if options.opts.output_schema.is_some() {
                        report.structured_output = serde_json::from_str(&report.result).ok();
                        if report.structured_output.is_none() {
                            report.error = Some("the answer is not the JSON that was asked".into());
                            code = FAILED;
                        }
                    }
                    if truncated {
                        let _ = writeln!(err, "warning: the answer was cut at the token limit");
                    }
                    break;
                }
                Event::Error { message } => {
                    code = if report.question.is_some() {
                        UNANSWERED
                    } else {
                        FAILED
                    };
                    report.error = Some(message);
                    break;
                }
                Event::Interrupted => {
                    report.error = Some("interrupted".into());
                    break;
                }
                _ => {}
            }
        }
        if let Some(signal) = signal {
            code = signal;
        }
        report.is_error = code != 0;
        report.duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        if options.format == Format::StreamJson {
            let mut value = serde_json::to_value(&report).unwrap_or_default();
            value["type"] = json!("result");
            line(out, &value);
        }
        if code != 0 {
            break;
        }
    }
    match options.format {
        Format::StreamJson => {}
        Format::Json => line(out, &report),
        Format::Text if code == 0 => {
            let answer = if options.terminal {
                printable(&report.result)
            } else {
                report.result
            };
            let _ = writeln!(out, "{answer}");
        }
        Format::Text => {
            if let Some(question) = &report.question {
                line(err, question);
            }
            let _ = writeln!(err, "{}", printable(&report.error.unwrap_or_default()));
        }
    }
    code
}
