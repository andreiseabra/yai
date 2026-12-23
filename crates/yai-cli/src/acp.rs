//! `yai acp`: the agent side of the Agent Client Protocol, for editors
//! (`docs/plano/12-cli.md` §6). The policy of `10-permissoes.md` stays in the
//! core; the editor only shows the questions.

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use agent_client_protocol::schema::ProtocolVersion;
use agent_client_protocol::v1::ConnectionTo;
use agent_client_protocol::v1::schema::{
    AgentCapabilities, CancelNotification, ContentBlock, ContentChunk, CreateElicitationRequest,
    CurrentModeUpdate, Diff, ElicitationAction, ElicitationFormMode, ElicitationSessionScope,
    EmbeddedResourceResource, Implementation, InitializeRequest, InitializeResponse,
    NewSessionRequest, NewSessionResponse, PermissionOption, PermissionOptionKind, Plan, PlanEntry,
    PlanEntryPriority, PlanEntryStatus, PromptCapabilities, PromptRequest, PromptResponse,
    RequestPermissionOutcome, RequestPermissionRequest, SessionMode, SessionModeState,
    SessionNotification, SessionUpdate, SetSessionModeRequest, SetSessionModeResponse, StopReason,
    TextContent, ToolCall, ToolCallContent, ToolCallLocation, ToolCallStatus, ToolCallUpdate,
    ToolCallUpdateFields, ToolKind,
};
use agent_client_protocol::{Agent, Client, ConnectTo, Error};
use futures_util::StreamExt;
use futures_util::stream::BoxStream;
use yai_core::config::Config;
use yai_core::{Attachment, Core, CoreClient, CoreError, Existing, InProcess};
use yai_protocol::{
    Decision, Event, Language, OnQuestion, PermissionMode, Question, QuestionId, QuestionRequest,
    SessionId, SessionOpts, UserInput,
};

use crate::acp_questions as questions;
use crate::tui::app::mode_name;
use crate::tui::markdown::visible;
use crate::tui::tools;

/// How sessions are opened: the user's folder and the command line.
pub struct Settings {
    pub home: Option<PathBuf>,
    pub flags: Config,
    pub language: Language,
}

/// Whether the folder or one above it is a git repository.
pub fn under_git(folder: &Path) -> bool {
    folder
        .ancestors()
        .any(|folder| folder.join(".git").exists())
}

struct Server {
    client: InProcess,
    settings: Settings,
    sessions: Mutex<HashMap<String, Open>>,
    /// The protocol wants call ids unique in a session; models repeat theirs.
    calls: AtomicU64,
    /// Whether the editor draws forms.
    forms: AtomicBool,
    /// Turns waiting for the answer to come as the next prompt.
    parked: Mutex<HashMap<String, Parked>>,
    /// Sessions the editor cancelled since their last prompt arrived.
    cancelled: Mutex<HashSet<String>>,
}

/// A turn that asked in the chat.
struct Parked {
    question: QuestionId,
    questions: Vec<Question>,
    events: BoxStream<'static, Event>,
    calls: HashMap<String, String>,
}

#[derive(Clone)]
struct Open {
    root: PathBuf,
    mode: PermissionMode,
}

fn invalid(message: impl ToString) -> Error {
    Error::invalid_params().data(message.to_string())
}

fn internal(error: CoreError) -> Error {
    Error::internal_error().data(error.to_string())
}

const MODES: [(&str, PermissionMode); 6] = [
    ("manual", PermissionMode::Manual),
    ("acceptEdits", PermissionMode::AcceptEdits),
    ("plan", PermissionMode::Plan),
    ("auto", PermissionMode::Auto),
    ("dontAsk", PermissionMode::DontAsk),
    ("fullAccess", PermissionMode::FullAccess),
];

/// The modes an editor may switch to; the others only come from the settings.
const OFFERED: usize = 3;

fn mode_id(mode: PermissionMode) -> &'static str {
    MODES
        .iter()
        .find(|(_, m)| *m == mode)
        .map_or("manual", |(id, _)| id)
}

impl Server {
    fn open(&self, id: &str) -> Result<Open, Error> {
        self.sessions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(id)
            .cloned()
            .ok_or_else(|| invalid("unknown session"))
    }

    fn remember(&self, id: String, open: Open) {
        self.sessions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id, open);
    }

    async fn new_session(&self, request: NewSessionRequest) -> Result<NewSessionResponse, Error> {
        let root = request.cwd;
        if !root.is_absolute() {
            return Err(invalid("cwd must be an absolute path"));
        }
        // Read for each folder: a project's file may only make things stricter.
        let env = |name: &str| std::env::var(name).ok();
        let config = Config::load(
            self.settings.home.as_deref(),
            &root,
            env,
            self.settings.flags.clone(),
        )
        .map_err(invalid)?;
        let mode = config.permission_mode.unwrap_or(match under_git(&root) {
            true => PermissionMode::Manual,
            // Nothing there to undo with: start read-only.
            false => PermissionMode::Plan,
        });
        let workspace = root
            .to_str()
            .ok_or_else(|| invalid("cwd is not valid UTF-8"))?;
        let opts = SessionOpts {
            workspace: workspace.to_owned(),
            mode,
            language: config.language.unwrap_or(self.settings.language),
            on_question: OnQuestion::Ask,
            allow: Vec::new(),
            deny: Vec::new(),
            output_schema: None,
        };
        let language = opts.language;
        let id = self.client.start_session(opts).await.map_err(internal)?.0;
        self.remember(id.clone(), Open { root, mode });
        let offered = MODES
            .iter()
            .enumerate()
            .filter(|(i, (_, m))| *i < OFFERED || *m == mode)
            .map(|(_, (id, m))| SessionMode::new(*id, mode_name(*m, language)))
            .collect();
        Ok(NewSessionResponse::new(id).modes(SessionModeState::new(mode_id(mode), offered)))
    }

    async fn set_mode(&self, request: SetSessionModeRequest) -> Result<(), Error> {
        let id = request.session_id.to_string();
        let mut open = self.open(&id)?;
        let mode = MODES
            .iter()
            .take(OFFERED)
            .find(|(name, _)| *name == &*request.mode_id.0)
            .map(|(_, mode)| *mode)
            .ok_or_else(|| invalid("this mode cannot be chosen here"))?;
        self.client
            .set_mode(SessionId(id.clone()), mode)
            .await
            .map_err(internal)?;
        open.mode = mode;
        self.remember(id, open);
        Ok(())
    }

    fn parked(&self) -> std::sync::MutexGuard<'_, HashMap<String, Parked>> {
        self.parked.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn cancelled(&self) -> std::sync::MutexGuard<'_, HashSet<String>> {
        self.cancelled
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// One turn: the core's events become session updates until it ends.
    async fn prompt(
        &self,
        request: PromptRequest,
        editor: &ConnectionTo<Client>,
    ) -> Result<PromptResponse, Error> {
        let acp_id = request.session_id.clone();
        let open = self.open(&acp_id.to_string())?;
        let id = SessionId(acp_id.to_string());
        let (text, attached) = parts(&request.prompt, &open.root);
        // The answer to a question asked in the chat resumes its turn.
        let waiting = self.parked().remove(&id.0);
        let resumed = match waiting {
            // A file cannot go inside an answer: the question is dropped and
            // this is a new message.
            Some(_) if !attached.is_empty() => {
                self.client.interrupt(id.clone()).await.map_err(internal)?;
                None
            }
            Some(waiting) => {
                let answers = questions::from_text(&waiting.questions, &text);
                let given = answer(
                    &self.client,
                    id.clone(),
                    waiting.question,
                    &waiting.questions,
                    answers,
                )
                .await;
                match given {
                    Ok(()) => Some((waiting.events, waiting.calls)),
                    // Interrupted meanwhile: this is just a new message.
                    Err(CoreError::NoSuchQuestion) => None,
                    Err(error) => return Err(internal(error)),
                }
            }
            None => None,
        };
        // Calls are the core's id to the one the editor knows.
        let (mut events, mut calls) = match resumed {
            Some(resumed) => resumed,
            None => {
                let events = self.client.events(id.clone());
                // A cancel may arrive before the turn exists to be interrupted.
                if self.cancelled().contains(&id.0) {
                    return Ok(PromptResponse::new(StopReason::Cancelled));
                }
                // An unknown session is reported by the send.
                let _ = self.client.0.connect_mcp(&id).await;
                self.client
                    .0
                    .send_attached(id.clone(), UserInput { text }, &attached)
                    .map_err(internal)?;
                if self.cancelled().contains(&id.0) {
                    self.client.interrupt(id.clone()).await.map_err(internal)?;
                }
                (events, HashMap::new())
            }
        };
        let update = |update: SessionUpdate| {
            editor.send_notification(SessionNotification::new(acp_id.clone(), update))
        };
        let chunk = |text: String| ContentChunk::new(ContentBlock::Text(TextContent::new(text)));
        while let Some(event) = events.next().await {
            match event {
                Event::Token { text } => update(SessionUpdate::AgentMessageChunk(chunk(text)))?,
                Event::Reasoning { text } => update(SessionUpdate::AgentThoughtChunk(chunk(text)))?,
                Event::ToolCall { call } => {
                    if let Some(tasks) = (call.name == "todo_write")
                        .then(|| tools::tasks(&call))
                        .flatten()
                    {
                        let entries = tasks
                            .into_iter()
                            .map(|task| {
                                let status = match (task.done, task.doing) {
                                    (true, _) => PlanEntryStatus::Completed,
                                    (_, true) => PlanEntryStatus::InProgress,
                                    _ => PlanEntryStatus::Pending,
                                };
                                PlanEntry::new(task.text, PlanEntryPriority::Medium, status)
                            })
                            .collect();
                        update(SessionUpdate::Plan(Plan::new(entries)))?;
                        continue;
                    }
                    let number = self.calls.fetch_add(1, Ordering::Relaxed);
                    let known = format!("call-{number}");
                    calls.insert(call.id.0.clone(), known.clone());
                    let title = visible(&tools::summary(&call, self.settings.language));
                    let path = call.arguments.get("path").and_then(|p| p.as_str());
                    let locations = path
                        .and_then(|path| inside(&open.root, path))
                        .map(ToolCallLocation::new)
                        .into_iter()
                        .collect::<Vec<_>>();
                    update(SessionUpdate::ToolCall(
                        ToolCall::new(known, title)
                            .kind(kind(&call.name))
                            .status(ToolCallStatus::InProgress)
                            .content(edit_diff(&call, &open.root))
                            .locations(locations)
                            .raw_input(call.arguments.clone()),
                    ))?;
                }
                Event::ToolResult { result } => {
                    let Some(known) = calls.get(&result.call_id.0) else {
                        continue;
                    };
                    let mut fields = ToolCallUpdateFields::new().status(if result.is_error {
                        ToolCallStatus::Failed
                    } else {
                        ToolCallStatus::Completed
                    });
                    // What was changed, when there is a change; else the output.
                    let shown = match result.diff {
                        Some(diff) if !result.is_error => diff,
                        _ => result.content,
                    };
                    fields = fields.content(vec![fenced(&shown)]);
                    update(SessionUpdate::ToolCallUpdate(ToolCallUpdate::new(
                        known.clone(),
                        fields,
                    )))?;
                }
                Event::ApprovalNeeded { request } => {
                    let known = calls
                        .get(&request.call.id.0)
                        .cloned()
                        .unwrap_or_else(|| request.call.id.0.clone());
                    self.ask(editor, &acp_id.to_string(), known, request, &open.root)?;
                }
                Event::QuestionRequested { request } => {
                    if self.forms.load(Ordering::Relaxed) {
                        self.ask_form(editor, &id, request)?;
                        continue;
                    }
                    // Cancelled already: the end of the turn is on its way.
                    if self.cancelled().contains(&id.0) {
                        continue;
                    }
                    let asked = questions::as_text(&request.questions, self.settings.language);
                    update(SessionUpdate::AgentMessageChunk(chunk(asked)))?;
                    let waiting = Parked {
                        question: request.question_id,
                        questions: request.questions,
                        events,
                        calls,
                    };
                    self.parked().insert(id.0.clone(), waiting);
                    // A cancel that came while parking finds nothing later.
                    if self.cancelled().contains(&id.0) && self.parked().remove(&id.0).is_some() {
                        return Ok(PromptResponse::new(StopReason::Cancelled));
                    }
                    return Ok(PromptResponse::new(StopReason::EndTurn));
                }
                Event::Result {
                    truncated: true, ..
                } => return Ok(PromptResponse::new(StopReason::MaxTokens)),
                Event::Result { .. } => return Ok(PromptResponse::new(StopReason::EndTurn)),
                Event::Interrupted => return Ok(PromptResponse::new(StopReason::Cancelled)),
                Event::Error { message, .. } => return Err(Error::internal_error().data(message)),
                _ => {}
            }
        }
        Err(Error::internal_error().data("the turn ended early"))
    }

    /// The editor's own form, on the side for the same reason as permissions.
    fn ask_form(
        &self,
        editor: &ConnectionTo<Client>,
        id: &SessionId,
        request: QuestionRequest,
    ) -> Result<(), Error> {
        let language = self.settings.language;
        let scope = ElicitationSessionScope::new(id.0.clone());
        let form = ElicitationFormMode::new(scope, questions::form(&request.questions, language));
        // Who asks has to be clear.
        let message = match language {
            Language::PtBr => "A Yai precisa de uma resposta sua.",
            Language::En => "Yai needs an answer from you.",
        };
        let sent = editor.send_request(CreateElicitationRequest::new(form, message));
        let core = self.client.0.clone();
        let id = id.clone();
        editor.spawn(async move {
            let answers = match sent.block_task().await.map(|r| r.action) {
                Ok(ElicitationAction::Accept(accepted)) => {
                    let content = accepted.content.unwrap_or_default();
                    questions::from_form(&request.questions, &content)
                }
                // Declined, closed or failed: nothing was said.
                _ => questions::all_skipped(&request.questions),
            };
            // Gone if a cancel got there first.
            let _ = answer(
                &InProcess(core),
                id,
                request.question_id,
                &request.questions,
                answers,
            )
            .await;
            Ok(())
        })
    }

    /// Asks the editor, on the side: the turn's events keep being read, so a
    /// cancel is seen even while the question is open.
    fn ask(
        &self,
        editor: &ConnectionTo<Client>,
        session: &str,
        known: String,
        request: yai_protocol::ApprovalRequest,
        root: &Path,
    ) -> Result<(), Error> {
        let language = self.settings.language;
        let (yes, no) = match language {
            Language::PtBr => ("Sim", "Não"),
            Language::En => ("Yes", "No"),
        };
        let mut options = vec![PermissionOption::new(
            "once",
            yes,
            PermissionOptionKind::AllowOnce,
        )];
        // A rule that cannot be shown exactly is not offered.
        let pattern = request
            .allow_always_pattern
            .filter(|p| visible(p) == *p && p.chars().count() <= 200);
        if let Some(pattern) = &pattern {
            let label = match language {
                Language::PtBr => "Sim, e não perguntar de novo",
                Language::En => "Yes, and don't ask again",
            };
            options.push(PermissionOption::new(
                "always",
                format!("{label}: {pattern}"),
                PermissionOptionKind::AllowAlways,
            ));
        }
        options.push(PermissionOption::new(
            "no",
            no,
            PermissionOptionKind::RejectOnce,
        ));
        // In full, with nothing invisible: this is what gets approved.
        let id = SessionId(session.to_owned());
        let mut shown = tools::preview(&request.call).join("\n");
        let mut diffs = edit_diff(&request.call, root);
        // Not run yet: what is there now is what would be overwritten.
        let text = |key: &str| request.call.arguments.get(key).and_then(|v| v.as_str());
        if request.call.name == "write_file"
            && let (Some(path), Some(new)) = (text("path"), text("content"))
            && let Some(file) = inside(root, path)
        {
            match self.client.0.existing(&id, path) {
                Ok(Existing::Absent) => diffs.push(Diff::new(file, new).into()),
                Ok(Existing::Text(old)) => diffs.push(Diff::new(file, new).old_text(old).into()),
                Ok(Existing::Hidden) | Err(_) => shown.push_str(match language {
                    Language::PtBr => "\n(substitui um arquivo existente, não mostrado)",
                    Language::En => "\n(replaces an existing file, not shown)",
                }),
            }
        }
        let mut blocks = vec![fenced(&shown)];
        blocks.extend(diffs);
        let fields = ToolCallUpdateFields::new()
            .title(visible(&tools::summary(&request.call, language)))
            .kind(kind(&request.call.name))
            .status(ToolCallStatus::Pending)
            .content(blocks)
            .raw_input(request.call.arguments.clone());
        let question = editor.send_request(RequestPermissionRequest::new(
            session.to_owned(),
            ToolCallUpdate::new(known, fields),
            options,
        ));
        let core = self.client.0.clone();
        let approval = request.id;
        editor.spawn(async move {
            let chosen = match question.block_task().await.map(|r| r.outcome) {
                Ok(RequestPermissionOutcome::Selected(selected)) => selected.option_id.to_string(),
                // Cancelled, or an editor that could not ask: not allowed.
                _ => String::new(),
            };
            let decision = match (chosen.as_str(), pattern) {
                ("once", _) => Decision::AllowOnce,
                ("always", Some(pattern)) => Decision::AllowAlways { pattern },
                _ => Decision::Deny { instruction: None },
            };
            // Gone if a cancel got there first.
            let _ = InProcess(core)
                .respond_approval(id, approval, decision)
                .await;
            Ok(())
        })
    }
}

/// Answers the core; a refused answer would leave the turn waiting for ever, so
/// it counts as skipped.
async fn answer(
    client: &InProcess,
    id: SessionId,
    question: QuestionId,
    asked: &[Question],
    answers: questions::Answers,
) -> Result<(), CoreError> {
    match client
        .respond_question(id.clone(), question.clone(), answers)
        .await
    {
        Err(CoreError::InvalidAnswer(_)) => {
            let skipped = questions::all_skipped(asked);
            client.respond_question(id, question, skipped).await
        }
        other => other,
    }
}

fn kind(tool: &str) -> ToolKind {
    match tool {
        "read_file" => ToolKind::Read,
        "edit_file" | "write_file" => ToolKind::Edit,
        "run_command" => ToolKind::Execute,
        "grep" | "glob" | "list_dir" | "search" => ToolKind::Search,
        _ => ToolKind::Other,
    }
}

/// `path` of a tool call as a file of the workspace, never outside it.
fn inside(root: &Path, path: &str) -> Option<PathBuf> {
    let path = Path::new(path);
    let plain = path
        .components()
        .all(|c| matches!(c, Component::Normal(_) | Component::CurDir));
    plain.then(|| root.join(path))
}

/// `text` as a code block that nothing inside can close: the editor draws
/// markdown, and what is approved must be seen as it is.
fn fenced(text: &str) -> ToolCallContent {
    let longest = text
        .split(|c| c != '`')
        .map(str::len)
        .max()
        .unwrap_or_default();
    let fence = "`".repeat((longest + 1).max(3));
    ToolCallContent::from(ContentBlock::Text(TextContent::new(format!(
        "{fence}\n{text}\n{fence}"
    ))))
}

/// An edit is a diff of what the call itself says.
fn edit_diff(call: &yai_protocol::ToolCall, root: &Path) -> Vec<ToolCallContent> {
    let text = |key: &str| call.arguments.get(key).and_then(|v| v.as_str());
    let diff = match (
        call.name.as_str(),
        text("path").and_then(|p| inside(root, p)),
        text("new_string"),
    ) {
        ("edit_file", Some(path), Some(new)) => {
            Some(Diff::new(path, new).old_text(text("old_string").map(str::to_owned)))
        }
        _ => None,
    };
    diff.map(ToolCallContent::from).into_iter().collect()
}

/// A decoded `file://` address.
fn path_of(uri: &str) -> Option<PathBuf> {
    let encoded = uri.strip_prefix("file://")?.as_bytes();
    let mut bytes = Vec::with_capacity(encoded.len());
    let mut rest = encoded;
    while let [first, tail @ ..] = rest {
        let hex = tail.get(..2).and_then(|h| std::str::from_utf8(h).ok());
        match hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
            Some(byte) if *first == b'%' => {
                bytes.push(byte);
                rest = &tail[2..];
            }
            _ => {
                bytes.push(*first);
                rest = tail;
            }
        }
    }
    String::from_utf8(bytes).ok().map(PathBuf::from)
}

/// What was typed, and apart from it what the editor attached: only the first
/// is searched for mentions.
fn parts(blocks: &[ContentBlock], root: &Path) -> (String, Vec<Attachment>) {
    let mut text = String::new();
    let mut attached = Vec::new();
    for block in blocks {
        match block {
            ContentBlock::Text(part) => text.push_str(&part.text),
            ContentBlock::ResourceLink(link) => {
                let file = path_of(&link.uri);
                let relative = file
                    .as_deref()
                    .and_then(|file| file.strip_prefix(root).ok())
                    .and_then(Path::to_str);
                match relative {
                    Some(relative) => {
                        text.push_str(&format!(" {relative} "));
                        attached.push(Attachment::File(relative.to_owned()));
                    }
                    None => text.push_str(&link.name),
                }
            }
            ContentBlock::Resource(resource) => {
                if let EmbeddedResourceResource::TextResourceContents(file) = &resource.resource {
                    attached.push(Attachment::Text {
                        name: file.uri.clone(),
                        body: file.text.clone(),
                    });
                }
            }
            _ => {}
        }
    }
    (text, attached)
}

/// Serves the editor on standard input and output until it leaves.
pub async fn serve(core: Core, settings: Settings) -> Result<(), Error> {
    let saved = core.clone();
    let connection = agent(core, settings).connect_to(agent_client_protocol::Stdio::new());
    // An editor may stop us instead of closing the connection.
    let served = tokio::select! {
        served = connection => served,
        () = crate::signals::terminated() => Ok(()),
    };
    saved.save_cache().await;
    served
}

/// The agent, ready to be connected to an editor.
pub fn agent(core: Core, settings: Settings) -> impl ConnectTo<Client> {
    let server = Arc::new(Server {
        client: InProcess(core),
        settings,
        sessions: Mutex::default(),
        calls: AtomicU64::new(0),
        cancelled: Mutex::default(),
        forms: AtomicBool::new(false),
        parked: Mutex::default(),
    });
    let (greeting, opening, asking, changing, stopping) = (
        server.clone(),
        server.clone(),
        server.clone(),
        server.clone(),
        server,
    );
    Agent
        .v1()
        .name("yai")
        .on_receive_request(
            async move |request: InitializeRequest, responder, _editor| {
                // Only what the editor says it can do is ever asked of it.
                let elicitation = request.client_capabilities.elicitation;
                let forms = elicitation.is_some_and(|e| e.form.is_some());
                greeting.forms.store(forms, Ordering::Relaxed);
                let capabilities = AgentCapabilities::new()
                    .prompt_capabilities(PromptCapabilities::new().embedded_context(true));
                responder.respond(
                    InitializeResponse::new(ProtocolVersion::V1)
                        .agent_capabilities(capabilities)
                        .agent_info(Implementation::new("yai", env!("CARGO_PKG_VERSION"))),
                )
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: NewSessionRequest, responder, _editor| {
                responder.respond_with_result(opening.new_session(request).await)
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: PromptRequest, responder, editor: ConnectionTo<Client>| {
                let server = asking.clone();
                // In the order the editor wrote: a later cancel is for this one.
                server.cancelled().remove(&request.session_id.to_string());
                // Off the dispatch loop, which has to go on reading the editor.
                let connection = editor.clone();
                editor.spawn(async move {
                    responder.respond_with_result(server.prompt(request, &connection).await)
                })
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: SetSessionModeRequest, responder, editor: ConnectionTo<Client>| {
                let session = request.session_id.clone();
                let mode = request.mode_id.clone();
                let result = changing.set_mode(request).await;
                if result.is_ok() {
                    editor.send_notification(SessionNotification::new(
                        session,
                        SessionUpdate::CurrentModeUpdate(CurrentModeUpdate::new(mode)),
                    ))?;
                }
                responder.respond_with_result(result.map(|()| SetSessionModeResponse::new()))
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_notification(
            async move |cancel: CancelNotification, _editor| {
                let id = SessionId(cancel.session_id.to_string());
                stopping.cancelled().insert(id.0.clone());
                stopping.parked().remove(&id.0);
                // A session that is not there has nothing to stop.
                let _ = stopping.client.interrupt(id).await;
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_without_git_is_told_apart() {
        let root = std::env::temp_dir().join(format!("yai-git-{}", std::process::id()));
        std::fs::create_dir_all(root.join("sub")).expect("dir");
        assert!(!under_git(&root.join("sub")));
        std::fs::create_dir_all(root.join(".git")).expect("dir");
        assert!(under_git(&root.join("sub")));
        let _ = std::fs::remove_dir_all(root);
    }
}
