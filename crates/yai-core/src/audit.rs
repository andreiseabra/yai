//! What the agent did, and what decided it (`docs/plano/10-permissoes.md` §8).
//!
//! `audit.db`, in Yai's folder, only grows: triggers refuse changes to what is
//! written. It keeps commands and paths, never the content of files or prompts.

use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, params};
use yai_tools::Workspace;

/// Far above any real command; what is cut is said so.
const SUBJECT: usize = 20_000;

#[derive(Debug, thiserror::Error)]
pub enum AuditError {
    #[error("could not use the audit log: {0}")]
    File(#[from] io::Error),
    #[error("could not use the audit log: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("there is no action {0}")]
    Unknown(i64),
    #[error("action {0} has nothing to undo")]
    Nothing(i64),
    #[error("{0}")]
    Undo(String),
}

/// An action about to happen, or refused.
#[derive(Debug, Clone)]
pub(crate) struct Action<'a> {
    pub session: &'a str,
    pub workspace: &'a str,
    pub mode: &'a str,
    pub tool: &'a str,
    pub subject: &'a str,
    pub allowed: bool,
    pub rule: &'a str,
    /// One that no mode releases, or that left the sandbox.
    pub flagged: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub id: i64,
    pub at_ms: u64,
    /// The same moment, in this computer's time.
    pub at: String,
    pub session: String,
    pub workspace: String,
    /// Where the request came from.
    pub device: String,
    pub mode: String,
    pub tool: String,
    pub subject: String,
    pub allowed: bool,
    pub rule: String,
    pub flagged: bool,
    /// `ok`, `error` or `denied`; none when the turn stopped before it ended.
    pub outcome: Option<String>,
    pub checkpoint: Option<u64>,
    /// The file the checkpoint restores.
    pub path: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Filter {
    pub session: Option<String>,
    pub workspace: Option<String>,
    pub tool: Option<String>,
    pub outcome: Option<String>,
    /// The most recent ones; 0 keeps all.
    pub limit: usize,
}

fn database(home: &Path) -> Result<Connection, AuditError> {
    fs::create_dir_all(home)?;
    let path = home.join("audit.db");
    // Created by us, so that only its owner reads it.
    let mut options = OpenOptions::new();
    options.append(true).create(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(&path)?;
    let database = Connection::open(path)?;
    database.execute_batch(
        "CREATE TABLE IF NOT EXISTS actions (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            at_ms INTEGER NOT NULL DEFAULT (CAST(unixepoch('subsec') * 1000 AS INTEGER)),
            session TEXT NOT NULL,
            workspace TEXT NOT NULL,
            device TEXT NOT NULL,
            mode TEXT NOT NULL,
            tool TEXT NOT NULL,
            subject TEXT NOT NULL,
            allowed INTEGER NOT NULL,
            rule TEXT NOT NULL,
            flagged INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS outcomes (
            action INTEGER PRIMARY KEY REFERENCES actions (id),
            outcome TEXT NOT NULL,
            checkpoint INTEGER,
            path TEXT
        );
        CREATE TRIGGER IF NOT EXISTS actions_stay BEFORE UPDATE ON actions
            BEGIN SELECT RAISE(ABORT, 'the audit log only grows'); END;
        CREATE TRIGGER IF NOT EXISTS actions_kept BEFORE DELETE ON actions
            BEGIN SELECT RAISE(ABORT, 'the audit log only grows'); END;
        CREATE TRIGGER IF NOT EXISTS outcomes_stay BEFORE UPDATE ON outcomes
            BEGIN SELECT RAISE(ABORT, 'the audit log only grows'); END;
        CREATE TRIGGER IF NOT EXISTS outcomes_kept BEFORE DELETE ON outcomes
            BEGIN SELECT RAISE(ABORT, 'the audit log only grows'); END;",
    )?;
    Ok(database)
}

/// One line, without anything that could drive a terminal or reorder what is
/// read (control, bidirectional and zero-width characters).
pub fn printable(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{2069}'
            | '\u{feff}' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect()
}

/// Hides what looks like a key or password. It goes by the common shapes, so it
/// is a help and not a promise.
fn redact(text: &str) -> String {
    const PREFIXES: [&str; 6] = ["sk-", "ghp_", "gho_", "github_pat_", "xox", "AKIA"];
    const NAMES: [&str; 5] = ["password=", "passwd=", "token=", "secret=", "key="];
    const HIDDEN: &str = "***";
    let mut after_scheme = false;
    let words: Vec<String> = text
        .split(' ')
        .map(|word| {
            let bare = word.trim_start_matches(['"', '\'']);
            let quote = &word[..word.len() - bare.len()];
            let lower = word.to_ascii_lowercase();
            let was_after_scheme = after_scheme;
            after_scheme = matches!(bare.to_ascii_lowercase().as_str(), "bearer" | "basic");
            if was_after_scheme && !word.is_empty() {
                return HIDDEN.to_owned();
            }
            if PREFIXES.iter().any(|prefix| bare.starts_with(prefix)) {
                return format!("{quote}{HIDDEN}");
            }
            if let Some(end) = NAMES
                .iter()
                .find_map(|name| lower.find(name).map(|at| at + name.len()))
            {
                return format!("{}{HIDDEN}", &word[..end]);
            }
            // `scheme://user:password@host`
            if let Some(start) = word.find("://").map(|at| at + 3)
                && let Some(at) = word[start..].split('/').next().and_then(|h| h.rfind('@'))
            {
                return format!("{}{HIDDEN}{}", &word[..start], &word[start + at..]);
            }
            word.to_owned()
        })
        .collect();
    words.join(" ")
}

fn clean(text: &str) -> String {
    let text = redact(&printable(text));
    match text.char_indices().nth(SUBJECT) {
        Some((end, _)) => format!(
            "{} … [+{} characters]",
            &text[..end],
            text[end..].chars().count()
        ),
        None => text,
    }
}

pub(crate) fn record(home: &Path, action: &Action<'_>) -> Result<i64, AuditError> {
    let database = database(home)?;
    database.execute(
        "INSERT INTO actions
            (session, workspace, device, mode, tool, subject, allowed, rule, flagged)
            VALUES (?1, ?2, 'local', ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            action.session,
            action.workspace,
            action.mode,
            action.tool,
            clean(action.subject),
            action.allowed,
            clean(action.rule),
            action.flagged,
        ],
    )?;
    Ok(database.last_insert_rowid())
}

pub(crate) fn finish(
    home: &Path,
    action: i64,
    outcome: &str,
    checkpoint: Option<(u64, &str)>,
) -> Result<(), AuditError> {
    database(home)?.execute(
        "INSERT INTO outcomes (action, outcome, checkpoint, path) VALUES (?1, ?2, ?3, ?4)",
        params![
            action,
            outcome,
            checkpoint.and_then(|(id, _)| i64::try_from(id).ok()),
            checkpoint.map(|(_, path)| path)
        ],
    )?;
    Ok(())
}

/// The actions that pass `filter`, oldest first.
pub fn list(home: &Path, filter: &Filter) -> Result<Vec<Entry>, AuditError> {
    let database = database(home)?;
    let mut statement = database.prepare(
        "SELECT id, at_ms, session, workspace, device, mode, tool, subject, allowed, rule,
                flagged, outcome, checkpoint,
                strftime('%Y-%m-%d %H:%M', at_ms / 1000, 'unixepoch', 'localtime'), path
            FROM actions LEFT JOIN outcomes ON action = id
            WHERE (?1 IS NULL OR session = ?1)
              AND (?2 IS NULL OR workspace = ?2)
              AND (?3 IS NULL OR tool = ?3)
              AND (?4 IS NULL OR outcome = ?4)
            ORDER BY id DESC LIMIT ?5",
    )?;
    let limit = match filter.limit {
        0 => -1,
        limit => i64::try_from(limit).unwrap_or(-1),
    };
    let rows = statement.query_map(
        params![
            filter.session,
            filter.workspace,
            filter.tool,
            filter.outcome,
            limit
        ],
        |row| {
            Ok(Entry {
                id: row.get(0)?,
                at_ms: u64::try_from(row.get::<_, i64>(1)?).unwrap_or_default(),
                at: row.get(13)?,
                path: row.get(14)?,
                session: row.get(2)?,
                workspace: row.get(3)?,
                device: row.get(4)?,
                mode: row.get(5)?,
                tool: row.get(6)?,
                subject: row.get(7)?,
                allowed: row.get(8)?,
                rule: row.get(9)?,
                flagged: row.get(10)?,
                outcome: row.get(11)?,
                checkpoint: row
                    .get::<_, Option<i64>>(12)?
                    .and_then(|id| u64::try_from(id).ok()),
            })
        },
    )?;
    let mut entries = rows.collect::<Result<Vec<_>, _>>()?;
    entries.reverse();
    Ok(entries)
}

/// Puts the file of action `id` back as it was, with the later changes of the
/// same session. Refuses when someone else changed the files since.
pub fn undo(home: &Path, id: i64) -> Result<Vec<String>, AuditError> {
    let all = list(home, &Filter::default())?;
    let entry = all
        .iter()
        .find(|e| e.id == id)
        .ok_or(AuditError::Unknown(id))?;
    let checkpoint = entry.checkpoint.ok_or(AuditError::Nothing(id))?;
    // An undone checkpoint frees its number: the newest action that has it is
    // the one it stands for.
    if all.iter().any(|later| {
        later.id > id && later.workspace == entry.workspace && later.checkpoint == Some(checkpoint)
    }) {
        return Err(AuditError::Nothing(id));
    }
    let workspace = Workspace::new(PathBuf::from(&entry.workspace))
        .checkpoints_in(home.to_owned())
        .as_session(&entry.session);
    let still_there = workspace
        .own_checkpoints()
        .map_err(|error| AuditError::Undo(error.to_string()))?
        .iter()
        .any(|c| c.id == checkpoint && Some(&c.path) == entry.path.as_ref());
    if !still_there {
        return Err(AuditError::Nothing(id));
    }
    let restored = workspace
        .undo_to(checkpoint, false)
        .map_err(|error| AuditError::Undo(error.to_string()))?;
    let action = record(
        home,
        &Action {
            session: &entry.session,
            workspace: &entry.workspace,
            mode: "-",
            tool: "undo",
            subject: &restored.join(", "),
            allowed: true,
            rule: &format!("the user undid action {id}"),
            flagged: false,
        },
    )?;
    finish(home, action, "ok", None)?;
    Ok(restored)
}
