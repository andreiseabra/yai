//! What the user types besides messages (`docs/plano/12-cli.md` §4.2): files
//! mentioned with `@`, shell commands, project memory and going back.

use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::json;
use yai_protocol::{Language, PastTurn, SessionId, ToolCall, ToolCallId, ToolResult};

use crate::{Core, CoreError, Inner, Session, agent};

/// Enough for any project a person picks files from by name.
const MAX_FILES: usize = 20_000;
const MAX_MENTIONS: usize = 10;
const MAX_MEMORY: u64 = 64 * 1024;
const MEMORY: &str = "YAI.md";

/// What goes with a message without being typed: it is never searched for
/// mentions, so it cannot ask for more files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Attachment {
    /// A file of the workspace, read under the session's rules.
    File(String),
    /// Text the interface already has, such as an unsaved buffer.
    Text { name: String, body: String },
    /// A file the user attached, from anywhere on the computer: its name and
    /// text.
    Upload { name: String, body: String },
}

/// What a file holds before a change, to show the change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Existing {
    Absent,
    Text(String),
    /// There, but not to be shown: denied, too large or not text.
    Hidden,
}

/// Where the conversation and the files were when a message was sent.
pub(crate) struct Mark {
    pub(crate) at: usize,
    pub(crate) text: String,
    pub(crate) checkpoint: u64,
}

/// A command dropped before it ended is stopped, and the model still hears
/// that it ran in part.
struct StopOnDrop {
    stop: Arc<AtomicBool>,
    core: Arc<Inner>,
    id: SessionId,
    command: Option<String>,
}

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(command) = self.command.take() {
            let note = format!(
                "The user ran `{command}` themselves and interrupted it; it may have run partly."
            );
            let _ = self.core.with(&self.id, |session| session.notes.push(note));
        }
    }
}

/// The paths after an `@` that starts a word.
pub(crate) fn mentions(text: &str) -> Vec<&str> {
    let mut found: Vec<&str> = Vec::new();
    for word in text.split_whitespace() {
        if let Some(path) = word.strip_prefix('@') {
            let path = path.trim_end_matches([',', ';', ':', '!', '?', ')', '.']);
            if !path.is_empty() && !found.contains(&path) {
                found.push(path);
            }
        }
    }
    found.truncate(MAX_MENTIONS);
    found
}

/// The block of the attached files, empty without any.
pub(crate) fn uploaded(session: &Session, text: &str, attachments: &[Attachment]) -> String {
    let files: Vec<(String, &str)> = attachments
        .iter()
        .filter_map(|attachment| match attachment {
            Attachment::Upload { name, body } => {
                Some((crate::history::clean_name(name), body.as_str()))
            }
            _ => None,
        })
        .collect();
    let fallback = match &session.project {
        Some(project) => project.language(),
        None => Language::PtBr,
    };
    let language = yai_context::detect_language(text, fallback);
    crate::history::uploads(&files, language)
}

/// The text the model gets: what was typed, then what goes with it.
pub(crate) fn compose(session: &mut Session, text: &str, attachments: &[Attachment]) -> String {
    let mut sent = text.to_owned();
    // Right after what was typed, so that what is shown ends where they begin.
    sent.push_str(&uploaded(session, text, attachments));
    if let Some(project) = &session.project {
        let linked = attachments.iter().filter_map(|a| match a {
            Attachment::File(path) => Some(path.as_str()),
            Attachment::Text { .. } | Attachment::Upload { .. } => None,
        });
        for path in mentions(text).into_iter().chain(linked) {
            if !project.may_attach(path) {
                continue;
            }
            // The same confinement and size limits as the model's own reading.
            let read = yai_tools::run(project.workspace(), "read_file", &json!({"path": path}));
            if let Ok(content) = read {
                sent.push_str(&format!("\n\n<file path=\"{path}\">\n{content}\n</file>"));
            }
        }
    }
    for attachment in attachments {
        if let Attachment::Text { name, body } = attachment {
            let name = name
                .replace(['"', '<', '>'], " ")
                .replace(char::is_control, " ");
            sent.push_str(&format!("\n\n<file path=\"{name}\">\n{body}\n</file>"));
        }
    }
    // Kept until the turn produces something: a discarded one gives them back.
    session.sent_notes = std::mem::take(&mut session.notes);
    for note in &session.sent_notes {
        sent.push_str("\n\n");
        sent.push_str(note);
    }
    let checkpoint = session
        .project
        .as_ref()
        .and_then(|project| project.workspace().own_checkpoints().ok())
        .and_then(|all| all.last().map(|c| c.id))
        .unwrap_or(0);
    session.marks.retain(|mark| mark.at < session.history.len());
    session.marks.push(Mark {
        at: session.history.len(),
        text: text.to_owned(),
        checkpoint,
    });
    sent
}

impl Core {
    pub(crate) fn project_of(&self, id: &SessionId) -> Result<Arc<agent::Project>, CoreError> {
        self.inner
            .with(id, |session| session.project.clone())?
            .ok_or_else(|| CoreError::Project("this session has no project".into()))
    }

    /// The current content of a file, under the same rules as reading it.
    pub fn existing(&self, id: &SessionId, path: &str) -> Result<Existing, CoreError> {
        Ok(match self.project_of(id)?.workspace().peek(path) {
            None => Existing::Hidden,
            Some(None) => Existing::Absent,
            Some(Some(text)) => Existing::Text(text),
        })
    }

    /// The project's files, for the user to pick from.
    pub async fn files(&self, id: &SessionId) -> Result<Vec<String>, CoreError> {
        let project = self.project_of(id)?;
        tokio::task::spawn_blocking(move || project.workspace().files(MAX_FILES))
            .await
            .map_err(|error| CoreError::Project(error.to_string()))
    }

    /// A command the user typed: it runs as theirs, without asking, and the
    /// model hears of it with the next message. Dropping the future stops it.
    pub async fn shell(&self, id: &SessionId, command: String) -> Result<ToolResult, CoreError> {
        let project = self.project_of(id)?;
        let mut stop = StopOnDrop {
            stop: Arc::default(),
            core: self.inner.clone(),
            id: id.clone(),
            command: Some(command.clone()),
        };
        let workspace = project
            .workspace()
            .clone()
            .cancelled_by(stop.stop.clone())
            .unsandboxed();
        let call = ToolCall {
            id: ToolCallId("shell".into()),
            name: "run_command".into(),
            arguments: json!({"cmd": command}),
        };
        let arguments = call.arguments.clone();
        let outcome = tokio::task::spawn_blocking(move || {
            yai_tools::run(&workspace, "run_command", &arguments)
        })
        .await
        .map_err(|error| CoreError::Project(error.to_string()))?;
        stop.command = None;
        let is_error = outcome.is_err();
        let content = outcome.unwrap_or_else(|error| error.0);
        let note = format!(
            "The user ran this command themselves: {command}\n<output>\n{content}\n</output>"
        );
        self.inner.with(id, |session| session.notes.push(note))?;
        Ok(ToolResult {
            call_id: call.id,
            content,
            is_error,
            diff: None,
        })
    }

    /// The project's memory file, refused if it is a link: it could point
    /// anywhere.
    fn memory_file(&self, id: &SessionId) -> Result<PathBuf, CoreError> {
        let path = self.project_of(id)?.root().join(MEMORY);
        match fs::symlink_metadata(&path) {
            Ok(found) if !found.is_file() => Err(CoreError::Project(format!(
                "{MEMORY} is not a regular file"
            ))),
            Err(error) if error.kind() != ErrorKind::NotFound => Err(CoreError::Project(format!(
                "could not use {MEMORY}: {error}"
            ))),
            _ => Ok(path),
        }
    }

    /// The custom agents the session can hand work to.
    pub fn agents(&self, id: &SessionId) -> Result<String, CoreError> {
        Ok(self.project_of(id)?.agents())
    }

    /// Connects the session's MCP servers, once, before anything is sent.
    pub async fn connect_mcp(&self, id: &SessionId) -> Result<(), CoreError> {
        // A session without a project has no servers; the send says the rest.
        if let Ok(project) = self.project_of(id) {
            project.connect_mcp().await;
        }
        Ok(())
    }

    pub async fn mcp(&self, id: &SessionId) -> Result<String, CoreError> {
        Ok(self.project_of(id)?.connect_mcp().await.status())
    }

    /// What `YAI.md` holds; empty if there is none.
    pub fn memory(&self, id: &SessionId) -> Result<String, CoreError> {
        let path = self.memory_file(id)?;
        let failed =
            |e: std::io::Error| CoreError::Project(format!("could not read {MEMORY}: {e}"));
        let mut bytes = Vec::new();
        match fs::File::open(path) {
            Ok(file) => {
                file.take(MAX_MEMORY)
                    .read_to_end(&mut bytes)
                    .map_err(failed)?;
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(failed(error)),
        }
        // The limit may cut a character in two.
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    /// Adds a line to `YAI.md`, and tells the model with the next message.
    pub fn remember(&self, id: &SessionId, text: &str) -> Result<(), CoreError> {
        let path = self.memory_file(id)?;
        let line = text.replace(['\n', '\r'], " ");
        OpenOptions::new()
            .read(true)
            .append(true)
            .create(true)
            .open(path)
            .and_then(|mut file| {
                // By the real end of the file, however long it is.
                let mut last = *b"\n";
                if file.seek(SeekFrom::End(0))? > 0 {
                    file.seek(SeekFrom::End(-1))?;
                    file.read_exact(&mut last)?;
                }
                let gap = if last == *b"\n" { "" } else { "\n" };
                file.write_all(format!("{gap}- {line}\n").as_bytes())
            })
            .map_err(|e| CoreError::Project(format!("could not write {MEMORY}: {e}")))?;
        let note = format!("The user added this to the project memory ({MEMORY}): {line}");
        self.inner.with(id, |session| session.notes.push(note))
    }

    /// The messages that can be gone back to, oldest first.
    pub fn turns(&self, id: &SessionId) -> Result<Vec<PastTurn>, CoreError> {
        self.inner.with(id, |session| {
            let changes = session
                .project
                .as_ref()
                .and_then(|project| project.workspace().own_checkpoints().ok())
                .unwrap_or_default();
            session
                .marks
                .iter()
                .filter(|mark| mark.at < session.history.len())
                .map(|mark| {
                    let mut files: Vec<String> = changes
                        .iter()
                        .filter(|c| c.id > mark.checkpoint)
                        .map(|c| c.path.clone())
                        .collect();
                    files.sort();
                    files.dedup();
                    PastTurn {
                        text: mark.text.clone(),
                        files,
                    }
                })
                .collect()
        })
    }

    /// Goes back to before the message `index` of `turns`, and returns it. With
    /// `restore`, its file changes are undone first; if one cannot be, nothing
    /// is dropped.
    pub fn rewind(&self, id: &SessionId, index: usize, restore: bool) -> Result<String, CoreError> {
        self.inner.with(id, |session| {
            if session.turn.is_some() {
                return Err(CoreError::Busy);
            }
            session.marks.retain(|mark| mark.at < session.history.len());
            let mark = session
                .marks
                .get(index)
                .ok_or_else(|| CoreError::Project("there is no such message".into()))?;
            let (at, checkpoint, text) = (mark.at, mark.checkpoint, mark.text.clone());
            if restore && let Some(project) = &session.project {
                let workspace = project.workspace();
                let failed = |e: yai_tools::ToolError| CoreError::Project(e.0);
                let first = workspace
                    .own_checkpoints()
                    .map_err(failed)?
                    .into_iter()
                    .find(|c| c.id > checkpoint);
                if let Some(first) = first {
                    workspace.undo_to(first.id, false).map_err(failed)?;
                }
            }
            session.cancel_question();
            session.marks.truncate(index);
            // What was to go with the next message was about a later moment.
            session.notes.clear();
            session.sent_notes.clear();
            session.history.truncate(at);
            session.save();
            Ok(text)
        })?
    }
}
