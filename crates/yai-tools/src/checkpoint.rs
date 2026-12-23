//! A copy of each file before the agent changes it, so it can be put back.
//!
//! Kept outside the project, in Yai's own folder (`checkpoints/<project>`), so
//! that a cloned repository cannot bring copies of its own: `N.bak` holds the
//! old content and `N.json` says what it was.

use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::PoisonError;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::confine::Access;
use crate::edit::replace;
use crate::{ToolError, Workspace};

/// One change that can be undone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checkpoint {
    pub id: u64,
    /// The file, relative to the workspace.
    pub path: String,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    /// The session that made the change.
    session: String,
    path: String,
    existed: bool,
    /// Hash of what the agent wrote, to notice later work by others.
    after: Option<[u8; 32]>,
    /// Permission bits of the old file, on Unix.
    mode: Option<u32>,
    /// Folders the change had to create, deepest first.
    folders: Vec<String>,
}

fn hash(content: &[u8]) -> [u8; 32] {
    Sha256::digest(content).into()
}

/// Where this project's copies go: under `home`, named after the project's path.
pub(crate) fn folder(home: &Path, root: &Path) -> PathBuf {
    let name: String = hash(root.as_os_str().as_encoded_bytes())
        .iter()
        .take(12)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    home.join("checkpoints").join(name)
}

/// Yai's own folder: `YAI_HOME`, or [`user_home`].
pub(crate) fn default_home() -> Option<PathBuf> {
    std::env::var_os("YAI_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(user_home)
}

/// `.yai` in the home directory; for a test program, a temporary folder, so
/// that no test writes into the user's own.
pub fn user_home() -> Option<PathBuf> {
    // Cargo ends the name of a test program, and of no other, in a hash.
    let test = cfg!(debug_assertions)
        && std::env::current_exe().is_ok_and(|exe| {
            exe.file_stem()
                .and_then(|name| name.to_str()?.rsplit_once('-'))
                .is_some_and(|(_, hash)| {
                    hash.len() == 16 && hash.bytes().all(|b| b.is_ascii_hexdigit())
                })
        });
    match test {
        true => Some(std::env::temp_dir().join(format!("yai-test-home-{}", std::process::id()))),
        false => Some(std::env::home_dir()?.join(".yai")),
    }
}

/// Creates the folder, private to the user, and locks it against other sessions
/// until the returned file is dropped.
pub(crate) fn lock(folder: &Path) -> io::Result<File> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(folder)?;
    let file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(folder.join("lock"))?;
    file.lock()?;
    Ok(file)
}

/// A copy that is a link would have us read whatever it points to.
fn read_copy(path: &Path) -> io::Result<Vec<u8>> {
    if !fs::symlink_metadata(path)?.is_file() {
        return Err(io::Error::other("a copy is not a regular file"));
    }
    fs::read(path)
}

/// Private to the user: it holds copies of the project's files.
fn create(path: &Path, content: &[u8]) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path)?;
    file.write_all(content)?;
    file.sync_all()
}

fn ids(folder: &Path) -> io::Result<Vec<u64>> {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut ids = Vec::new();
    for entry in entries {
        let path = entry?.path();
        if path.extension().is_some_and(|e| e == "json")
            && let Some(id) = path.file_stem().and_then(|s| s.to_str()?.parse().ok())
        {
            ids.push(id);
        }
    }
    ids.sort_unstable();
    Ok(ids)
}

fn load(folder: &Path, id: u64) -> io::Result<Entry> {
    let bytes = read_copy(&folder.join(format!("{id}.json")))?;
    serde_json::from_slice(&bytes).map_err(io::Error::from)
}

/// Keeps what `path` holds now, before `after` replaces it. Returns the number
/// of the checkpoint.
pub(crate) fn record(
    folder: &Path,
    session: &str,
    root: &Path,
    path: &Path,
    before: Option<&str>,
    after: &str,
) -> io::Result<u64> {
    let slashed = |path: &Path| {
        let relative = path.strip_prefix(root).map_err(io::Error::other)?;
        let parts: Option<Vec<_>> = relative.iter().map(|part| part.to_str()).collect();
        parts
            .map(|parts| parts.join("/"))
            .ok_or_else(|| io::Error::other("the path is not valid UTF-8"))
    };
    #[cfg(unix)]
    let mode = fs::metadata(path)
        .ok()
        .map(|meta| std::os::unix::fs::PermissionsExt::mode(&meta.permissions()));
    #[cfg(not(unix))]
    let mode = None;
    let entry = Entry {
        session: session.to_owned(),
        mode,
        path: slashed(path)?,
        existed: before.is_some(),
        after: Some(hash(after.as_bytes())),
        folders: path
            .ancestors()
            .skip(1)
            .take_while(|folder| *folder != root && !folder.exists())
            .map(slashed)
            .collect::<io::Result<_>>()?,
    };
    let next = |id: u64| {
        id.checked_add(1)
            .ok_or_else(|| io::Error::other("no checkpoint numbers left"))
    };
    // A number is never used twice, so that whoever kept one (the audit log)
    // cannot undo a later change by it.
    let counter = folder.join("last");
    let used = match read_copy(&counter) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).trim().parse().unwrap_or(0),
        Err(error) if error.kind() == ErrorKind::NotFound => 0,
        Err(error) => return Err(error),
    };
    let mut id = next(ids(folder)?.last().copied().unwrap_or(0).max(used))?;
    // Another session may be taking the same number.
    loop {
        match create(
            &folder.join(format!("{id}.bak")),
            before.unwrap_or_default().as_bytes(),
        ) {
            Ok(()) => break,
            Err(error) if error.kind() == ErrorKind::AlreadyExists => id = next(id)?,
            Err(error) => return Err(error),
        }
    }
    // The checkpoint exists once its description does.
    let temporary = folder.join(format!("{id}.tmp"));
    create(&temporary, &serde_json::to_vec(&entry)?)?;
    let _ = fs::remove_file(&counter);
    create(&counter, id.to_string().as_bytes())?;
    fs::rename(temporary, folder.join(format!("{id}.json")))?;
    Ok(id)
}

/// Removes a checkpoint: it was applied, or its change never happened.
pub(crate) fn discard(folder: &Path, id: u64) -> io::Result<()> {
    for extension in ["json", "bak"] {
        fs::remove_file(folder.join(format!("{id}.{extension}")))?;
    }
    Ok(())
}

/// A checkpoint ready to be applied.
struct Undo {
    id: u64,
    entry: Entry,
    path: PathBuf,
    before: Option<Vec<u8>>,
}

impl Workspace {
    /// The changes that can be undone, oldest first.
    pub fn checkpoints(&self) -> Result<Vec<Checkpoint>, ToolError> {
        let failed = |e: io::Error| ToolError(format!("could not list the checkpoints: {e}"));
        let folder = self.copies().map_err(failed)?;
        Ok(ids(&folder)
            .map_err(failed)?
            .into_iter()
            // One damaged entry does not hide the others.
            .filter_map(|id| {
                let path = load(&folder, id).ok()?.path;
                Some(Checkpoint { id, path })
            })
            .collect())
    }

    /// The changes of this session, oldest first.
    pub fn own_checkpoints(&self) -> Result<Vec<Checkpoint>, ToolError> {
        let all = self.checkpoints()?;
        let folder = self
            .copies()
            .map_err(|e| ToolError(format!("could not list the checkpoints: {e}")))?;
        Ok(all
            .into_iter()
            .filter(|c| load(&folder, c.id).is_ok_and(|e| *e.session == *self.session))
            .collect())
    }

    /// The folder for this project's copies.
    pub(crate) fn copies(&self) -> io::Result<PathBuf> {
        let home = self
            .home
            .as_deref()
            .ok_or_else(|| io::Error::other("there is no home directory"))?;
        Ok(folder(home, &self.root))
    }

    /// Puts the files back as they were before change `id`, undoing it and every
    /// later one of the same session. Refuses if someone else changed them
    /// since, unless `force`. Returns the files restored.
    pub fn undo_to(&self, id: u64, force: bool) -> Result<Vec<String>, ToolError> {
        let failed = |e: io::Error| ToolError(format!("could not undo: {e}"));
        let _writing = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        let folder = self.copies().map_err(failed)?;
        let _lock = lock(&folder).map_err(failed)?;
        let ids = ids(&folder).map_err(failed)?;
        if !ids.contains(&id) {
            return Err(ToolError(format!("there is no checkpoint {id}")));
        }
        let session = load(&folder, id).map_err(failed)?.session;
        // Newest first, and everything is checked before anything is touched.
        let mut undos = Vec::new();
        for &id in ids.iter().rev().take_while(|&&other| other >= id) {
            let entry = load(&folder, id).map_err(failed)?;
            if entry.session != session {
                continue;
            }
            // The description is a file: it gets no more trust than the model.
            let path = self.resolve(&entry.path, Access::Write)?;
            let before = if entry.existed {
                Some(read_copy(&folder.join(format!("{id}.bak"))).map_err(failed)?)
            } else {
                None
            };
            undos.push(Undo {
                id,
                entry,
                path,
                before,
            });
        }
        if !force {
            self.check_untouched(&undos)?;
        }

        let mut restored: Vec<String> = Vec::new();
        for undo in &undos {
            let stopped = |e: io::Error| {
                ToolError(format!(
                    "could not undo {}: {e}; already restored: {}",
                    undo.entry.path,
                    restored.join(", ")
                ))
            };
            match &undo.before {
                Some(content) => replace(&undo.path, None, content, undo.entry.mode),
                None => match fs::remove_file(&undo.path) {
                    Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
                    _ => Ok(()),
                },
            }
            .map_err(stopped)?;
            for made in &undo.entry.folders {
                // Only if nothing else was put there.
                if let Ok(made) = self.resolve(made, Access::Write) {
                    let _ = fs::remove_dir(made);
                }
            }
            self.forget(&undo.path);
            discard(&folder, undo.id).map_err(stopped)?;
            restored.push(undo.entry.path.clone());
        }
        restored.sort();
        restored.dedup();
        Ok(restored)
    }

    /// Each file must hold what the agent left there, all the way back.
    fn check_untouched(&self, undos: &[Undo]) -> Result<(), ToolError> {
        let mut expected: Vec<(&Path, Option<[u8; 32]>)> = Vec::new();
        let mut changed = Vec::new();
        for undo in undos {
            let before = undo.before.as_deref().map(hash);
            let known = expected.iter_mut().find(|(path, _)| *path == undo.path);
            let intact = match &known {
                // An older change must have left what the newer one found.
                Some((_, found)) => *found == undo.entry.after,
                None => {
                    // A file that cannot be read is not the same as none.
                    let now = match fs::read(&undo.path) {
                        Ok(bytes) => Some(Some(hash(&bytes))),
                        Err(error) if error.kind() == ErrorKind::NotFound => Some(None),
                        Err(_) => None,
                    };
                    // `before` when the change was recorded but never written.
                    now.is_some_and(|now| now == undo.entry.after || now == before)
                }
            };
            if !intact && !changed.contains(&undo.entry.path) {
                changed.push(undo.entry.path.clone());
            }
            match known {
                Some(known) => known.1 = before,
                None => expected.push((&undo.path, before)),
            }
        }
        if changed.is_empty() {
            return Ok(());
        }
        Err(ToolError(format!(
            "not undone: {} changed after the agent wrote; undoing would lose that work",
            changed.join(", ")
        )))
    }
}
