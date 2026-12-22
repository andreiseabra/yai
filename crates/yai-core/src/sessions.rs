//! Sessions on disk, under Yai's folder: `sessions.db` says which exist and
//! `sessions/<id>.jsonl` holds each conversation, one message per line. The file
//! is only appended to; dropping the last messages is a line of its own.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use yai_protocol::{Language, Message, PermissionMode, Role, Session, SessionId};

#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    #[error("could not use the session files: {0}")]
    File(#[from] io::Error),
    #[error("could not use the session database: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("could not read a session: {0}")]
    Format(#[from] serde_json::Error),
    #[error("this session is in use by another program")]
    InUse,
    #[error("unknown session")]
    Unknown,
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Line {
    Message(Message),
    Rewind { rewind: usize },
}

/// The open transcript of one session, locked against other programs.
pub(crate) struct Transcript {
    home: PathBuf,
    id: SessionId,
    file: File,
    /// Messages of the history already in the file.
    saved: usize,
    /// Messages from here on were replaced and have to be written again.
    cut: Option<usize>,
    /// A write failed: the file may end in half a line.
    broken: bool,
    titled: bool,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// Ids become file names, so only what `new_id` writes is accepted.
fn check(id: &SessionId) -> Result<(), SessionError> {
    let valid = !id.0.is_empty() && id.0.chars().all(|c| c.is_ascii_hexdigit() || c == '-');
    valid.then_some(()).ok_or(SessionError::Unknown)
}

/// Unique across the programs of this machine.
pub(crate) fn new_id(count: u64) -> SessionId {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    SessionId(format!("{nanos:x}-{:x}-{count:x}", std::process::id()))
}

fn database(home: &Path) -> Result<Connection, SessionError> {
    fs::create_dir_all(home)?;
    let path = home.join("sessions.db");
    // Created by us, so that only its owner reads it.
    let mut options = OpenOptions::new();
    options.append(true).create(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(&path)?;
    let database = Connection::open(path)?;
    database.execute_batch(
        "CREATE TABLE IF NOT EXISTS sessions (
            id TEXT PRIMARY KEY,
            workspace TEXT NOT NULL,
            language TEXT NOT NULL,
            mode TEXT NOT NULL,
            title TEXT,
            created_ms INTEGER NOT NULL,
            updated_ms INTEGER NOT NULL
        )",
    )?;
    Ok(database)
}

/// Conversations hold file contents: only their owner reads them.
fn open_file(home: &Path, id: &SessionId, new: bool) -> Result<File, SessionError> {
    let folder = home.join("sessions");
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(&folder)?;
    let mut options = OpenOptions::new();
    options.read(true).append(true).create_new(new);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let file = options.open(folder.join(format!("{}.jsonl", id.0)))?;
    file.try_lock().map_err(|error| match error {
        fs::TryLockError::WouldBlock => SessionError::InUse,
        fs::TryLockError::Error(error) => error.into(),
    })?;
    Ok(file)
}

impl Transcript {
    pub(crate) fn create(home: &Path, session: &Session) -> Result<Self, SessionError> {
        check(&session.id)?;
        let file = open_file(home, &session.id, true)?;
        database(home)?.execute(
            "INSERT INTO sessions VALUES (?1, ?2, ?3, ?4, NULL, ?5, ?5)",
            params![
                session.id.0,
                session.workspace,
                serde_json::to_string(&session.language)?,
                serde_json::to_string(&session.mode)?,
                i64::try_from(session.created_at_ms).unwrap_or(i64::MAX),
            ],
        )?;
        Ok(Self {
            home: home.to_owned(),
            id: session.id.clone(),
            file,
            saved: 0,
            cut: None,
            broken: false,
            titled: false,
        })
    }

    /// The session, its history as left, and the file to go on writing to.
    pub(crate) fn open(
        home: &Path,
        id: &SessionId,
    ) -> Result<(Session, Vec<Message>, Self), SessionError> {
        check(id)?;
        let session = read(&database(home)?, "WHERE id = ?1", params![id.0])?
            .pop()
            .ok_or(SessionError::Unknown)?;
        let mut file = open_file(home, id, false)?;
        let mut text = Vec::new();
        file.read_to_end(&mut text)?;
        let mut history = Vec::new();
        for line in text.split(|&byte| byte == b'\n') {
            // A write cut by a crash leaves a line that does not parse.
            match serde_json::from_slice(line) {
                Ok(Line::Message(message)) => history.push(message),
                Ok(Line::Rewind { rewind }) => history.truncate(rewind),
                Err(_) => {}
            }
        }
        if text.last().is_some_and(|&byte| byte != b'\n') {
            file.write_all(b"\n")?;
        }
        let transcript = Self {
            home: home.to_owned(),
            id: id.clone(),
            file,
            cut: None,
            saved: history.len(),
            broken: false,
            titled: session.title.is_some(),
        };
        Ok((session, history, transcript))
    }

    /// The next `sync` writes again from `at` on.
    pub(crate) fn cut(&mut self, at: usize) {
        self.cut = Some(at);
    }

    /// Brings the file up to date with `history`, which only ever grows or
    /// loses its last messages between two calls.
    pub(crate) fn sync(&mut self, history: &[Message]) -> Result<(), SessionError> {
        let replaced = self.cut.filter(|&at| at < self.saved);
        let keep = replaced.unwrap_or(self.saved).min(history.len());
        let rewind = self.broken || history.len() < self.saved || replaced.is_some();
        let mut lines = Vec::new();
        if rewind {
            lines.push(Line::Rewind { rewind: keep });
        }
        lines.extend(history[keep..].iter().cloned().map(Line::Message));
        if lines.is_empty() {
            return Ok(());
        }
        // Closes whatever half line a failed write left.
        let mut bytes = if self.broken { vec![b'\n'] } else { Vec::new() };
        for line in &lines {
            serde_json::to_writer(&mut bytes, line)?;
            bytes.push(b'\n');
        }
        // Until the write succeeds, only what was there before is trusted.
        self.saved = keep;
        self.broken = true;
        self.file.write_all(&bytes)?;
        self.saved = history.len();
        self.broken = false;
        self.cut = None;

        let title = (!self.titled)
            .then(|| history.iter().find(|m| m.role == Role::User))
            .flatten()
            .and_then(|m| m.content.lines().find(|line| !line.trim().is_empty()))
            .map(|line| {
                line.trim()
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(80)
                    .collect::<String>()
            });
        let database = database(&self.home)?;
        // Runs while the core is locked: rather miss a title than stall everyone.
        database.busy_timeout(Duration::from_millis(200))?;
        database.execute(
            "UPDATE sessions SET updated_ms = ?2, title = COALESCE(title, ?3) WHERE id = ?1",
            params![
                self.id.0,
                i64::try_from(now_ms()).unwrap_or(i64::MAX),
                title
            ],
        )?;
        self.titled |= title.is_some();
        Ok(())
    }
}

fn read(
    database: &Connection,
    filter: &str,
    values: impl rusqlite::Params,
) -> Result<Vec<Session>, SessionError> {
    let query =
        format!("SELECT id, workspace, language, mode, title, created_ms FROM sessions {filter}");
    let mut statement = database.prepare(&query)?;
    let rows = statement.query_map(values, |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, Option<String>>(4)?,
            row.get::<_, i64>(5)?,
        ))
    })?;
    rows.map(|row| {
        let (id, workspace, language, mode, title, created) = row?;
        Ok(Session {
            id: SessionId(id),
            workspace,
            language: serde_json::from_str::<Language>(&language)?,
            mode: serde_json::from_str::<PermissionMode>(&mode)?,
            title,
            created_at_ms: u64::try_from(created).unwrap_or(0),
        })
    })
    .collect()
}

/// Saved sessions, the most recently used first.
pub(crate) fn list(home: &Path) -> Result<Vec<Session>, SessionError> {
    let database = database(home)?;
    let found = database
        .query_row("SELECT 1 FROM sessions LIMIT 1", [], |_| Ok(()))
        .optional()?;
    if found.is_none() {
        return Ok(Vec::new());
    }
    read(&database, "ORDER BY updated_ms DESC, rowid DESC", [])
}

pub(crate) fn new_session(
    id: SessionId,
    workspace: String,
    mode: PermissionMode,
    language: Language,
) -> Session {
    Session {
        id,
        workspace,
        mode,
        language,
        title: None,
        created_at_ms: now_ms(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(text: &str) -> Message {
        Message {
            role: Role::User,
            content: text.into(),
            tool_calls: Vec::new(),
            tool_call_id: None,
        }
    }

    #[test]
    fn a_failed_write_does_not_leave_the_file_behind_the_history() {
        let home = std::env::temp_dir().join(format!("yai-transcript-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        let id = new_id(1);
        let session = new_session(id.clone(), ".".into(), Default::default(), Language::En);
        let mut transcript = Transcript::create(&home, &session).expect("create");
        let path = home.join("sessions").join(format!("{}.jsonl", id.0));
        let mut history = vec![said("one"), said("abandoned")];
        transcript.sync(&history).expect("sync");

        // The disk refuses while the last message is replaced.
        let good = std::mem::replace(&mut transcript.file, File::open(&path).expect("open"));
        history.pop();
        assert!(transcript.sync(&history).is_err());
        history.push(said("two"));
        assert!(transcript.sync(&history).is_err());
        transcript.file = good;
        history.push(said("three"));
        transcript.sync(&history).expect("sync");
        drop(transcript);

        let (_, saved, _) = Transcript::open(&home, &id).expect("open");
        assert_eq!(saved, history);
    }
}
