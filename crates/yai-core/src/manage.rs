//! What the user does to a saved session from the list, and the folders those
//! sessions worked in.

use std::path::{Path, PathBuf};
use std::sync::PoisonError;

use yai_protocol::{PermissionMode, SessionId};

use crate::{Core, CoreError, sessions};

/// The longest name, the same as of the one taken from the first message.
const TITLE: usize = 80;
/// Folders offered again.
const RECENT: usize = 5;

/// Control characters, and those that make a name read as another.
fn disguises(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{061c}' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{feff}'
        )
        || ('\u{2028}'..='\u{202e}').contains(&c)
        || ('\u{2066}'..='\u{2069}').contains(&c)
}

impl Core {
    /// `false`: the name is empty, too long or has characters it may not.
    pub fn rename_session(&self, id: &SessionId, title: &str) -> Result<bool, CoreError> {
        let title = title.trim();
        if title.is_empty() || title.chars().count() > TITLE || title.chars().any(disguises) {
            return Ok(false);
        }
        sessions::rename(self.home()?, id, title)?;
        Ok(true)
    }

    pub fn pin_session(&self, id: &SessionId, pinned: bool) -> Result<(), CoreError> {
        Ok(sessions::flag(
            self.home()?,
            id,
            sessions::Flag::Pinned,
            pinned,
        )?)
    }

    /// Takes a session out of the list; its files stay.
    pub fn archive_session(&self, id: &SessionId) -> Result<(), CoreError> {
        Ok(sessions::flag(
            self.home()?,
            id,
            sessions::Flag::Archived,
            true,
        )?)
    }

    pub(crate) fn save_mode(&self, id: &SessionId, mode: PermissionMode) -> Result<(), CoreError> {
        Ok(sessions::set_mode(self.home()?, id, mode)?)
    }

    /// Removes the conversation, its place in the list and its prompt cache.
    /// The audit log and the copies it undoes from stay.
    pub fn delete_session(&self, id: &SessionId) -> Result<(), CoreError> {
        let home = self.home()?;
        // Nobody picks it up while it goes.
        let _one = self
            .inner
            .resuming
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        sessions::get(home, id)?;
        {
            let mut open = self.inner.sessions();
            if open.open.get(id).is_some_and(|s| s.turn.is_some()) {
                return Err(CoreError::Busy);
            }
            // Releases the lock on the transcript.
            open.open.remove(id);
        }
        {
            let mut slot = self
                .inner
                .slot
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if slot.as_ref() == Some(id) {
                *slot = None;
            }
        }
        Ok(sessions::delete(home, id)?)
    }

    /// A new session with the same folder, mode and conversation.
    pub fn fork_session(&self, id: &SessionId) -> Result<yai_protocol::Session, CoreError> {
        let home = self.home()?;
        let _one = self
            .inner
            .resuming
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let source = sessions::get(home, id)?;
        let open = {
            let open = self.inner.sessions();
            match open.open.get(id) {
                Some(session) if session.turn.is_some() => return Err(CoreError::Busy),
                session => session.map(|s| s.history.clone()),
            }
        };
        let history = match open {
            Some(history) => history,
            // In use by another program is said by the lock.
            None => sessions::Transcript::open(home, id)?.1,
        };
        let copy = sessions::new_session(
            self.new_id(),
            source.workspace,
            source.mode,
            source.language,
        );
        let mut transcript = sessions::Transcript::create(home, &copy)?;
        transcript.sync(&history)?;
        if let Some(title) = &source.title {
            sessions::rename(home, &copy.id, title)?;
        }
        Ok(sessions::get(home, &copy.id)?)
    }

    /// The folders of saved sessions that are still there, the latest first.
    pub fn recent_folders(&self) -> Result<Vec<PathBuf>, CoreError> {
        let home = self.home()?;
        let temporary = temporary_folders();
        // Test runs and scratch folders are nobody's project; unless Yai itself
        // lives in one, which only a test does.
        let scratch = |path: &Path| temporary.iter().any(|t| path.starts_with(t));
        let skip_scratch = !home.canonicalize().is_ok_and(|home| scratch(&home));
        let mut found = Vec::new();
        for folder in sessions::folders(home)? {
            let path = PathBuf::from(&folder);
            // A folder since replaced by a link would lead somewhere else.
            // Windows: saved either with or without the `\\?\` prefix.
            let real = path.canonicalize().ok();
            let plain = yai_tools::canonical(&path).ok();
            let same = real.as_ref() == Some(&path) || plain.as_ref() == Some(&path);
            let hidden = skip_scratch && real.is_some_and(|real| scratch(&real));
            if same && path.is_dir() && !hidden {
                found.extend(plain);
                if found.len() == RECENT {
                    break;
                }
            }
        }
        Ok(found)
    }
}

fn temporary_folders() -> Vec<PathBuf> {
    let mut all = vec![std::env::temp_dir()];
    if cfg!(unix) {
        all.push("/tmp".into());
    }
    all.iter().filter_map(|t| t.canonicalize().ok()).collect()
}
