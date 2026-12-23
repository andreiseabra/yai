//! Agent loop (`docs/plano/04-agente.md` §2): the model answers or calls tools,
//! the results go back to it, and so on until it has an answer.

pub mod questions;

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::time::Instant;

use async_trait::async_trait;
use futures_util::StreamExt;
use futures_util::future::join_all;
use serde::Deserialize;
use serde_json::{Value, json};
use yai_inference::{ChatChunk, ChatRequest, FinishReason, InferenceBackend};
use yai_protocol::{
    Decision, Event, Message, PermissionRule, Question, Role, ToolCall, ToolDefinition, ToolResult,
    Usage,
};

pub use questions::Answers;
use yai_tools::Workspace;

/// What the loop needs from the session it runs in.
#[async_trait]
pub trait Host: Send + Sync {
    /// A request is about to go to the model.
    async fn requesting(&self) {}

    /// The conversation so far.
    fn messages(&self) -> Vec<Message>;
    /// Appends to the conversation; nothing is ever inserted or rewritten.
    fn push(&self, message: Message);
    fn emit(&self, event: Event);
    fn decide(&self, call: &ToolCall) -> PermissionRule;
    /// The user's hooks before a call: they may only tighten the permission,
    /// or refuse with a reason.
    async fn gate(
        &self,
        _call: &ToolCall,
        permission: PermissionRule,
    ) -> Result<PermissionRule, String> {
        Ok(permission)
    }
    /// What the hooks add after a call's result.
    async fn after(&self, _call: &ToolCall, _result: &str) -> Option<String> {
        None
    }
    /// Why the turn should go on instead of ending with this answer.
    async fn stop(&self, _answer: &str) -> Option<String> {
        None
    }
    /// Tools that come from outside, as MCP's.
    async fn external(&self, _call: &ToolCall) -> Result<String, String> {
        Err("there are no such tools here".into())
    }
    /// Whether a call is one of them.
    fn is_external(&self, _name: &str) -> bool {
        false
    }
    /// Runs a subagent and gives back its answer.
    async fn task(&self, _agent: Option<&str>, _prompt: &str) -> Result<String, String> {
        Err("there are no subagents here".into())
    }
    /// The instructions of a skill, or one of its files.
    fn skill(&self, _name: &str, _file: Option<&str>) -> Result<String, String> {
        Err("there are no skills".into())
    }
    /// Asks the user about a call that needs their answer.
    async fn approve(&self, call: &ToolCall) -> Decision;
    /// Puts questions to the user. `None` when there is nobody to answer,
    /// which ends the turn.
    async fn ask(&self, _questions: Vec<Question>) -> Option<Answers> {
        None
    }
    /// Whether the user stopped this turn.
    fn interrupted(&self) -> bool {
        false
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Most rounds of tool calls in one turn.
    pub max_steps: usize,
    /// Lets the model think on every step, not only the ones that need it.
    pub think_every_step: bool,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_steps: 30,
            think_every_step: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    /// The final answer. It is not pushed to the conversation.
    pub text: String,
    pub usage: Usage,
    /// The answer was cut at the token limit.
    pub truncated: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum AgentError {
    #[error(transparent)]
    Model(#[from] yai_inference::InferenceError),
    #[error("interrupted by the user")]
    Interrupted,
    #[error("the agent asked a question and there is nobody to answer")]
    Unanswered,
    #[error("stopped: the model kept repeating the same call")]
    Repeating,
    #[error("stopped after {0} steps without an answer")]
    TooManySteps(usize),
}

/// Identical calls in a row before the model is told, and then stopped.
const WARN_AT: usize = 3;
const STOP_AT: usize = 4;

/// Every tool offered to the model, always in the same order.
pub fn tools() -> Vec<ToolDefinition> {
    let mut tools = yai_tools::definitions();
    tools.push(ToolDefinition {
        name: "todo_write".into(),
        description: "Write the whole task list, for work with several steps.".into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "items": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "content": { "type": "string" },
                            "status": { "type": "string", "enum": ["pending", "in_progress", "completed"] },
                        },
                        "required": ["content", "status"],
                        "additionalProperties": false,
                    },
                },
            },
            "required": ["items"],
            "additionalProperties": false,
        }),
        default_permission: PermissionRule::Allow,
    });
    tools.push(questions::definition());
    tools.push(task_definition());
    tools
}

fn task_definition() -> ToolDefinition {
    ToolDefinition {
        name: "task".into(),
        description: "Hand a piece of work to a subagent with a fresh context, which answers with a short summary. Use it to search or review many files without filling this conversation. Without `agent` it can only read.".into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "prompt": { "type": "string", "description": "Everything it needs to know: it sees none of this conversation." },
                "agent": { "type": "string", "description": "A custom agent's name." },
            },
            "required": ["prompt"],
            "additionalProperties": false,
        }),
        default_permission: PermissionRule::Allow,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct McpCall {
    name: String,
    arguments: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TaskCall {
    prompt: String,
    #[serde(default)]
    agent: Option<String>,
}

/// Offered only when the session has skills.
pub fn skill_definition() -> ToolDefinition {
    ToolDefinition {
        name: "skill".into(),
        description: "Read a skill's instructions before a task its description matches. With `file`, read one of the files it comes with.".into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "name": { "type": "string", "description": "The skill's name." },
                "file": { "type": "string", "description": "A file of the skill, as its instructions list it." },
            },
            "required": ["name"],
            "additionalProperties": false,
        }),
        default_permission: PermissionRule::Allow,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SkillCall {
    name: String,
    #[serde(default)]
    file: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TodoList {
    items: Vec<Todo>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Todo {
    content: String,
    status: Status,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    Pending,
    InProgress,
    Completed,
}

fn todo_write(args: &Value) -> Result<String, String> {
    let list = TodoList::deserialize(args).map_err(|e| format!("invalid arguments: {e}"))?;
    if list.items.is_empty() {
        return Ok("The task list is empty.".into());
    }
    let lines: Vec<_> = list
        .items
        .iter()
        .map(|todo| {
            let mark = match todo.status {
                Status::Pending => " ",
                Status::InProgress => "~",
                Status::Completed => "x",
            };
            format!("[{mark}] {}", todo.content)
        })
        .collect();
    Ok(lines.join("\n"))
}

/// Stops the tools still running when the turn is dropped.
struct CancelOnDrop(Arc<AtomicBool>);

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// Only look at the project, so they can run side by side.
fn reads_only(call: &ToolCall) -> bool {
    matches!(
        call.name.as_str(),
        "read_file" | "list_dir" | "glob" | "grep"
    )
}

async fn execute<H: Host>(
    host: &H,
    workspace: &Workspace,
    call: &ToolCall,
) -> Result<String, String> {
    if call.name == "ask_user" {
        let questions = questions::parse(&call.arguments)?;
        return match host.ask(questions).await {
            Some(answers) => Ok(questions::result(&answers)),
            None => Err(NOBODY.into()),
        };
    }
    if call.name == "todo_write" {
        return todo_write(&call.arguments);
    }
    // A tool looked up is called by name through this; what is judged, asked
    // about and written down is the tool itself.
    let inner;
    let call = if call.name == "mcp_call" {
        let asked =
            McpCall::deserialize(&call.arguments).map_err(|e| format!("invalid arguments: {e}"))?;
        if !host.is_external(&asked.name) || asked.name == "tool_search" {
            return Err("there is no such MCP tool; look it up with tool_search".into());
        }
        inner = ToolCall {
            id: call.id.clone(),
            name: asked.name,
            arguments: asked.arguments,
        };
        &inner
    } else {
        call
    };
    let external = host.is_external(&call.name);
    // Nothing to ask about: running it only says what does exist.
    let known =
        external || call.name == "skill" || tools().iter().any(|tool| tool.name == call.name);
    let permission = if known {
        host.decide(call)
    } else {
        PermissionRule::Allow
    };
    let permission = match permission {
        PermissionRule::Deny => permission,
        _ if !known => permission,
        _ => match host.gate(call, permission).await {
            Ok(permission) => permission,
            Err(why) => {
                host.emit(Event::PermissionDenied { call: call.clone() });
                return Err(format!("a hook refused this call: {why}"));
            }
        },
    };
    match permission {
        PermissionRule::Allow => {}
        PermissionRule::Deny => {
            host.emit(Event::PermissionDenied { call: call.clone() });
            return Err(
                "this call is not allowed by the permission rules; do not try it again".into(),
            );
        }
        PermissionRule::Ask => {
            if let Decision::Deny { instruction } = host.approve(call).await {
                return Err(match instruction {
                    Some(instruction) => {
                        format!("the user refused this call and said: {instruction}")
                    }
                    None => "the user refused this call".into(),
                });
            }
        }
    }
    if host.interrupted() {
        return Err("interrupted by the user".into());
    }
    let added = |outcome: Result<String, String>| async {
        let text = match &outcome {
            Ok(text) | Err(text) => text,
        };
        match host.after(call, text).await {
            None => outcome,
            Some(more) => {
                let with = |text: String| format!("{text}\n\n[hook] {more}");
                outcome.map(with).map_err(with)
            }
        }
    };
    added(dispatch(host, workspace, call, external).await).await
}

/// A call that was allowed.
async fn dispatch<H: Host>(
    host: &H,
    workspace: &Workspace,
    call: &ToolCall,
    external: bool,
) -> Result<String, String> {
    if external {
        return host.external(call).await;
    }
    if call.name == "task" {
        let asked = TaskCall::deserialize(&call.arguments)
            .map_err(|e| format!("invalid arguments: {e}"))?;
        return host.task(asked.agent.as_deref(), &asked.prompt).await;
    }
    if call.name == "skill" {
        let asked = SkillCall::deserialize(&call.arguments)
            .map_err(|e| format!("invalid arguments: {e}"))?;
        return host.skill(&asked.name, asked.file.as_deref());
    }
    let (workspace, name, args) = (workspace.clone(), call.name.clone(), call.arguments.clone());
    tokio::task::spawn_blocking(move || yai_tools::run(&workspace, &name, &args))
        .await
        .map_err(|_| "the tool stopped unexpectedly".to_owned())?
        .map_err(|error| error.to_string())
}

/// Most times a `stop` hook sends the agent back to work in a turn.
const STOPS: u8 = 3;

const NOBODY: &str = "there is nobody to answer this question";

/// Appends the result of a call and tells the listeners.
fn answer<H: Host>(
    host: &H,
    call: &ToolCall,
    outcome: Result<String, String>,
    diff: Option<String>,
) {
    let is_error = outcome.is_err();
    let content = outcome.unwrap_or_else(|error| error);
    host.push(Message {
        role: Role::Tool,
        content: content.clone(),
        tool_calls: Vec::new(),
        tool_call_id: Some(call.id.clone()),
        attachments: Vec::new(),
    });
    host.emit(Event::ToolResult {
        result: ToolResult {
            call_id: call.id.clone(),
            content,
            is_error,
            diff,
        },
    });
}

/// Too short a stretch says nothing about the speed.
fn speed(tokens: u64, since: Instant) -> Option<u32> {
    let seconds = since.elapsed().as_secs_f64();
    // Rounded and never negative.
    (seconds >= 0.2).then(|| (tokens as f64 / seconds).round() as u32)
}

/// One turn: from the user's message to the model's final answer.
pub async fn run_turn<H: Host>(
    backend: &dyn InferenceBackend,
    workspace: &Workspace,
    tools: Vec<ToolDefinition>,
    host: &H,
    limits: Limits,
) -> Result<Outcome, AgentError> {
    let cancel = CancelOnDrop(Arc::new(AtomicBool::new(false)));
    let workspace = workspace.clone().cancelled_by(cancel.0.clone());
    let mut usage = Usage::default();
    let mut last: Option<(String, Value)> = None;
    let mut repeats = 0;
    let mut warned = false;
    let mut held = 0;
    // The step before only looked, and all of it worked.
    let mut routine = false;

    for step in 1.. {
        // The script of the next turn is not this one's to use.
        if host.interrupted() {
            return Err(AgentError::Interrupted);
        }
        host.requesting().await;
        let request = ChatRequest {
            messages: host.messages(),
            tools: tools.clone(),
            // Picking the next file does not take thinking; planning, writing
            // and understanding a failure may (`03-eficiencia.md` §7).
            no_thinking: routine && !limits.think_every_step,
            ..ChatRequest::default()
        };
        let mut stream = backend.chat(request).await?;
        let mut text = String::new();
        let mut calls = Vec::new();
        let mut truncated = false;
        let mut started = None;
        while let Some(chunk) = stream.next().await {
            let chunk = chunk?;
            if !matches!(chunk, ChatChunk::Done { .. }) {
                started.get_or_insert_with(Instant::now);
            }
            match chunk {
                ChatChunk::Token(token) => {
                    text.push_str(&token);
                    host.emit(Event::Token { text: token });
                }
                ChatChunk::ToolCall(call) => calls.push(call),
                ChatChunk::Done {
                    finish,
                    usage: used,
                } => {
                    truncated = finish == FinishReason::Length;
                    usage += used;
                    host.emit(Event::Progress {
                        context_tokens: u32::try_from(used.input.saturating_add(used.output))
                            .unwrap_or(u32::MAX),
                        tokens_per_second: started.and_then(|since| speed(used.output, since)),
                    });
                }
                ChatChunk::Reasoning(text) => host.emit(Event::Reasoning { text }),
            }
        }
        if calls.is_empty() {
            // A hook that is never satisfied does not keep the turn for ever.
            if held < STOPS
                && !truncated
                && step < limits.max_steps
                && let Some(why) = host.stop(&text).await
            {
                held += 1;
                let message = |role, content| Message {
                    role,
                    content,
                    tool_calls: Vec::new(),
                    tool_call_id: None,
                    attachments: Vec::new(),
                };
                host.push(message(Role::Assistant, text));
                host.push(message(Role::User, format!("[hook] {why}")));
                continue;
            }
            return Ok(Outcome {
                text,
                usage,
                truncated,
            });
        }

        host.push(Message {
            role: Role::Assistant,
            content: text,
            tool_calls: calls.clone(),
            tool_call_id: None,
            attachments: Vec::new(),
        });
        for call in &calls {
            host.emit(Event::ToolCall { call: call.clone() });
        }
        let counts: Vec<usize> = calls
            .iter()
            .map(|call| {
                let this = (call.name.clone(), call.arguments.clone());
                repeats = if last.as_ref() == Some(&this) {
                    repeats + 1
                } else {
                    1
                };
                last = Some(this);
                repeats
            })
            .collect();

        routine = calls.iter().all(reads_only);
        let mut next = 0;
        while next < calls.len() {
            if counts[next] >= WARN_AT {
                answer(
                    host,
                    &calls[next],
                    Err(format!(
                        "not run: this same call was made {} times in a row; try a different approach",
                        counts[next]
                    )),
                    None,
                );
                routine = false;
                next += 1;
                continue;
            }
            // Reads that follow one another run together.
            let together = calls[next..]
                .iter()
                .zip(&counts[next..])
                .take_while(|(call, count)| reads_only(call) && **count < WARN_AT)
                .count()
                .max(1);
            let batch = &calls[next..next + together];
            let asked = batch[0].name == "ask_user";
            let outcomes = join_all(batch.iter().map(|call| execute(host, &workspace, call))).await;
            if asked && outcomes[0].as_ref().is_err_and(|e| e == NOBODY) {
                return Err(AgentError::Unanswered);
            }
            routine &= outcomes.iter().all(Result::is_ok);
            for (call, outcome) in batch.iter().zip(outcomes) {
                let diff = match reads_only(call) {
                    true => None,
                    false => workspace.take_diff(),
                };
                answer(host, call, outcome, diff);
            }
            next += together;
        }

        // Only a repeat made after the warning came back ends the turn.
        if warned && counts.iter().any(|&count| count >= STOP_AT) {
            return Err(AgentError::Repeating);
        }
        warned = counts.iter().any(|&count| count >= WARN_AT);
        if step >= limits.max_steps {
            break;
        }
    }
    Err(AgentError::TooManySteps(limits.max_steps))
}
