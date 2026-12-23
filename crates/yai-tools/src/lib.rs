//! Agent tools (`docs/plano/04-agente.md` §1 and §3).
//!
//! Outputs are short, stable, never empty, and errors say what to do next.

mod checkpoint;
pub use checkpoint::user_home;
pub use confine::canonical;
mod command;
mod confine;
mod edit;
mod files;
mod find;
mod proxy;
mod read;
mod sandbox;
mod search;
mod syntax;
mod terminal;

pub use checkpoint::Checkpoint;
pub use command::environment;
pub use confine::{is_private_path, is_protected_path};
pub use files::{FileError, Folder, MAX_EDIT_BYTES};
pub use sandbox::available as sandbox_available;
pub use terminal::{MAX_TERMINALS, Opened, Shell, Terminal, TerminalError, Terminals};

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use yai_protocol::{PermissionRule, ToolDefinition};

/// Says whether a path, relative to the workspace and with `/`, may not be read.
type Denied = Arc<dyn Fn(&str) -> bool + Send + Sync>;

/// Ends what commands are running, for a program that is leaving. Workspaces
/// given the same one are closed together.
#[derive(Clone, Default)]
pub struct Closing {
    closed: Arc<AtomicBool>,
    running: Arc<AtomicUsize>,
}

impl Closing {
    /// Commands running stop, and no other starts.
    pub fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    /// Commands not yet gone.
    pub fn running(&self) -> usize {
        self.running.load(Ordering::SeqCst)
    }

    pub(crate) fn enter(&self) -> Running {
        self.running.fetch_add(1, Ordering::SeqCst);
        Running(self.running.clone())
    }
}

/// Counts a command for as long as it lives.
pub(crate) struct Running(Arc<AtomicUsize>);

impl Drop for Running {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// The directory the tools work in, for one session. Clones share what was read.
#[derive(Clone)]
pub struct Workspace {
    root: PathBuf,
    /// Hash of each file as the model last saw it, by canonical path.
    seen: Arc<Mutex<HashMap<PathBuf, [u8; 32]>>>,
    /// Held while a file is changed, so two edits cannot undo each other.
    writing: Arc<Mutex<()>>,
    /// Commands left running in the background.
    jobs: Arc<Mutex<Vec<command::Job>>>,
    /// Output files still referred to, removed after the jobs are stopped.
    logs: Arc<Mutex<Vec<command::Log>>>,
    /// Tells this session's checkpoints from those of others.
    session: Arc<str>,
    /// Yai's own folder, where checkpoints are kept.
    home: Option<PathBuf>,
    /// Whether commands run isolated; shared, so a change of mode reaches the
    /// commands of a turn already going.
    sandbox: Arc<AtomicBool>,
    /// Files the permission rules forbid reading.
    denied: Option<Denied>,
    /// The words of the files, built on the first `search`.
    index: Arc<Mutex<Option<find::Index>>>,
    /// Set to stop what is running.
    cancel: Option<Arc<AtomicBool>>,
    closing: Closing,
    /// What the last edit changed, until someone takes it.
    diff: Arc<Mutex<Option<String>>>,
}

impl Workspace {
    pub fn new(root: PathBuf) -> Self {
        // Every path is compared with the root's real location.
        let root = confine::canonical(&root).unwrap_or(root);
        Self {
            root,
            seen: Arc::default(),
            writing: Arc::default(),
            jobs: Arc::default(),
            logs: Arc::default(),
            session: new_session().into(),
            home: checkpoint::default_home(),
            sandbox: Arc::default(),
            denied: None,
            index: Arc::default(),
            cancel: None,
            closing: Closing::default(),
            diff: Arc::default(),
        }
    }

    /// The unified diff of the last edit, once. Edits run one at a time.
    pub fn take_diff(&self) -> Option<String> {
        self.diff
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
    }

    /// What `path` holds, for showing a change to it: `None` when it must not
    /// or cannot be shown, `Some(None)` when there is no such file.
    pub fn peek(&self, path: &str) -> Option<Option<String>> {
        const MAX: u64 = 256 * 1024;
        let real = self.resolve(path, confine::Access::Read).ok()?;
        match std::fs::metadata(&real) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Some(None),
            Ok(meta) if meta.is_file() && meta.len() <= MAX => {
                std::fs::read_to_string(real).ok().map(Some)
            }
            _ => None,
        }
    }

    /// The project's files, for the user to pick from.
    pub fn files(&self, limit: usize) -> Vec<String> {
        search::files(self, limit)
    }

    /// Once `flag` is set, a running command is stopped and nothing is written.
    pub fn closed_by(mut self, closing: Closing) -> Self {
        self.closing = closing;
        self
    }

    /// Stops the commands left running in the background, and what they
    /// started. Blocks while doing it.
    pub fn kill_jobs(&self) {
        self.jobs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }

    pub fn cancelled_by(mut self, flag: Arc<AtomicBool>) -> Self {
        self.cancel = Some(flag);
        // A turn that was stopped may still be writing: its diff stays with it.
        self.diff = Arc::default();
        self
    }

    pub(crate) fn cancelled(&self) -> bool {
        if self.closing.is_closed() {
            return true;
        }
        self.cancel
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::SeqCst))
    }

    /// Undoing is per session: give a resumed one the same name as before.
    pub fn as_session(mut self, id: &str) -> Self {
        self.session = id.into();
        self
    }

    /// Keeps checkpoints under `home` instead of Yai's default folder.
    pub fn checkpoints_in(mut self, home: PathBuf) -> Self {
        self.home = Some(home);
        self
    }

    /// Isolates the commands from here on, or stops doing it, where the
    /// system has a way to (macOS, and Linux with bubblewrap).
    pub fn set_sandbox(&self, on: bool) {
        self.sandbox.store(on, Ordering::SeqCst);
    }

    /// The same workspace for what the user typed: their own commands run free.
    pub fn unsandboxed(mut self) -> Self {
        self.sandbox = Arc::default();
        self
    }

    fn isolation(&self, tty: Option<&Path>) -> Option<sandbox::Wrapper> {
        if !self.sandbox.load(Ordering::SeqCst) {
            return None;
        }
        let user = std::env::home_dir();
        sandbox::wrapper(&self.root, user.as_deref(), self.home.as_deref(), tty)
    }

    /// Keeps the file tools away from what the rules forbid reading.
    pub fn deny_reading(mut self, denied: impl Fn(&str) -> bool + Send + Sync + 'static) -> Self {
        self.denied = Some(Arc::new(denied));
        self
    }

    /// Also what the searches leave out.
    fn is_denied(&self, path: &Path) -> bool {
        self.is_server_auth(path)
            || self
                .denied
                .as_ref()
                .is_some_and(|denied| denied(&self.display(path)))
    }

    /// Records that the model knows the content now in `path`.
    fn remember(&self, path: &Path, content: &[u8]) {
        if let Ok(path) = path.canonicalize() {
            self.seen
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(path, Sha256::digest(content).into());
        }
    }

    /// The model has to read `path` again before changing it.
    fn forget(&self, path: &Path) {
        if let Ok(path) = path.canonicalize() {
            self.seen
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&path);
        }
    }

    /// Refuses to change a file the model has not read, or that changed since.
    fn check_seen(&self, name: &str, path: &Path, content: &[u8]) -> Result<(), ToolError> {
        let seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        let known = path
            .canonicalize()
            .ok()
            .and_then(|path| seen.get(&path).copied());
        match known {
            None => Err(ToolError(format!(
                "read {name} with read_file before changing it"
            ))),
            Some(hash) if hash != <[u8; 32]>::from(Sha256::digest(content)) => Err(ToolError(
                format!("{name} changed since it was read; read it again before changing it"),
            )),
            Some(_) => Ok(()),
        }
    }

    /// How a file is shown to the model: relative to the root, with `/`.
    fn display(&self, path: &Path) -> String {
        let relative = path.strip_prefix(&self.root).unwrap_or(path);
        let parts: Vec<_> = relative
            .components()
            .filter(|c| !matches!(c, std::path::Component::CurDir))
            .map(|c| c.as_os_str().to_string_lossy())
            .collect();
        // A file name may hold a newline, which would forge a line of output.
        parts.join("/").replace(char::is_control, "?")
    }
}

/// A name no other session on this machine will have.
fn new_session() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let count = COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{nanos}-{}-{count}", std::process::id())
}

/// The message is shown to the model, so it says what to do instead.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct ToolError(pub String);

fn arguments<T: DeserializeOwned>(value: &Value) -> Result<T, ToolError> {
    T::deserialize(value).map_err(|e| ToolError(format!("invalid arguments: {e}")))
}

fn definition(
    name: &str,
    description: &str,
    properties: Value,
    required: &[&str],
) -> ToolDefinition {
    ToolDefinition {
        name: name.into(),
        description: description.into(),
        input_schema: json!({
            "type": "object",
            "properties": properties,
            "required": required,
            "additionalProperties": false,
        }),
        default_permission: PermissionRule::Allow,
    }
}

/// The tools, in a fixed order so the prompt prefix stays the same.
pub fn definitions() -> Vec<ToolDefinition> {
    let text = |about: &str| json!({ "type": "string", "description": about });
    let count = |about: &str| json!({ "type": "integer", "minimum": 1, "description": about });
    vec![
        definition(
            "read_file",
            "Read a text file with line numbers, 200 lines at a time.",
            json!({
                "path": text("File, relative to the workspace."),
                "offset": count("First line to read, from 1."),
                "limit": count("Number of lines."),
            }),
            &["path"],
        ),
        definition(
            "list_dir",
            "List a directory, skipping files ignored by git.",
            json!({
                "path": text("Directory, relative to the workspace; `.` is its root."),
                "depth": count("Levels to show; 1 by default."),
            }),
            &["path"],
        ),
        definition(
            "glob",
            "Find files by name. A pattern without `/` matches in any directory.",
            json!({ "pattern": text("Such as `*.rs` or `src/**/*.ts`.") }),
            &["pattern"],
        ),
        definition(
            "search",
            "Find where something is done, asked in words; returns the likeliest files and lines. For an exact name use grep.",
            json!({ "query": text("What the code does, such as `retry a failed download`.") }),
            &["query"],
        ),
        definition(
            "grep",
            "Search file contents with a regular expression; returns path:line: text.",
            json!({
                "pattern": text("Rust regular expression."),
                "path": text("File or directory to search; the workspace by default."),
                "glob": text("Only files whose name matches, such as `*.rs`."),
            }),
            &["pattern"],
        ),
        changes(definition(
            "edit_file",
            "Replace text in a file that was read. old_string must be copied exactly and be unique.",
            json!({
                "path": text("File, relative to the workspace."),
                "old_string": text("Text to replace, without the line numbers."),
                "new_string": text("Text to put there."),
                "replace_all": { "type": "boolean", "description": "Replace every occurrence." },
            }),
            &["path", "old_string", "new_string"],
        )),
        changes(definition(
            "write_file",
            "Create a file, or replace one that was read.",
            json!({
                "path": text("File, relative to the workspace."),
                "content": text("The whole content."),
            }),
            &["path", "content"],
        )),
        changes(definition(
            "run_command",
            if cfg!(windows) {
                "Run a PowerShell command in the workspace. It cannot be given input."
            } else {
                "Run a shell command (sh) in the workspace. It cannot be given input."
            },
            json!({
                "cmd": text("The command."),
                "cwd": text("Directory to run in, relative to the workspace."),
                "timeout": count("Seconds before it is stopped; 120 by default, at most 600."),
                "background": { "type": "boolean", "description": "Leave it running, for servers and watchers; do not use &." },
                "unsandboxed": { "type": "boolean", "description": "Run outside the sandbox, only when it cannot work inside; the user is asked." },
            }),
            &["cmd"],
        )),
    ]
}

/// Tools that change files ask before running.
fn changes(mut tool: ToolDefinition) -> ToolDefinition {
    tool.default_permission = PermissionRule::Ask;
    tool
}

/// Runs a tool with the arguments the model wrote.
pub fn run(workspace: &Workspace, tool: &str, args: &Value) -> Result<String, ToolError> {
    match tool {
        "read_file" => read::read_file(workspace, arguments(args)?),
        "list_dir" => search::list_dir(workspace, arguments(args)?),
        "glob" => search::glob(workspace, arguments(args)?),
        "grep" => search::grep(workspace, arguments(args)?),
        "search" => find::search(workspace, arguments(args)?),
        "edit_file" => edit::edit_file(workspace, arguments(args)?),
        "write_file" => edit::write_file(workspace, arguments(args)?),
        "run_command" => command::run_command(workspace, arguments(args)?),
        _ => {
            let names: Vec<_> = definitions().into_iter().map(|t| t.name).collect();
            Err(ToolError(format!(
                "unknown tool `{tool}`; available: {}",
                names.join(", ")
            )))
        }
    }
}
