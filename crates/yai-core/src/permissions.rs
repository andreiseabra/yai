//! What a tool call may do (`docs/plano/10-permissoes.md` §2 and §3).
//!
//! Rules about shell commands are a convenience, not a security boundary: the
//! operating system sandbox is that, in a later stage.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Component, Path, PathBuf};

use globset::{GlobBuilder, GlobMatcher};
use serde_json::{Map, Value, json};
use yai_ext::hooks::{Event as HookEvent, Hook};
use yai_protocol::{PermissionMode, PermissionRule, ToolDefinition};
use yai_tools::{is_private_path, is_protected_path};

#[derive(Debug, thiserror::Error)]
pub enum PermissionError {
    #[error("invalid permission rule `{0}`")]
    Rule(String),
    #[error("could not use {}: {error}", path.display())]
    File { path: PathBuf, error: io::Error },
}

/// What a tool does, which is how rules and modes talk about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Read,
    Edit,
    Shell,
    Other,
}

fn kind(tool: &str) -> Kind {
    match tool {
        "read_file" | "list_dir" | "glob" | "grep" | "search" | "skill" | "task"
        | "tool_search" => Kind::Read,
        "edit_file" | "write_file" => Kind::Edit,
        "run_command" => Kind::Shell,
        _ => Kind::Other,
    }
}

#[derive(Debug)]
enum Target {
    Kind(Kind),
    Tool(String),
}

#[derive(Debug)]
struct Rule {
    action: PermissionRule,
    /// As written in the settings.
    text: String,
    target: Target,
    /// The text between parentheses.
    spec: Option<String>,
    /// For path rules: exact case, and ignoring it for rules that restrict.
    path: Option<(GlobMatcher, GlobMatcher)>,
}

impl Rule {
    fn parse(action: PermissionRule, text: &str) -> Result<Self, PermissionError> {
        let invalid = || PermissionError::Rule(text.to_owned());
        let (name, spec) = match text.split_once('(') {
            Some((name, rest)) => (name, Some(rest.strip_suffix(')').ok_or_else(invalid)?)),
            None => (text, None),
        };
        // `a),Shell(b` is a list given as one rule: it would match nothing.
        let closes_early = |spec: &str| {
            spec.chars()
                .try_fold(0u32, |open, c| match c {
                    '(' => Some(open + 1),
                    ')' => open.checked_sub(1),
                    _ => Some(open),
                })
                .is_none()
        };
        if name.is_empty() || spec.is_some_and(str::is_empty) || spec.is_some_and(closes_early) {
            return Err(invalid());
        }
        let target = match name {
            "Read" => Target::Kind(Kind::Read),
            "Edit" => Target::Kind(Kind::Edit),
            "Shell" => Target::Kind(Kind::Shell),
            // Tools of later stages, and those of MCP servers.
            "Fetch" | "Mcp" | "Task" | "Computer" => Target::Tool(name.to_owned()),
            tool if spec.is_none() && (kind(tool) != Kind::Other || tool.contains("__")) => {
                Target::Tool(tool.to_owned())
            }
            _ => return Err(invalid()),
        };
        let path = match (&target, spec) {
            (Target::Kind(Kind::Read | Kind::Edit), Some(spec)) => {
                // `./x` means at the root; a bare name means anywhere.
                let pattern = match spec.strip_prefix("./") {
                    Some(rooted) => rooted.to_owned(),
                    None if spec.contains('/') => spec.to_owned(),
                    None => format!("**/{spec}"),
                };
                let glob = |ignore_case| {
                    GlobBuilder::new(&pattern)
                        .literal_separator(true)
                        .case_insensitive(ignore_case)
                        .build()
                        .map(|glob| glob.compile_matcher())
                        .map_err(|_| invalid())
                };
                Some((glob(false)?, glob(true)?))
            }
            _ => None,
        };
        Ok(Self {
            action,
            text: text.to_owned(),
            target,
            spec: spec.map(str::to_owned),
            path,
        })
    }

    fn covers(&self, tool: &str) -> bool {
        match &self.target {
            Target::Kind(target) => *target == kind(tool),
            // `Task(name)` is about the subagents.
            Target::Tool(name) => {
                name == tool
                    || (name == "Task" && tool == "task")
                    // `mcp__server` and `Mcp(…)` are about MCP's tools.
                    || (name == "Mcp" && tool.starts_with("mcp__"))
                    || (name.starts_with("mcp__")
                        && (name.contains('*') && command_matches(name, tool)
                            // `mcp__server` alone is all of its tools.
                            || name.matches("__").count() == 1
                                && tool.strip_prefix(name.as_str()).is_some_and(|r| r.starts_with("__"))))
            }
        }
    }
}

/// `*` stands for any text; a final ` *` also matches nothing after the command.
fn command_matches(pattern: &str, command: &str) -> bool {
    if let Some(prefix) = pattern.strip_suffix(" *")
        && command_matches(prefix, command)
    {
        return true;
    }
    let (pattern, command): (Vec<char>, Vec<char>) =
        (pattern.chars().collect(), command.chars().collect());
    let (mut p, mut c, mut star, mut resume) = (0, 0, None, 0);
    while c < command.len() {
        if pattern.get(p) == Some(&'*') {
            (star, resume) = (Some(p), c);
            p += 1;
        } else if pattern.get(p) == Some(&command[c]) {
            p += 1;
            c += 1;
        } else if let Some(star) = star {
            resume += 1;
            (p, c) = (star + 1, resume);
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|&ch| ch == '*')
}

/// The commands chained in one line.
fn segments(command: &str) -> impl Iterator<Item = &str> {
    command
        .split([';', '|', '&', '\n', '\r', '(', ')', '{', '}', '`'])
        .map(str::trim)
        .filter(|segment| !segment.is_empty())
}

/// Without leading `NAME=value` settings, so they cannot hide a denied command.
fn without_assignments(segment: &str) -> &str {
    let mut rest = segment;
    while let Some((word, tail)) = rest.split_once(char::is_whitespace) {
        if !word.contains('=') {
            break;
        }
        rest = tail.trim_start();
    }
    rest
}

/// Redirections, substitutions, groups, variables and escapes: what a line does
/// can then not be told from its words.
fn has_shell_syntax(command: &str) -> bool {
    command.contains([
        '<', '>', '`', '$', '(', ')', '{', '}', '\\', '\n', '\r', '%', '^',
    ])
}

/// A word that both `sh` and PowerShell take literally: no quotes, globs, lists
/// or expansions, and no way to name a place outside the project.
fn is_literal(word: &str) -> bool {
    word.chars()
        .all(|c| c.is_ascii_alphanumeric() || "-_./+".contains(c))
        && !word.starts_with('/')
        && !word.contains("..")
        && !word.contains("//")
        && !(word.starts_with('-') && word.contains('/'))
}

/// `true` for a `grep` flag that walks folders.
fn walks_folders(flag: &str) -> bool {
    match flag.strip_prefix("--") {
        Some(long) => ["rec", "der", "dir"]
            .iter()
            .any(|start| long.starts_with(start)),
        None => flag.starts_with('-') && flag.contains(['r', 'R', 'd']),
    }
}

/// A path's components with case folded, as some file systems ignore it.
fn folded(path: &Path) -> Vec<String> {
    path.components()
        .map(|part| part.as_os_str().to_string_lossy().to_lowercase())
        .collect()
}

fn percent_decoded(text: &str) -> String {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((&first, tail)) = rest.split_first() {
        let code = (first == b'%')
            .then(|| tail.get(..2))
            .flatten()
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match code {
            Some(byte) => {
                bytes.push(byte);
                rest = &tail[2..];
            }
            None => {
                bytes.push(first);
                rest = tail;
            }
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Where `path` leads, following links in the part of it that exists.
fn real(path: &Path) -> PathBuf {
    let mut existing = path;
    let mut missing = Vec::new();
    while existing.canonicalize().is_err() {
        let (Some(parent), Some(name)) = (existing.parent(), existing.file_name()) else {
            break;
        };
        missing.push(name);
        existing = parent;
    }
    let mut found = existing
        .canonicalize()
        .unwrap_or_else(|_| existing.to_owned());
    found.extend(missing.iter().rev());
    found
}

/// `path` relative to `root`, with `/`, after removing `.` and `..`.
fn relative(root: &Path, path: &Path) -> String {
    let mut parts: Vec<String> = Vec::new();
    let joined = root.join(path);
    let inside = joined.strip_prefix(root).unwrap_or(&joined);
    for part in inside.components() {
        match part {
            Component::ParentDir => {
                parts.pop();
            }
            Component::CurDir => {}
            other => parts.push(other.as_os_str().to_string_lossy().into_owned()),
        }
    }
    parts.join("/")
}

/// Whether a command runs in the root of the project.
fn at_root(args: &Value) -> bool {
    args.get("cwd")
        .and_then(Value::as_str)
        .is_none_or(|cwd| matches!(cwd, "" | "." | "./"))
}

/// Whether a command asks to run without the sandbox.
pub(crate) fn outside_sandbox(args: &Value) -> bool {
    args.get("unsandboxed") == Some(&Value::Bool(true))
}

/// Whether no rule or mode short of full access may let the call run unseen.
pub(crate) fn always_confirmed(tool: &str, args: &Value) -> bool {
    kind(tool) == Kind::Shell
        && args
            .get("cmd")
            .and_then(Value::as_str)
            .is_some_and(crate::guarded::must_confirm)
}

/// Whether the call changes, runs or sends something, and so is logged.
pub(crate) fn has_effect(tool: &str) -> bool {
    kind(tool) != Kind::Read
}

/// The rules of a session.
#[derive(Debug)]
pub struct Permissions {
    /// Where approvals are kept.
    user_dir: Option<PathBuf>,
    root: PathBuf,
    rules: Vec<Rule>,
    /// Whether commands run isolated, which the automatic mode relies on.
    isolated: bool,
    /// Nobody can be asked, so what asks is also kept from the searches.
    unattended: bool,
}

impl Permissions {
    /// No rules: only the mode decides.
    pub fn new(workspace: PathBuf) -> Self {
        let root = workspace.canonicalize().unwrap_or(workspace);
        Self {
            root,
            user_dir: None,
            rules: Vec::new(),
            isolated: false,
            unattended: false,
        }
    }

    /// Reads the user's, the project's and the local settings. An `allow` rule
    /// that comes with the folder only counts once the user approved it.
    pub fn load(workspace: &Path, user_dir: &Path) -> Result<Self, PermissionError> {
        let mut permissions = Self::new(workspace.to_owned());
        permissions.user_dir = Some(user_dir.to_owned());
        let approved = approved(&permissions.root, user_dir);
        let project = workspace.join(".yai");
        for (path, own) in [
            (user_dir.join("settings.json"), true),
            (project.join("settings.json"), false),
            (project.join("settings.local.json"), false),
        ] {
            let settings = match own {
                true => read_settings(&path)?,
                false => read_project(workspace, &path)?,
            };
            if settings.get("permissions").is_some_and(|p| !p.is_object()) {
                return Err(PermissionError::File {
                    path,
                    error: io::Error::new(ErrorKind::InvalidData, "permissions must be an object"),
                });
            }
            for (name, action) in [
                ("deny", PermissionRule::Deny),
                ("ask", PermissionRule::Ask),
                ("allow", PermissionRule::Allow),
            ] {
                let Some(list) = settings.get("permissions").and_then(|p| p.get(name)) else {
                    continue;
                };
                // A rule that cannot be read must not be silently dropped.
                let invalid = || PermissionError::File {
                    path: path.clone(),
                    error: io::Error::new(ErrorKind::InvalidData, "rules must be lists of text"),
                };
                for rule in list.as_array().ok_or_else(invalid)? {
                    let rule = rule.as_str().ok_or_else(invalid)?;
                    let waiting = action == PermissionRule::Allow
                        && !own
                        && !approved.iter().any(|a| a == rule);
                    if !waiting {
                        permissions.add(action, rule)?;
                    }
                }
            }
        }
        Ok(permissions)
    }

    /// Says whether commands run isolated here.
    pub fn isolating(mut self, isolated: bool) -> Self {
        self.isolated = isolated;
        self
    }

    pub fn add(&mut self, action: PermissionRule, rule: &str) -> Result<(), PermissionError> {
        self.rules.push(Rule::parse(action, rule)?);
        Ok(())
    }

    /// Whether a rule restricts reading or editing `path`, by any of its names.
    fn restricted(&self, tool: &str, path: &str) -> bool {
        let args = json!({ "path": path });
        self.rules
            .iter()
            .any(|r| r.action != PermissionRule::Allow && self.matches(r, tool, &args))
    }

    /// Whether a rule keeps `path`, a real one, from being read without asking.
    pub(crate) fn restricts_reading(&self, path: &Path) -> bool {
        self.restricted("read_file", &relative(&self.root, path))
    }

    /// A word of a command that stays inside the project and away from keys.
    fn stays_inside(&self, word: &str) -> bool {
        let path = real(&self.root.join(word));
        // The server's token, should Yai's folder be inside the project.
        let token = path
            .components()
            .any(|c| c.as_os_str().eq_ignore_ascii_case("server-auth"));
        is_literal(word) && path.starts_with(real(&self.root)) && !is_private_path(&path) && !token
    }

    /// A single command that changes nothing and shows only project files.
    /// Programs that run others, such as `git` and `rg`, need the sandbox first.
    fn is_read_only(&self, segment: &str) -> bool {
        const LISTED: [&str; 10] = [
            "ls", "cat", "head", "tail", "wc", "pwd", "echo", "grep", "whoami", "uname",
        ];
        let words: Vec<&str> = segment.split_whitespace().collect();
        let Some((&program, args)) = words.split_first() else {
            return false;
        };
        LISTED.contains(&program)
            && !(program == "grep" && args.iter().any(|a| walks_folders(a)))
            && args
                .iter()
                .all(|a| self.stays_inside(a) && !self.restricted("read_file", a))
    }

    /// `mkdir`, and `mv` or `cp` of a single file, which "accept edits" runs.
    fn is_file_command(&self, segment: &str) -> bool {
        let words: Vec<&str> = segment.split_whitespace().collect();
        let Some((&program, args)) = words.split_first() else {
            return false;
        };
        let editable = |path: &str| {
            let lexical = relative(&self.root, Path::new(path));
            let followed = relative(&real(&self.root), &real(&self.root.join(path)));
            // Through a link, the name does not say what changes.
            lexical == followed
                && !path.starts_with('-')
                && self.stays_inside(path)
                && !is_protected_path(Path::new(&lexical))
                && !lexical
                    .split('/')
                    .any(|p| p.eq_ignore_ascii_case(".git") || p.eq_ignore_ascii_case(".yai"))
                && !self.restricted("edit_file", path)
                && !self.is_note(&lexical)
        };
        match (program, args) {
            ("mkdir", _) => {
                let folders: Vec<&&str> = args.iter().filter(|a| **a != "-p").collect();
                !folders.is_empty() && folders.iter().all(|f| editable(f))
            }
            ("cp" | "mv", &[source, target]) => {
                // Into a folder, the file that changes is the one inside it.
                let inside = self.root.join(target).is_dir().then(|| {
                    let name = Path::new(source).file_name().unwrap_or_default();
                    format!("{target}/{}", name.to_string_lossy())
                });
                self.root.join(source).is_file()
                    && self.stays_inside(source)
                    && !source.starts_with('-')
                    && !target.starts_with('-')
                    && editable(inside.as_deref().unwrap_or(target))
                    && !self.restricted("read_file", source)
                    && (program == "cp" || editable(source))
            }
            _ => false,
        }
    }

    /// Whether `path`, relative to the root, is one of the notes or where one
    /// of them leads.
    fn is_note(&self, path: &str) -> bool {
        crate::memory::PROJECT.iter().any(|note| {
            let target = relative(&real(&self.root), &real(&self.root.join(note)));
            path.eq_ignore_ascii_case(note) || path.eq_ignore_ascii_case(&target)
        })
    }

    /// Every name the call's path goes by: as written and where it really leads.
    fn paths(&self, args: &Value) -> Vec<String> {
        let asked = args.get("path").and_then(Value::as_str).unwrap_or(".");
        let mut paths = vec![relative(&self.root, Path::new(asked))];
        let followed = relative(&real(&self.root), &real(&self.root.join(asked)));
        if followed != paths[0] {
            paths.push(followed);
        }
        paths
    }

    fn matches(&self, rule: &Rule, tool: &str, args: &Value) -> bool {
        if !rule.covers(tool) {
            return false;
        }
        let restricts = rule.action != PermissionRule::Allow;
        let Some(spec) = &rule.spec else {
            return true;
        };
        if let Some((exact, loose)) = &rule.path {
            let paths = self.paths(args);
            // Restricting needs one name to match; allowing needs all of them.
            return if restricts {
                paths.iter().any(|p| loose.is_match(p))
            } else {
                paths.iter().all(|p| exact.is_match(p))
            };
        }
        if let Some(called) = tool.strip_prefix("mcp__") {
            // `server` or `server__tool`.
            return command_matches(spec, called)
                || !spec.contains("__")
                    && called
                        .strip_prefix(spec)
                        .is_some_and(|r| r.starts_with("__"));
        }
        if tool == "task" {
            return args.get("agent").and_then(Value::as_str) == Some(spec);
        }
        if kind(tool) != Kind::Shell {
            return false;
        }
        let command = args
            .get("cmd")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim();
        if restricts {
            command_matches(spec, command)
                || segments(command).any(|s| command_matches(spec, without_assignments(s)))
        } else {
            // Handled segment by segment in `allowed`.
            command_matches(spec, command)
        }
    }

    /// Whether `allow` rules, and read-only commands, cover the whole call.
    fn allowed(&self, tool: &str, args: &Value) -> bool {
        let allows = || {
            self.rules
                .iter()
                .filter(|r| r.action == PermissionRule::Allow)
        };
        if kind(tool) != Kind::Shell {
            return allows().any(|r| self.matches(r, tool, args));
        }
        let command = args
            .get("cmd")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim();
        // The same words do something else in another folder.
        if !at_root(args) || self.names_denied_file(command) {
            return false;
        }
        let shell: Vec<&Rule> = allows().filter(|r| r.covers(tool)).collect();
        if shell
            .iter()
            .any(|r| r.spec.is_none() || r.spec.as_deref() == Some(command))
        {
            return true;
        }
        // One rule may not stretch over a second command or a redirection.
        !shell.is_empty()
            && !has_shell_syntax(command)
            && segments(command).all(|segment| {
                self.is_read_only(segment)
                    || shell.iter().any(|r| {
                        r.spec
                            .as_deref()
                            .is_some_and(|s| command_matches(s, segment))
                    })
            })
    }

    /// Whether a command names a file that a rule keeps from being read.
    fn names_denied_file(&self, command: &str) -> bool {
        command
            .split_whitespace()
            .any(|word| self.restricted("read_file", &word.replace(['"', '\''], "")))
    }

    /// For when there is nobody to answer: an `ask` rule about a file hides it
    /// as a `deny` does.
    pub fn unattended(&mut self) {
        self.unattended = true;
    }

    /// For the file tools, which also read while searching.
    pub fn denies_read(&self, path: &str) -> bool {
        self.rules.iter().any(|rule| {
            (rule.action == PermissionRule::Deny
                || self.unattended && rule.action == PermissionRule::Ask)
                && rule.covers("read_file")
                && rule
                    .path
                    .as_ref()
                    .is_none_or(|(_, loose)| loose.is_match(path))
        })
    }

    /// Whether any text in `args`, taken as a path, is the folder of the
    /// server's token, something in it or a folder that holds it.
    fn reaches_token(&self, args: &Value) -> bool {
        let home = std::env::home_dir();
        let folders: Vec<Vec<String>> = [
            self.user_dir.clone(),
            home.as_ref().map(|home| home.join(".yai")),
        ]
        .into_iter()
        .flatten()
        .map(|folder| folded(&real(&folder.join("server-auth"))))
        .collect();
        let mut values = vec![args];
        while let Some(value) = values.pop() {
            match value {
                Value::Array(all) => values.extend(all),
                Value::Object(map) => values.extend(map.values()),
                Value::String(text) if !text.is_empty() => {
                    let path = folded(&self.named(text, home.as_deref()));
                    let touches =
                        |f: &Vec<String>| f.starts_with(&path) || path.starts_with(f.as_slice());
                    if folders.iter().any(touches) {
                        return true;
                    }
                }
                _ => {}
            }
        }
        false
    }

    /// Where a path or `file:` address written in an argument leads.
    fn named(&self, text: &str, home: Option<&Path>) -> PathBuf {
        let text = match text.strip_prefix("file://") {
            Some(address) => percent_decoded(address),
            None => text.to_owned(),
        };
        let in_home = match text.as_str() {
            "~" => Some(""),
            other => other.strip_prefix("~/"),
        };
        let path = match (in_home, home) {
            (Some(rest), Some(home)) => home.join(rest),
            _ => self.root.join(&text),
        };
        // Links first, as the system does; `..` of what does not exist after.
        path.canonicalize().unwrap_or_else(|_| {
            let mut tidy = PathBuf::new();
            for part in path.components() {
                match part {
                    Component::ParentDir => {
                        tidy.pop();
                    }
                    Component::CurDir => {}
                    part => tidy.push(part),
                }
            }
            real(&tidy)
        })
    }

    /// Deny, then ask, then allow; with no rule, the mode decides.
    pub fn decide(&self, mode: PermissionMode, tool: &str, args: &Value) -> PermissionRule {
        self.judge(mode, tool, args).0
    }

    /// The decision and what made it, for the audit log.
    pub fn judge(
        &self,
        mode: PermissionMode,
        tool: &str,
        args: &Value,
    ) -> (PermissionRule, String) {
        // Nobody is there to answer, or nothing may change.
        let confirmed = match mode {
            PermissionMode::DontAsk | PermissionMode::Plan => PermissionRule::Deny,
            _ => PermissionRule::Ask,
        };
        // Whoever reads the server's token can approve its own actions, and an
        // MCP server is outside the sandbox: no rule or mode opens this.
        if tool.starts_with("mcp__") && self.reaches_token(args) {
            return (PermissionRule::Deny, "the server's token".to_owned());
        }
        for (action, name) in [(PermissionRule::Deny, "deny"), (PermissionRule::Ask, "ask")] {
            // No rule makes Plan change anything.
            if action == PermissionRule::Ask
                && mode == PermissionMode::Plan
                && kind(tool) != Kind::Read
                && self.by_mode(mode, tool, args) != PermissionRule::Allow
            {
                return (PermissionRule::Deny, "plan mode".to_owned());
            }
            if let Some(rule) = self
                .rules
                .iter()
                .find(|r| r.action == action && self.matches(r, tool, args))
            {
                let decision = if mode == PermissionMode::DontAsk {
                    PermissionRule::Deny
                } else {
                    action
                };
                return (decision, format!("{name} rule {}", rule.text));
            }
        }
        if mode != PermissionMode::FullAccess {
            if always_confirmed(tool, args) {
                return (confirmed, "always confirmed".to_owned());
            }
            // What is written there instructs every session from now on.
            if kind(tool) == Kind::Edit && self.paths(args).iter().any(|p| self.is_note(p)) {
                return (confirmed, "the project's notes".to_owned());
            }
            // Outside the sandbox nothing holds the command back: no rule or
            // mode short of full access lets it run without the user seeing it.
            if outside_sandbox(args) {
                return (confirmed, "outside the sandbox".to_owned());
            }
        }
        if self.allowed(tool, args) {
            return (PermissionRule::Allow, "allow rule or read-only".to_owned());
        }
        let name = serde_json::to_string(&mode).unwrap_or_default();
        (
            self.by_mode(mode, tool, args),
            format!("mode {}", name.trim_matches('"')),
        )
    }

    fn by_mode(&self, mode: PermissionMode, tool: &str, args: &Value) -> PermissionRule {
        use PermissionMode as Mode;
        use PermissionRule::{Allow, Ask, Deny};
        if mode == Mode::FullAccess {
            return Allow;
        }
        let otherwise = match mode {
            Mode::Plan | Mode::DontAsk => Deny,
            _ => Ask,
        };
        match kind(tool) {
            Kind::Read => Allow,
            Kind::Edit => match mode {
                Mode::AcceptEdits | Mode::Auto => Allow,
                Mode::Plan
                    if self
                        .paths(args)
                        .iter()
                        .all(|p| p.starts_with("docs/plans/")) =>
                {
                    Allow
                }
                _ => otherwise,
            },
            Kind::Shell => {
                let command = args.get("cmd").and_then(Value::as_str).unwrap_or_default();
                let plain = at_root(args) && !has_shell_syntax(command);
                let each = |test: &dyn Fn(&str) -> bool| {
                    plain && segments(command).next().is_some() && segments(command).all(test)
                };
                let runs = mode != Mode::DontAsk
                    && (each(&|s| self.is_read_only(s))
                        || (mode == Mode::AcceptEdits
                            && each(&|s| self.is_read_only(s) || self.is_file_command(s))));
                // `2>&1` only joins the two outputs.
                let joined = command.replace("2>&1", " ");
                let reviewed = mode == Mode::Auto
                    && self.isolated
                    && at_root(args)
                    && !has_shell_syntax(&joined)
                    && !self.names_denied_file(&joined)
                    && crate::reviewer::approves(&joined);
                if runs || reviewed { Allow } else { otherwise }
            }
            Kind::Other => otherwise,
        }
    }

    /// The tools the model is told about: a bare `deny` hides one.
    pub fn visible(&self, tools: Vec<ToolDefinition>) -> Vec<ToolDefinition> {
        tools
            .into_iter()
            .filter(|tool| {
                !self.rules.iter().any(|r| {
                    r.action == PermissionRule::Deny && r.spec.is_none() && r.covers(&tool.name)
                })
            })
            .collect()
    }

    /// The rule to offer as "don't ask again", only when it says exactly what it
    /// releases.
    pub fn pattern_for(&self, tool: &str, args: &Value) -> Option<String> {
        // The rule would not say whether the command stays running, and none
        // is ever remembered for leaving the sandbox.
        let guarded = args
            .get("cmd")
            .and_then(Value::as_str)
            .is_some_and(crate::guarded::must_confirm);
        if args.get("background") == Some(&Value::Bool(true)) || outside_sandbox(args) || guarded {
            return None;
        }
        match kind(tool) {
            Kind::Shell if !at_root(args) => None,
            Kind::Shell => {
                let command = args.get("cmd")?.as_str()?.trim();
                let program = command.split_whitespace().next()?;
                // These run whatever they are given.
                let wrapper = [
                    "sh",
                    "bash",
                    "zsh",
                    "fish",
                    "env",
                    "sudo",
                    "doas",
                    "watch",
                    "find",
                    "xargs",
                    "nohup",
                    "timeout",
                    "time",
                    "nice",
                    "ssh",
                    "powershell",
                    "pwsh",
                    "cmd",
                    "python",
                    "python3",
                    "node",
                    "perl",
                    "ruby",
                    "eval",
                    "exec",
                ];
                let exact = !has_shell_syntax(command)
                    && !command.contains([';', '|', '&', '*', '?', '['])
                    && !program.contains(['/', '=', '"', '\''])
                    && !wrapper.contains(&program);
                exact.then(|| format!("Shell({command})"))
            }
            Kind::Read | Kind::Edit => {
                let path = relative(&self.root, Path::new(args.get("path")?.as_str()?));
                let name = if kind(tool) == Kind::Read {
                    "Read"
                } else {
                    "Edit"
                };
                let exact = !path.is_empty()
                    && !path.contains(['*', '?', '[', ']', '{', '}', '(', ')', '\\']);
                // A bare name would match in any folder.
                let rooted = if path.contains('/') { "" } else { "./" };
                exact.then(|| format!("{name}({rooted}{path})"))
            }
            Kind::Other => None,
        }
    }

    /// Allows `pattern` from now on. Commands are saved in the project's local
    /// settings; edits last only as long as the session.
    pub fn remember(&mut self, pattern: &str) -> Result<(), PermissionError> {
        let rule = Rule::parse(PermissionRule::Allow, pattern)?;
        if matches!(rule.target, Target::Kind(Kind::Shell)) {
            self.save(pattern)?;
            // The user asked for it: it does not have to be approved again.
            if let Some(user_dir) = &self.user_dir {
                approve(&self.root, user_dir, &[pattern.to_owned()])?;
            }
        }
        self.rules.push(rule);
        Ok(())
    }

    fn save(&self, pattern: &str) -> Result<(), PermissionError> {
        let folder = self.root.join(".yai");
        let path = folder.join("settings.local.json");
        let failed = |error| PermissionError::File {
            path: path.clone(),
            error,
        };
        let invalid = || failed(io::Error::new(ErrorKind::InvalidData, "unexpected content"));
        // A link could send the write anywhere.
        if folder.is_symlink() || path.is_symlink() {
            return Err(failed(io::Error::other("it is a link")));
        }
        let mut settings = read_settings(&path)?;
        let permissions = settings
            .as_object_mut()
            .ok_or_else(invalid)?
            .entry("permissions")
            .or_insert_with(|| Value::Object(Map::new()));
        let allow = permissions
            .as_object_mut()
            .ok_or_else(invalid)?
            .entry("allow")
            .or_insert_with(|| json!([]))
            .as_array_mut()
            .ok_or_else(invalid)?;
        if !allow.iter().any(|rule| rule.as_str() == Some(pattern)) {
            allow.push(pattern.into());
        }
        fs::create_dir_all(&folder).map_err(failed)?;
        let text = serde_json::to_string_pretty(&settings).map_err(|e| failed(e.into()))?;
        let temporary = folder.join(format!("settings.local.{}.tmp", std::process::id()));
        replace(&temporary, &path, &(text + "\n")).map_err(failed)
    }
}

/// Writes beside the file and moves it over. The temporary must be new: a
/// repository could plant a link with its name, pointing anywhere.
fn replace(temporary: &Path, path: &Path, text: &str) -> io::Result<()> {
    let _ = fs::remove_file(temporary);
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(temporary)?;
    io::Write::write_all(&mut file, text.as_bytes())?;
    fs::rename(temporary, path)
}

/// Kept in the user's folder, never in the project's: by project, the `allow`
/// rules the user accepted from it.
const APPROVED: &str = "trusted.json";

fn key(root: &Path) -> String {
    let root = root.canonicalize().unwrap_or_else(|_| root.to_owned());
    root.to_string_lossy().into_owned()
}

fn approved(root: &Path, user_dir: &Path) -> Vec<String> {
    read_settings(&user_dir.join(APPROVED))
        .ok()
        .and_then(|all| serde_json::from_value(all.get(key(root))?.clone()).ok())
        .unwrap_or_default()
}

/// Whether the user accepted this server of the folder's.
pub fn accepted_server(
    workspace: &Path,
    user_dir: &Path,
    name: &str,
    server: &yai_mcp::ServerConfig,
) -> bool {
    pending(workspace, user_dir)
        .is_ok_and(|waiting| !waiting.contains(&crate::mcp::approval(name, server)))
}

/// The user's hooks, then the project's that were accepted.
pub(crate) fn hooks(workspace: &Path, user_dir: &Path) -> Vec<(HookEvent, Hook)> {
    let declared = |path: &Path, own: bool| {
        let settings = match own {
            true => read_settings(path),
            false => read_project(workspace, path),
        };
        let settings = settings.map_err(|error| error.to_string());
        settings
            .and_then(|settings| yai_ext::hooks::declared(&settings))
            .unwrap_or_else(|error| {
                tracing::warn!("{}: {error}", path.display());
                Vec::new()
            })
    };
    let mut found = declared(&user_dir.join("settings.json"), true);
    let project = workspace.join(".yai");
    // Without knowing what was accepted, none of the project's runs.
    if project.canonicalize().ok() != user_dir.canonicalize().ok()
        && let Ok(waiting) = pending(workspace, user_dir)
    {
        for name in ["settings.json", "settings.local.json"] {
            let accepted = declared(&project.join(name), false).into_iter();
            found.extend(accepted.filter(|(event, hook)| {
                !waiting.contains(&yai_ext::hooks::approval(*event, hook))
            }));
        }
    }
    found
}

/// The `allow` rules and MCP servers the folder brings that the user has not
/// accepted.
pub fn pending(workspace: &Path, user_dir: &Path) -> Result<Vec<String>, PermissionError> {
    let project = workspace.join(".yai");
    // The user's own folder, seen as a project, is already theirs.
    if project.canonicalize().ok() == user_dir.canonicalize().ok() {
        return Ok(Vec::new());
    }
    let approved = approved(workspace, user_dir);
    let mut waiting = Vec::new();
    for name in ["settings.json", "settings.local.json"] {
        let settings = read_project(workspace, &project.join(name))?;
        let list = settings
            .pointer("/permissions/allow")
            .and_then(Value::as_array);
        for rule in list.into_iter().flatten().filter_map(Value::as_str) {
            let rule = rule.to_owned();
            if !approved.contains(&rule) && !waiting.contains(&rule) {
                waiting.push(rule);
            }
        }
    }
    // Its hooks are commands that would run by themselves.
    for name in ["settings.json", "settings.local.json"] {
        let settings = read_project(workspace, &project.join(name))?;
        for (event, hook) in yai_ext::hooks::declared(&settings).unwrap_or_default() {
            let asked = yai_ext::hooks::approval(event, &hook);
            if !approved.contains(&asked) && !waiting.contains(&asked) {
                waiting.push(asked);
            }
        }
    }
    // Its MCP servers are programs that would start by themselves.
    // A broken file starts nothing, and must not hide the rules above.
    let servers = project_servers(workspace, &project.join("mcp.json")).unwrap_or_default();
    for (name, server) in &servers {
        let asked = crate::mcp::approval(name, server);
        if !approved.contains(&asked) {
            waiting.push(asked);
        }
    }
    Ok(waiting)
}

/// Accepts these rules for this folder from now on.
pub fn approve(workspace: &Path, user_dir: &Path, rules: &[String]) -> Result<(), PermissionError> {
    let path = user_dir.join(APPROVED);
    let failed = |error| PermissionError::File {
        path: path.clone(),
        error,
    };
    let mut all = read_settings(&path)?;
    let mut list = approved(workspace, user_dir);
    for rule in rules {
        if !list.contains(rule) {
            list.push(rule.clone());
        }
    }
    all.as_object_mut()
        .ok_or_else(|| failed(io::Error::new(ErrorKind::InvalidData, "unexpected content")))?
        .insert(key(workspace), json!(list));
    fs::create_dir_all(user_dir).map_err(failed)?;
    let text = serde_json::to_string_pretty(&all).map_err(|e| failed(e.into()))?;
    let temporary = user_dir.join(format!("{APPROVED}.{}.tmp", std::process::id()));
    replace(&temporary, &path, &(text + "\n")).map_err(failed)
}

/// Past this a file of settings is not one.
const MOST_SETTINGS: u64 = 1024 * 1024;

/// What a folder brings is read only from a regular file inside it: a link may
/// not lead elsewhere, and a pipe or a device would never end.
fn inside(root: &Path, path: &Path) -> io::Result<()> {
    match path.symlink_metadata() {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
        Ok(_) => {}
    }
    let real = path.canonicalize()?;
    if real.starts_with(root.canonicalize()?) && real.metadata()?.is_file() {
        Ok(())
    } else {
        Err(io::Error::other("not a regular file inside the folder"))
    }
}

/// [`read_settings`] of a file the folder brings.
pub(crate) fn read_project(root: &Path, path: &Path) -> Result<Value, PermissionError> {
    inside(root, path).map_err(|error| PermissionError::File {
        path: path.to_owned(),
        error,
    })?;
    read_settings(path)
}

/// The servers a folder brings.
pub(crate) fn project_servers(
    root: &Path,
    path: &Path,
) -> Result<BTreeMap<String, yai_mcp::ServerConfig>, String> {
    inside(root, path).map_err(|error| format!("{}: {error}", path.display()))?;
    yai_mcp::read(path).map_err(|error| error.to_string())
}

/// An absent file has no rules; a broken one is an error.
pub(crate) fn read_settings(path: &Path) -> Result<Value, PermissionError> {
    let failed = |error| PermissionError::File {
        path: path.to_owned(),
        error,
    };
    let text = || -> io::Result<String> {
        // Asked before opening: opening a pipe would wait for ever.
        if !fs::metadata(path)?.is_file() {
            return Err(io::Error::other("not a regular file"));
        }
        let mut text = String::new();
        let file = fs::File::open(path)?;
        io::Read::read_to_string(&mut io::Read::take(file, MOST_SETTINGS + 1), &mut text)?;
        if text.len() as u64 > MOST_SETTINGS {
            return Err(io::Error::other("too large"));
        }
        Ok(text)
    };
    match text() {
        Ok(text) => serde_json::from_str(&text).map_err(|e| failed(e.into())),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(json!({})),
        Err(error) => Err(failed(error)),
    }
}

#[cfg(test)]
mod plan_mode_tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn plan_mode_holds_against_allow_rules() {
        let base = std::env::temp_dir().join(format!("yai-plan-rules-{}", std::process::id()));
        let (root, home) = (base.join("project"), base.join("yai"));
        std::fs::create_dir_all(&root).expect("dir");
        std::fs::create_dir_all(&home).expect("dir");
        std::fs::write(
            home.join("settings.json"),
            r#"{"permissions":{"allow":["Edit(src/**)","Shell(make *)"]}}"#,
        )
        .expect("write");
        let rules = Permissions::load(&root, &home).expect("rules");
        let decide = |mode, tool: &str, args: Value| rules.decide(mode, tool, &args);
        let make = json!({"cmd": "make all"});
        let manual = decide(PermissionMode::Manual, "run_command", make.clone());
        assert_eq!(manual, PermissionRule::Allow);
        let plan = PermissionMode::Plan;
        assert_eq!(decide(plan, "run_command", make), PermissionRule::Deny);
        let edit = json!({"path": "src/a.rs", "content": ""});
        assert_eq!(decide(plan, "write_file", edit), PermissionRule::Deny);
        let written = json!({"path": "docs/plans/a.md", "content": ""});
        assert_eq!(decide(plan, "write_file", written), PermissionRule::Allow);
        let ls = json!({"cmd": "ls"});
        assert_eq!(decide(plan, "run_command", ls), PermissionRule::Allow);
    }
}

#[cfg(test)]
mod mcp_rule_tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn mcp_rules_take_wildcards_and_a_tool_rule_covers_only_it() {
        let base = std::env::temp_dir().join(format!("yai-mcp-rules-{}", std::process::id()));
        let (root, home) = (base.join("project"), base.join("yai"));
        std::fs::create_dir_all(&root).expect("dir");
        std::fs::create_dir_all(&home).expect("dir");
        std::fs::write(
            home.join("settings.json"),
            r#"{"permissions":{"deny":["Mcp(a__*)","mcp__b__*","Mcp(c)"],"allow":["mcp__d__get"]}}"#,
        )
        .expect("write");
        let rules = Permissions::load(&root, &home).expect("rules");
        let decide = |tool: &str| rules.decide(PermissionMode::Manual, tool, &json!({}));
        for denied in ["mcp__a__x", "mcp__b__x", "mcp__c__x"] {
            assert_eq!(decide(denied), PermissionRule::Deny, "{denied}");
        }
        assert_eq!(decide("mcp__d__get"), PermissionRule::Allow);
        assert_eq!(decide("mcp__d__get__delete"), PermissionRule::Ask);
    }
}
