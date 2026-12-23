//! What a session is working with, for the app's activity panel. Reading it
//! starts nothing and accepts nothing: files and what was already done.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use yai_protocol::{ActivityFolder, Connector, ConnectorState, Role, SessionActivity, SessionId};

use crate::{Core, CoreError, agent, audit, extensions, memory, sessions};

/// Actions of the audit log looked at, and files named from them.
const ACTIONS: usize = 1_000;
const OUTPUTS: usize = 50;
/// Of `HEAD` or a `.git` file: far more than either needs.
const GIT: u64 = 4 * 1024;

/// The start of a regular file, as text.
fn line_of(path: &Path) -> Option<String> {
    if !fs::metadata(path).ok()?.is_file() {
        return None;
    }
    let mut text = String::new();
    fs::File::open(path)
        .ok()?
        .take(GIT)
        .read_to_string(&mut text)
        .ok()?;
    Some(text.lines().next()?.trim().to_owned())
}

/// Whether a path names another machine (`\\\\host`, `//host`): looking at it
/// would reach out to it, and on Windows sign in to it.
fn remote(path: &str) -> bool {
    let mut chars = path.chars();
    let mut slash = || matches!(chars.next(), Some('/' | '\\'));
    slash() && slash()
}

/// The branch checked out in `root`, or the short commit when there is none.
/// Read from git's own files: no program of the folder is run.
fn branch(root: &Path) -> Option<String> {
    let dot = root.join(".git");
    // A worktree or a submodule has a file that says where its folder is.
    let git = match dot.is_dir() {
        true => dot,
        false => {
            let line = line_of(&dot)?;
            let named = line.strip_prefix("gitdir: ")?;
            if remote(named) {
                return None;
            }
            root.join(named)
        }
    };
    let head = line_of(&git.join("HEAD"))?;
    match head.strip_prefix("ref: refs/heads/") {
        Some(name) => {
            let name = yai_ext::skills::visible(name);
            Some(name.chars().take(200).collect())
        }
        // Only a commit: nothing else of whatever the file holds goes out.
        None => (head.len() >= 40 && head.chars().all(|c| c.is_ascii_hexdigit()))
            .then(|| head[..7].to_owned()),
    }
}

/// A path as people write it: without the `\\?\` Windows puts before a
/// canonical one.
fn plain(path: &str) -> String {
    if let Some(share) = path.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{share}");
    }
    path.strip_prefix(r"\\?\").unwrap_or(path).to_owned()
}

fn folder(root: &Path) -> ActivityFolder {
    let path = plain(&root.to_string_lossy());
    let name = root
        .file_name()
        .map_or_else(|| path.clone(), |name| name.to_string_lossy().into_owned());
    ActivityFolder { name, path }
}

impl Core {
    /// What the session is working with; without one, what `selected`, a
    /// folder the user has open, would give a session.
    pub fn activity(
        &self,
        session: Option<&SessionId>,
        selected: Option<&Path>,
    ) -> Result<SessionActivity, CoreError> {
        let mut found = SessionActivity::default();
        let mut project: Option<Arc<agent::Project>> = None;
        let mut root: Option<PathBuf> = selected.map(Path::to_owned);
        let mut prompt: Option<String> = None;
        if let Some(id) = session {
            let open = self.inner.with(id, |session| {
                let system = session.history.first().filter(|m| m.role == Role::System);
                (
                    session.project.clone(),
                    system.map(|message| message.content.clone()),
                )
            });
            match open {
                Ok((open, system)) => {
                    root = open.as_ref().map(|p| p.root().to_owned());
                    project = open;
                    prompt = system;
                }
                Err(_) => {
                    let home = self.home()?;
                    let saved = sessions::get(home, id)?;
                    root = Some(PathBuf::from(saved.workspace));
                    prompt = sessions::prompt(home, id)?;
                }
            }
            found.outputs = self.outputs(id)?;
        }
        if let Some(prompt) = prompt {
            (found.instructions, found.memory) = memory::loaded(&prompt);
        }
        let home = self.home()?;
        let configured = extensions::configured(home, root.as_deref());
        for server in configured.servers {
            let name = server.item.0;
            let state = match (server.waiting, &project) {
                (true, _) => ConnectorState::Waiting,
                (false, Some(project)) => match project.connected(&name) {
                    Some(true) => ConnectorState::Connected,
                    Some(false) => ConnectorState::Failed,
                    None => ConnectorState::Configured,
                },
                (false, None) => ConnectorState::Configured,
            };
            found.connectors.push(Connector {
                name: yai_ext::skills::visible(&name),
                state,
            });
        }
        if let Some(root) = root {
            found.branch = branch(&root);
            found.folder = Some(folder(&root));
        }
        Ok(found)
    }

    /// The files the session's tools changed, the latest first.
    fn outputs(&self, id: &SessionId) -> Result<Vec<String>, CoreError> {
        let filter = audit::Filter {
            session: Some(id.0.clone()),
            outcome: Some("ok".into()),
            limit: ACTIONS,
            ..audit::Filter::default()
        };
        let actions = audit::list(self.home()?, &filter)
            .map_err(|error| CoreError::Project(error.to_string()))?;
        let mut files: Vec<String> = Vec::new();
        for path in actions.into_iter().rev().filter_map(|action| action.path) {
            let path = path.replace('\\', "/");
            if !Path::new(&path).is_absolute() && !files.contains(&path) {
                files.push(path);
                if files.len() == OUTPUTS {
                    break;
                }
            }
        }
        Ok(files)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_branch_is_read_from_gits_files() {
        let base = std::env::temp_dir().join(format!("yai-branch-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let (root, git) = (base.join("project"), base.join("elsewhere"));
        fs::create_dir_all(root.join(".git")).expect("dir");
        fs::create_dir_all(&git).expect("dir");
        assert_eq!(branch(&root), None);
        fs::write(root.join(".git/HEAD"), "ref: refs/heads/feat/x\n").expect("write");
        assert_eq!(branch(&root).as_deref(), Some("feat/x"));
        fs::write(root.join(".git/HEAD"), "0123456789".repeat(4)).expect("write");
        assert_eq!(branch(&root).as_deref(), Some("0123456"));
        fs::write(root.join(".git/HEAD"), "TOKEN=abc").expect("write");
        assert_eq!(branch(&root), None);
        fs::remove_dir_all(root.join(".git")).expect("remove");
        fs::write(git.join("HEAD"), "ref: refs/heads/tree").expect("write");
        fs::write(root.join(".git"), "gitdir: ../elsewhere\n").expect("write");
        assert_eq!(branch(&root).as_deref(), Some("tree"));
        // A share of another machine is not reached for.
        for away in [r"\\host\share", "//host/share", r"\/host", r"\\?\UNC\h\s"] {
            assert!(remote(away), "{away}");
        }
        assert!(!remote("../elsewhere") && !remote(r"C:\repo") && !remote("/repo"));
    }

    #[test]
    fn windows_canonical_paths_lose_their_prefix() {
        assert_eq!(plain(r"\\?\C:\a\b"), r"C:\a\b");
        assert_eq!(plain(r"\\?\UNC\server\share"), r"\\server\share");
        assert_eq!(plain("/home/a"), "/home/a");
    }
}
