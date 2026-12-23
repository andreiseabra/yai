//! Connects a session to the agent loop: project, permissions and events.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use async_trait::async_trait;
use futures_channel::oneshot;
use futures_util::StreamExt;
use serde_json::Value;
use yai_agent::{Answers, Host, Limits};
use yai_ext::agents::{Agent, Agents, Permission};
use yai_ext::hooks::{Gate, Hooks};
use yai_ext::skills::Skills;

use crate::mcp::{Mcp, Servers};
use yai_inference::{ChatChunk, ChatRequest, FinishReason};
use yai_protocol::{
    Decision, Event, Language, Message, OnQuestion, PermissionMode, PermissionRule, Question,
    QuestionRequest, Role, SessionId, SessionOpts, ToolCall, ToolCallId, ToolDefinition,
    ToolResult, Usage,
};
use yai_tools::{Checkpoint, Workspace};

use crate::permissions::{self, Permissions};
use crate::{Core, CoreError, Pending, Reply, TurnGuard, audit};

/// The project a session works on.
pub(crate) struct Project {
    workspace: Workspace,
    /// Changed by the user between calls, even during a turn.
    mode: Mutex<PermissionMode>,
    output_schema: Option<Value>,
    on_question: OnQuestion,
    language: Language,
    root: PathBuf,
    permissions: Arc<Mutex<Permissions>>,
    /// Yai's folder, where the audit log is.
    home: PathBuf,
    session: String,
    /// Read once: the list is part of the start of every request.
    skills: Skills,
    /// Custom agents, for `task`.
    agents: Agents,
    /// The servers to speak MCP with, and the connections once made.
    mcp_servers: Servers,
    mcp: tokio::sync::OnceCell<Mcp>,
    hooks: Hooks,
    /// What the `session_start` hooks gave, once run.
    started: tokio::sync::OnceCell<Option<String>>,
    /// The notes, read once: they are part of the start of every request.
    notes: OnceLock<String>,
    /// The language of the list the model was given.
    skills_language: OnceLock<Language>,
}

fn lock(permissions: &Mutex<Permissions>) -> MutexGuard<'_, Permissions> {
    permissions.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Project {
    pub(crate) fn open(opts: &SessionOpts, home: Option<&Path>) -> Result<Self, CoreError> {
        let root = PathBuf::from(&opts.workspace);
        let root = root.canonicalize().unwrap_or(root);
        if !root.is_dir() {
            return Err(CoreError::Project(format!(
                "{} is not a directory",
                opts.workspace
            )));
        }
        let home = home.ok_or_else(|| CoreError::Project("there is no home directory".into()))?;
        crate::allowed(opts.mode)?;
        let permissions = Permissions::load(&root, home)
            .map_err(|error| CoreError::Project(error.to_string()))?;
        let mut permissions =
            // What runs unasked must also be kept from the network, which only the
            // macOS sandbox does so far.
            permissions.isolating(
                cfg!(target_os = "macos")
                    && isolate(PermissionMode::Auto)
                    && std::env::var("YAI_NETWORK").as_deref() != Ok("open"),
            );
        for (action, rules) in [
            (PermissionRule::Deny, &opts.deny),
            (PermissionRule::Allow, &opts.allow),
        ] {
            for rule in rules {
                permissions
                    .add(action, rule)
                    .map_err(|error| CoreError::Rule(error.to_string()))?;
            }
        }
        let permissions = Arc::new(Mutex::new(permissions));
        let rules = permissions.clone();
        let workspace = Workspace::new(root.clone())
            .checkpoints_in(home.to_owned())
            .deny_reading(move |path| lock(&rules).denies_read(path));
        workspace.set_sandbox(isolate(opts.mode));
        let skills = Skills::discover(&yai_ext::skills::folders(home, &root)).with_builtins();
        for problem in skills.problems() {
            tracing::warn!("skill {problem}");
        }
        let agents = Agents::discover(&yai_ext::agents::folders(home, &root)).with_builtins();
        for problem in agents.problems() {
            tracing::warn!("agent {problem}");
        }
        let mcp_servers = crate::mcp::configured(&root, home);
        let hooks = Hooks::new(
            crate::permissions::hooks(&root, home),
            &root,
            yai_tools::environment(),
        );
        Ok(Self {
            workspace,
            mode: Mutex::new(opts.mode),
            output_schema: opts.output_schema.clone(),
            on_question: opts.on_question,
            language: opts.language,
            root,
            permissions,
            home: home.to_owned(),
            session: String::new(),
            skills,
            agents,
            mcp_servers,
            mcp: tokio::sync::OnceCell::new(),
            hooks,
            started: tokio::sync::OnceCell::new(),
            notes: OnceLock::new(),
            skills_language: OnceLock::new(),
        })
    }
}

impl Project {
    pub(crate) fn set_mode(&self, mode: PermissionMode) {
        self.workspace.set_sandbox(isolate(mode));
        *self.mode.lock().unwrap_or_else(PoisonError::into_inner) = mode;
    }

    fn mode(&self) -> PermissionMode {
        *self.mode.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn unattended(&self) {
        lock(&self.permissions).unattended();
        // Whoever asks from outside is not to be told the user's notes.
        let _ = self.notes.set(String::new());
    }

    pub(crate) fn denies_read(&self, path: &str) -> bool {
        lock(&self.permissions).denies_read(path)
    }

    pub(crate) fn judge(&self, tool: &str, args: &serde_json::Value) -> PermissionRule {
        lock(&self.permissions).decide(self.mode(), tool, args)
    }

    pub(crate) fn read(&self, tool: &str, args: &serde_json::Value) -> Result<String, String> {
        yai_tools::run(&self.workspace, tool, args).map_err(|error| error.to_string())
    }

    pub(crate) fn closed_by(mut self, closing: yai_tools::Closing) -> Self {
        self.workspace = self.workspace.closed_by(closing);
        self
    }

    /// Whether a configured MCP server is connected; `None` before any try.
    pub(crate) fn connected(&self, server: &str) -> Option<bool> {
        self.mcp.get().map(|mcp| mcp.connected(server))
    }

    pub(crate) fn language(&self) -> Language {
        self.language
    }

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    pub(crate) fn workspace(&self) -> &Workspace {
        &self.workspace
    }

    /// Whether the rules let the user attach `path` to a message.
    pub(crate) fn may_attach(&self, path: &str) -> bool {
        !lock(&self.permissions).denies_read(path)
    }

    /// Keeps this session's checkpoints under its id, across restarts.
    pub(crate) fn as_session(&mut self, id: &SessionId) {
        self.workspace = self.workspace.clone().as_session(&id.0);
        self.session.clone_from(&id.0);
    }

    /// Sent once, before the first message, in the language that message uses.
    pub(crate) fn system_prompt(&self, first_message: &str) -> String {
        let language = yai_context::detect_language(first_message, self.language);
        let prompt = yai_context::system_prompt(&self.root, language);
        let mut prompt = prompt;
        if !self.agents.is_empty() {
            let heading = match language {
                Language::PtBr => "Agentes para a ferramenta `task`:",
                Language::En => "Agents for the `task` tool:",
            };
            prompt = format!("{prompt}\n\n{heading}\n{}", self.agents.list());
        }
        if let Some(listing) = self.mcp.get().and_then(Mcp::listing) {
            let heading = match language {
                Language::PtBr => {
                    "Ferramentas MCP (veja os argumentos com `tool_search`, chame com `mcp_call`):"
                }
                Language::En => {
                    "MCP tools (see their arguments with `tool_search`, call with `mcp_call`):"
                }
            };
            prompt = format!("{prompt}\n\n{heading}\n{listing}");
        }
        let notes = self.notes.get_or_init(|| {
            crate::memory::section(&self.root, &self.home, language, &|name| {
                !self.denies_read(name)
            })
        });
        if !notes.is_empty() {
            prompt = format!("{prompt}\n\n{notes}");
        }
        if let Some(Some(context)) = self.started.get() {
            prompt = format!("{prompt}\n\n<hook_output>\n{context}\n</hook_output>");
        }
        if self.skills.is_empty() {
            return prompt;
        }
        let heading = match language {
            Language::PtBr => {
                "Skills: antes da primeira ação, veja se o pedido casa com uma delas. Se casar, sua primeira chamada é `skill` com esse nome, mesmo que a tarefa pareça simples."
            }
            Language::En => {
                "Skills: before your first action, check whether the request matches one. If it does, your first call is `skill` with that name, even if the task looks simple."
            }
        };
        let language = *self.skills_language.get_or_init(|| language);
        let list = self.skills.list_in(language == Language::PtBr);
        format!("{prompt}\n\n{heading}\n{list}")
    }

    pub(crate) fn agents(&self) -> String {
        self.agents.list()
    }

    /// The same list for every request of the session, as the cache needs.
    fn tools(&self) -> Vec<ToolDefinition> {
        let mut tools = yai_agent::tools();
        if !self.skills.is_empty() {
            tools.push(yai_agent::skill_definition());
        }
        if let Some(mcp) = self.mcp.get() {
            tools.extend(mcp.definitions());
        }
        lock(&self.permissions).visible(tools)
    }

    /// Once per session, before the first request.
    pub(crate) async fn connect_mcp(&self) -> &Mcp {
        self.started
            .get_or_init(|| self.hooks.session_start())
            .await;
        self.mcp
            .get_or_init(|| Mcp::connect(self.mcp_servers.clone()))
            .await
    }
}

fn is_external(project: &Project, name: &str) -> bool {
    project
        .mcp
        .get()
        .is_some_and(|mcp| name == "tool_search" || mcp.has(name))
}

async fn external(host: &SessionHost<'_>, call: &ToolCall) -> Result<String, String> {
    let project = host.project;
    let mcp = project.connect_mcp().await;
    if call.name == "tool_search" {
        let query = call.arguments["query"].as_str().unwrap_or_default();
        return Ok(mcp.search(query));
    }
    let ask = |server: String, request| async move {
        // Nobody is asked by a mode or policy that answers by itself.
        let alone = matches!(
            project.mode(),
            PermissionMode::Auto | PermissionMode::DontAsk
        );
        if alone || project.on_question != OnQuestion::Ask {
            return yai_mcp::Reply::Cancel;
        }
        crate::elicit::answer(
            &server,
            request,
            project.language,
            crate::elicit::browser,
            |questions| host.ask_user(questions),
        )
        .await
    };
    mcp.call(&call.name, &call.arguments, ask).await
}

/// One line for the approval card, without anything that could drive a terminal.
fn summary(call: &ToolCall) -> String {
    let subject = ["cmd", "path", "pattern", "query", "agent", "prompt"]
        .iter()
        .find_map(|key| call.arguments.get(key)?.as_str());
    // What is about to be sent to another program is shown whole, or as much
    // as fits.
    let sent = call
        .name
        .starts_with("mcp__")
        .then(|| call.arguments.to_string());
    let subject = sent.as_deref().or(subject);
    let line = match subject {
        Some(subject) => format!("{}: {subject}", call.name),
        None => call.name.clone(),
    };
    let warning = match call.arguments.get("unsandboxed") {
        Some(serde_json::Value::Bool(true)) => "OUTSIDE THE SANDBOX, ",
        _ => "",
    };
    format!("{warning}{line}").replace(char::is_control, " ")
}

struct SessionHost<'a> {
    guard: &'a TurnGuard,
    project: &'a Project,
    /// Calls written down and not yet answered.
    logged: Mutex<HashMap<ToolCallId, Logged>>,
}

struct Logged {
    action: i64,
    allowed: bool,
    /// The session's newest checkpoint before the call.
    before: Option<u64>,
}

impl SessionHost<'_> {
    fn newest_checkpoint(&self) -> Option<Checkpoint> {
        self.project.workspace.own_checkpoints().ok()?.pop()
    }

    /// Writes down a call with an effect, before it runs.
    fn log(&self, call: &ToolCall, allowed: bool, rule: &str) {
        if !permissions::has_effect(&call.name) {
            return;
        }
        let subject = ["cmd", "path"]
            .iter()
            .find_map(|key| call.arguments.get(key)?.as_str())
            .unwrap_or_default();
        let sent = call.name.starts_with("mcp__").then(|| {
            call.arguments
                .to_string()
                .chars()
                .take(500)
                .collect::<String>()
        });
        let subject = sent.as_deref().unwrap_or(subject);
        // The same command does something else in another folder.
        let mut subject = subject.to_owned();
        if call.name == "run_command" {
            let cwd = call.arguments.get("cwd").and_then(Value::as_str);
            if let Some(cwd) = cwd.filter(|cwd| !matches!(*cwd, "" | "." | "./")) {
                subject = format!("[in {cwd}] {subject}");
            }
            if call.arguments.get("background") == Some(&Value::Bool(true)) {
                subject = format!("[background] {subject}");
            }
        }
        let mode = serde_json::to_string(&self.project.mode()).unwrap_or_default();
        let action = audit::Action {
            session: &self.project.session,
            workspace: &self.project.root.to_string_lossy(),
            mode: mode.trim_matches('"'),
            tool: &call.name,
            subject: &subject,
            allowed,
            rule,
            flagged: permissions::always_confirmed(&call.name, &call.arguments)
                || permissions::outside_sandbox(&call.arguments),
        };
        match audit::record(&self.project.home, &action) {
            Ok(action) => {
                let before = self.newest_checkpoint().map(|c| c.id);
                self.logged
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .insert(
                        call.id.clone(),
                        Logged {
                            action,
                            allowed,
                            before,
                        },
                    );
            }
            Err(error) => tracing::warn!(%error, "could not write the audit log"),
        }
    }

    fn log_result(&self, result: &ToolResult) {
        let Some(logged) = self
            .logged
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&result.call_id)
        else {
            return;
        };
        let outcome = match (logged.allowed, result.is_error) {
            (false, _) => "denied",
            (true, true) => "error",
            (true, false) => "ok",
        };
        let checkpoint = self
            .newest_checkpoint()
            .filter(|now| Some(now.id) > logged.before);
        let checkpoint = checkpoint.as_ref().map(|c| (c.id, c.path.as_str()));
        if let Err(error) = audit::finish(&self.project.home, logged.action, outcome, checkpoint) {
            tracing::warn!(%error, "could not write the audit log");
        }
    }

    /// Runs `change` only while this turn is still the session's own.
    fn while_running<T>(&self, change: impl FnOnce(&mut crate::Session) -> T) -> Option<T> {
        let turn = self.guard.turn;
        self.guard
            .inner
            .with(&self.guard.id, |session| {
                session.is_running(turn).then(|| change(session))
            })
            .ok()
            .flatten()
    }
}

#[async_trait]
impl Host for SessionHost<'_> {
    async fn requesting(&self) {
        let (inner, id) = (&self.guard.inner, &self.guard.id);
        if inner.is_full(id) {
            self.compact_now().await;
        }
        self.while_running(|session| session.deliver_queued());
        inner.touch_slot(id);
    }

    fn has_queued(&self) -> bool {
        self.while_running(|session| !session.queued.is_empty())
            .unwrap_or_default()
    }

    async fn compact_now(&self) -> bool {
        match self.guard.inner.compact(&self.guard.id).await {
            Ok(Some((before_tokens, after_tokens))) => {
                self.emit(Event::Compacted {
                    before_tokens,
                    after_tokens,
                });
                true
            }
            Ok(None) => false,
            // The turn goes on; the server says if it no longer fits.
            Err(error) => {
                tracing::warn!(%error, "could not compact");
                false
            }
        }
    }

    fn discard(&self) {
        self.while_running(|session| session.partial.clear());
    }

    fn messages(&self) -> Vec<Message> {
        self.while_running(|session| session.history.clone())
            .unwrap_or_default()
    }

    fn push(&self, message: Message) {
        self.while_running(|session| {
            // The text shown so far now belongs to this message.
            if message.role == Role::Assistant {
                session.partial.clear();
            }
            session.worked |= !message.tool_calls.is_empty();
            session.history.push(message);
            session.save();
        });
    }

    fn emit(&self, event: Event) {
        if let Event::ToolResult { result } = &event {
            self.log_result(result);
        }
        self.while_running(|session| {
            if let Event::Token { text } = &event {
                session.partial.push_str(text);
            }
            if let Event::Progress { context_tokens, .. } = &event {
                session.real_tokens = *context_tokens;
            }
            session.emit(event);
        });
    }

    fn decide(&self, call: &ToolCall) -> PermissionRule {
        let (decision, rule) =
            lock(&self.project.permissions).judge(self.project.mode(), &call.name, &call.arguments);
        // What asks is written down with the answer.
        if decision != PermissionRule::Ask {
            self.log(call, decision == PermissionRule::Allow, &rule);
        }
        decision
    }

    async fn approve(&self, call: &ToolCall) -> Decision {
        self.approve_as(call, "", true).await
    }

    async fn ask(&self, questions: Vec<Question>) -> Option<Answers> {
        self.ask_user(questions).await
    }

    fn interrupted(&self) -> bool {
        self.while_running(|_| ()).is_none()
    }

    async fn task(&self, agent: Option<&str>, prompt: &str) -> Result<String, String> {
        subagent::run(self, agent, prompt).await
    }

    async fn gate(
        &self,
        call: &ToolCall,
        permission: PermissionRule,
    ) -> Result<PermissionRule, String> {
        match self
            .project
            .hooks
            .pre_tool(&call.name, &call.arguments)
            .await
        {
            Gate::Pass => Ok(permission),
            Gate::Deny(why) => {
                self.log(call, false, "pre_tool hook");
                Err(why)
            }
            Gate::Ask if permission != PermissionRule::Allow => Ok(permission),
            Gate::Ask => match self.project.mode() {
                PermissionMode::DontAsk | PermissionMode::Plan => {
                    self.log(call, false, "pre_tool hook asks; nobody is asked");
                    Err("it needs the user's approval, which this mode does not ask".into())
                }
                _ => Ok(PermissionRule::Ask),
            },
        }
    }

    async fn after(&self, call: &ToolCall, result: &str) -> Option<String> {
        let hooks = &self.project.hooks;
        hooks.post_tool(&call.name, &call.arguments, result).await
    }

    async fn stop(&self, answer: &str) -> Option<String> {
        self.project.hooks.stop(answer).await
    }

    fn is_external(&self, name: &str) -> bool {
        is_external(self.project, name)
    }

    async fn external(&self, call: &ToolCall) -> Result<String, String> {
        external(self, call).await
    }

    fn skill(&self, name: &str, file: Option<&str>) -> Result<String, String> {
        self.skill_text(name, file)
    }
}

impl SessionHost<'_> {
    /// `who` says on the card that a subagent asks; `rememberable` whether
    /// "don't ask again" can be offered.
    async fn approve_as(&self, call: &ToolCall, who: &str, rememberable: bool) -> Decision {
        let refused = Decision::Deny { instruction: None };
        if self.interrupted() {
            return refused;
        }
        let (pattern, rule) = {
            let permissions = lock(&self.project.permissions);
            (
                permissions
                    .pattern_for(&call.name, &call.arguments)
                    .filter(|_| rememberable),
                permissions
                    .judge(self.project.mode(), &call.name, &call.arguments)
                    .1,
            )
        };
        let core = Core {
            inner: self.guard.inner.clone(),
        };
        let Ok(answer) = core.ask(
            &self.guard.id,
            Some(self.guard.turn),
            call.clone(),
            format!("{who}{}", summary(call)),
            pattern.clone(),
        ) else {
            return refused;
        };
        let decision = answer.await;
        let (allowed, said) = match &decision {
            Decision::AllowOnce => (true, "the user allowed once"),
            Decision::AllowAlways { .. } => (true, "the user allowed always"),
            Decision::Deny { .. } => (false, "the user refused"),
        };
        self.log(call, allowed, &format!("{rule}; {said}"));
        // Only the rule that was offered is remembered, whatever was sent back.
        if let Decision::AllowAlways { pattern: chosen } = &decision
            && Some(chosen) == pattern.as_ref()
            && let Err(error) = lock(&self.project.permissions).remember(chosen)
        {
            // The call still runs; the next one will ask again.
            tracing::warn!("could not remember the rule: {error}");
        }
        decision
    }

    async fn ask_user(&self, questions: Vec<Question>) -> Option<Answers> {
        use yai_agent::questions::{first_of_each, skip_all};
        // These modes do not stop for the user; the mode may have just changed.
        let policy = match self.project.mode() {
            PermissionMode::Auto | PermissionMode::DontAsk
                if self.project.on_question == OnQuestion::Ask =>
            {
                OnQuestion::Skip
            }
            _ => self.project.on_question,
        };
        match policy {
            OnQuestion::First => return Some(first_of_each(&questions)),
            OnQuestion::Skip => return Some(skip_all(&questions)),
            OnQuestion::Ask | OnQuestion::Fail => {}
        }
        let (sender, receiver) = oneshot::channel();
        let id = &self.guard.id;
        self.while_running(|session| {
            session.answered = None;
            let request = QuestionRequest {
                question_id: session.question_id(id),
                questions,
            };
            session.emit(Event::QuestionRequested {
                request: request.clone(),
            });
            if policy == OnQuestion::Fail {
                let question_id = request.question_id;
                session.emit(Event::QuestionCancelled { question_id });
            } else {
                session.question = Some(Pending {
                    request,
                    reply: Reply::Turn(sender),
                });
            }
        });
        receiver.await.ok()
    }

    fn skill_text(&self, name: &str, file: Option<&str>) -> Result<String, String> {
        self.project
            .skills
            .activate_in(
                name,
                file,
                *self
                    .project
                    .skills_language
                    .get()
                    .unwrap_or(&self.project.language)
                    == Language::PtBr,
                |path| lock(&self.project.permissions).restricts_reading(path),
            )
            .map_err(|error| error.to_string())
    }
}

/// Returns the usage and whether the answer was cut short.
/// What a side request about an idle session needs.
pub(crate) struct Snapshot {
    pub messages: Vec<Message>,
    pub tools: Vec<ToolDefinition>,
    pub language: Language,
    /// The last thing the user typed, without what was attached to it.
    pub typed: String,
}

impl Core {
    /// What the next request of an idle session would begin with.
    pub(crate) fn snapshot(&self, id: &SessionId) -> Result<Option<Snapshot>, CoreError> {
        let project = self.project_of(id)?;
        let tools = project.tools();
        let sessions = self.inner.sessions();
        let session = sessions.open.get(id).ok_or(CoreError::UnknownSession)?;
        Ok(session.idle().then(|| Snapshot {
            messages: session.history.clone(),
            tools,
            language: project.language,
            typed: session
                .marks
                .last()
                .map(|mark| mark.text.clone())
                .unwrap_or_default(),
        }))
    }
}

pub(crate) async fn run(guard: &TurnGuard, project: &Project) -> crate::Outcome {
    let host = SessionHost {
        guard,
        project,
        logged: Mutex::default(),
    };
    let tools = project.tools();
    let outcome = yai_agent::run_turn(
        guard.inner.backend.as_ref(),
        &project.workspace,
        tools,
        &host,
        Limits {
            think_every_step: std::env::var("YAI_THINKING").is_ok_and(|v| v == "all"),
            ..Limits::default()
        },
    )
    .await
    .map_err(|error| (error.code(), error.to_string()))?;
    let Some(schema) = &project.output_schema else {
        return Ok((outcome.usage, outcome.truncated));
    };
    structured(guard, &host, schema, outcome)
        .await
        .map_err(|message| ("model_error", message))
}

/// A second request, without tools, that only puts the answer in the schema's
/// shape. The session changes only when it succeeds, so a failure or an
/// interrupt leaves the answer as it was.
async fn structured(
    guard: &TurnGuard,
    host: &SessionHost<'_>,
    schema: &Value,
    outcome: yai_agent::Outcome,
) -> Result<(Usage, bool), String> {
    let message = |role, content: String| Message {
        role,
        content,
        tool_calls: Vec::new(),
        tool_call_id: None,
        attachments: Vec::new(),
    };
    let mut messages = host.messages();
    messages.push(message(Role::Assistant, outcome.text));
    messages.push(message(
        Role::User,
        "Give that answer again as JSON following the required schema, and nothing else.".into(),
    ));
    let request = ChatRequest {
        messages,
        response_schema: Some(schema.clone()),
        ..ChatRequest::default()
    };
    let (mut usage, mut truncated) = (outcome.usage, outcome.truncated);
    guard.inner.touch_slot(&guard.id);
    let Ok(mut stream) = guard.inner.backend.chat(request).await else {
        return Ok((usage, truncated));
    };
    // Kept, not shown: the caller reads it from the result.
    let mut json = String::new();
    while let Some(chunk) = stream.next().await {
        match chunk {
            Ok(ChatChunk::Token(text)) => json.push_str(&text),
            Ok(ChatChunk::Done {
                finish,
                usage: used,
            }) => {
                truncated = finish == FinishReason::Length;
                usage += used;
                host.while_running(|session| session.partial = std::mem::take(&mut json));
            }
            Ok(
                ChatChunk::Reasoning(_) | ChatChunk::ToolCall(_) | ChatChunk::ToolCallDelta { .. },
            ) => {}
            Err(_) => break,
        }
    }
    Ok((usage, truncated))
}

/// Commands are isolated in every mode but full access (`10` §4).
/// `YAI_SANDBOX=0` turns it off, for tools that cannot run inside one.
fn isolate(mode: PermissionMode) -> bool {
    mode != PermissionMode::FullAccess && std::env::var("YAI_SANDBOX").as_deref() != Ok("0")
}

/// A turn inside a turn: its own context and fewer tools, under the same rules,
/// approvals and audit log.
mod subagent {
    use super::{Agent, Permission, SessionHost};
    use super::{Decision, Event, Host, Language, Message, Mutex, PermissionRule, PoisonError};
    use super::{PermissionMode, Role, ToolCall, ToolCallId, async_trait, lock};
    use yai_agent::Limits;

    /// What an agent that names no tools gets.
    const READ_ONLY: [&str; 5] = ["read_file", "list_dir", "glob", "grep", "search"];
    const STEPS: usize = 15;
    /// Most of the answer given back.
    const ANSWER: usize = 8_000;

    struct SubHost<'a, 'b> {
        parent: &'a SessionHost<'b>,
        agent: Option<&'a Agent>,
        allowed: Vec<String>,
        messages: Mutex<Vec<Message>>,
    }

    /// Its calls have ids of their own, apart from the main agent's.
    fn marked_id(id: &ToolCallId) -> ToolCallId {
        ToolCallId(format!("sub-{}", id.0))
    }

    fn marked(call: &ToolCall) -> ToolCall {
        ToolCall {
            id: marked_id(&call.id),
            ..call.clone()
        }
    }

    impl SubHost<'_, '_> {
        fn asks_for(&self, tool: &str) -> Option<Permission> {
            self.agent.and_then(|agent| agent.permission(tool))
        }
    }

    #[async_trait]
    impl Host for SubHost<'_, '_> {
        fn messages(&self) -> Vec<Message> {
            self.messages
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone()
        }

        fn push(&self, message: Message) {
            self.messages
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(message);
        }

        fn emit(&self, event: Event) {
            // What it does is shown as the main agent's is, marked as its own;
            // its words and its thinking stay with it.
            match event {
                Event::ToolCall { call } => self.parent.emit(Event::ToolCall {
                    call: marked(&call),
                }),
                Event::PermissionDenied { call } => self.parent.emit(Event::PermissionDenied {
                    call: marked(&call),
                }),
                Event::ToolResult { mut result } => {
                    result.call_id = marked_id(&result.call_id);
                    self.parent.emit(Event::ToolResult { result });
                }
                _ => {}
            }
        }

        fn decide(&self, call: &ToolCall) -> PermissionRule {
            let call = &marked(call);
            let own = self.asks_for(&call.name);
            let listed = self.allowed.contains(&call.name)
                || call.name.starts_with("mcp__")
                    && self
                        .agent
                        .and_then(|a| a.tools.as_ref())
                        .is_some_and(|tools| tools.contains(&call.name));
            if !listed || own == Some(Permission::Deny) {
                self.parent.log(call, false, "not a tool of this agent");
                return PermissionRule::Deny;
            }
            let project = self.parent.project;
            let (mut decision, rule) =
                lock(&project.permissions).judge(project.mode(), &call.name, &call.arguments);
            if own == Some(Permission::Ask) && decision == PermissionRule::Allow {
                decision = match project.mode() {
                    PermissionMode::DontAsk => PermissionRule::Deny,
                    _ => PermissionRule::Ask,
                };
            }
            if decision != PermissionRule::Ask {
                self.parent
                    .log(call, decision == PermissionRule::Allow, &rule);
            }
            decision
        }

        async fn approve(&self, call: &ToolCall) -> Decision {
            let who = match self.agent {
                Some(agent) => format!("subagent {}, ", agent.name),
                None => "subagent, ".to_owned(),
            };
            // A rule would not stop this agent from asking again.
            let rememberable = self.asks_for(&call.name) != Some(Permission::Ask);
            self.parent
                .approve_as(&marked(call), &who, rememberable)
                .await
        }

        fn skill(&self, name: &str, file: Option<&str>) -> Result<String, String> {
            self.parent.skill(name, file)
        }

        async fn gate(
            &self,
            call: &ToolCall,
            permission: PermissionRule,
        ) -> Result<PermissionRule, String> {
            self.parent.gate(&marked(call), permission).await
        }

        async fn after(&self, call: &ToolCall, result: &str) -> Option<String> {
            self.parent.after(call, result).await
        }

        fn is_external(&self, name: &str) -> bool {
            self.parent.is_external(name)
        }

        async fn external(&self, call: &ToolCall) -> Result<String, String> {
            self.parent.external(call).await
        }

        fn interrupted(&self) -> bool {
            self.parent.interrupted()
        }
    }

    pub(super) async fn run(
        parent: &SessionHost<'_>,
        name: Option<&str>,
        prompt: &str,
    ) -> Result<String, String> {
        let project = parent.project;
        let agent = match name {
            None => None,
            Some(name) => Some(project.agents.get(name).ok_or_else(|| {
                format!(
                    "there is no agent `{name}`; there are: {}",
                    project.agents.names().join(", ")
                )
            })?),
        };
        let wanted: Vec<&str> = agent
            .and_then(|a| a.tools.as_ref())
            .map_or(READ_ONLY.to_vec(), |tools| {
                tools.iter().map(String::as_str).collect()
            });
        let uses_mcp = wanted.iter().any(|name| name.starts_with("mcp__"));
        let tools: Vec<_> = project
            .tools()
            .into_iter()
            .filter(|tool| {
                !matches!(tool.name.as_str(), "task" | "ask_user")
                    && (wanted.contains(&tool.name.as_str())
                        || uses_mcp && matches!(tool.name.as_str(), "tool_search" | "mcp_call"))
            })
            .collect();
        let language = yai_context::detect_language(prompt, project.language);
        let role = match agent {
            Some(agent) => agent.prompt_in(language == Language::PtBr).to_owned(),
            None => match language {
                Language::PtBr => "Você é um subagente: faça só o que foi pedido e responda com um resumo curto, citando arquivos e linhas.".into(),
                Language::En => "You are a subagent: do only what was asked and answer with a short summary, naming files and lines.".into(),
            },
        };
        let message = |role, content| Message {
            role,
            content,
            tool_calls: Vec::new(),
            tool_call_id: None,
            attachments: Vec::new(),
        };
        let host = SubHost {
            parent,
            agent,
            allowed: tools.iter().map(|tool| tool.name.clone()).collect(),
            messages: Mutex::new(vec![
                message(
                    Role::System,
                    format!(
                        "{}\n\n{role}",
                        yai_context::system_prompt(&project.root, language)
                    ),
                ),
                message(Role::User, prompt.to_owned()),
            ]),
        };
        let limits = Limits {
            max_steps: STEPS,
            ..Limits::default()
        };
        let outcome = yai_agent::run_turn(
            parent.guard.inner.backend.as_ref(),
            &project.workspace,
            tools,
            &host,
            limits,
        )
        .await
        .map_err(|error| error.to_string())?;
        let mut answer = outcome.text;
        let mut cut = outcome.truncated;
        if let Some((end, _)) = answer.char_indices().nth(ANSWER) {
            answer.truncate(end);
            cut = true;
        }
        if cut {
            answer.push_str("\n[cut]");
        }
        Ok(answer)
    }
}
