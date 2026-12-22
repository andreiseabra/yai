//! Where a path written by the model may lead (`docs/plano/10-permissoes.md` §2).

use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};
use std::sync::PoisonError;

use crate::{ToolError, Workspace};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Access {
    Read,
    Write,
}

/// Where `yai-server` leaves its token, under Yai's folder: with it, the agent
/// could approve its own actions.
pub(crate) const SERVER_AUTH: &str = "server-auth";

/// Folders under the home directory with keys, passwords or browsing data.
pub(crate) const PRIVATE: &[&str] = &[
    ".ssh",
    ".gnupg",
    ".password-store",
    ".aws",
    ".netrc",
    ".config/gh",
    ".yai/credentials",
    ".yai/server-auth",
    ".yai/trusted.json",
    ".yai/mcp.json",
    ".yai/checkpoints",
    ".yai/audit.db",
    ".yai/audit.db-journal",
    ".mozilla",
    ".config/google-chrome",
    ".config/chromium",
    ".config/BraveSoftware",
    ".local/share/keyrings",
    "Library/Keychains",
    "Library/Cookies",
    "Library/Safari",
    "Library/Application Support/Google/Chrome",
    "Library/Application Support/Firefox",
    "Library/Application Support/BraveSoftware",
    "AppData/Local/Google/Chrome/User Data",
    "AppData/Local/Microsoft/Edge/User Data",
    "AppData/Local/BraveSoftware",
    "AppData/Roaming/Mozilla",
    "AppData/Roaming/Microsoft/Credentials",
];

/// Components with case folded, as some file systems ignore it. Going through
/// upper case also turns look-alikes such as `ſ` into the letter APFS sees.
fn parts(path: &Path) -> Vec<String> {
    path.components()
        .map(|part| {
            part.as_os_str()
                .to_string_lossy()
                .to_uppercase()
                .to_lowercase()
        })
        .collect()
}

pub(crate) fn is_private(path: &Path, home: &Path) -> bool {
    let (path, home) = (parts(path), parts(home));
    let Some(rest) = path.strip_prefix(&home[..]) else {
        return false;
    };
    PRIVATE.iter().any(|folder| {
        let folder: Vec<String> = folder.split('/').map(str::to_lowercase).collect();
        rest.starts_with(&folder)
    })
}

pub(crate) fn home() -> Option<PathBuf> {
    let home = std::env::home_dir()?;
    Some(canonical(&home).unwrap_or(home))
}

/// `.git` and Yai's own settings and hooks, at any depth.
fn is_protected(relative: &Path) -> bool {
    let parts = parts(relative);
    // Windows ignores trailing dots and spaces in a name.
    let parts: Vec<&str> = parts
        .iter()
        .map(|p| p.trim_end_matches(['.', ' ']))
        .collect();
    parts.contains(&".git")
        || parts.windows(2).any(|pair| {
            pair[0] == ".yai"
                && (matches!(pair[1], "hooks" | "skills" | "agents" | "mcp.json")
                    || (pair[1].starts_with("settings") && pair[1].ends_with(".json")))
        })
}

/// A Windows path to another machine or to a device. Merely looking one up can
/// connect to it and hand over the user's credentials.
#[cfg(any(windows, test))]
fn is_remote(path: &str) -> bool {
    let path = path.replace('/', r"\");
    let drive = path
        .strip_prefix(r"\\?\")
        .is_some_and(|rest| rest.chars().nth(1) == Some(':'));
    (path.starts_with(r"\\") && !drive) || path.starts_with(r"\??\")
}

/// Whether `path`, or a link on the way to it, leaves this machine. Checked
/// before anything touches the path. A workspace on a share may use that share.
#[cfg(windows)]
fn leaves_machine(path: &Path, root: &Path, links: usize) -> bool {
    // The share a workspace is on was chosen by the user; links in it were not.
    let ours = |path: &Path| path.starts_with(root);
    if !ours(path) && is_remote(&path.to_string_lossy()) {
        return true;
    }
    let mut walked = PathBuf::new();
    for part in path.components() {
        walked.push(part);
        // A bare `\\host\share` above the root is not looked up.
        if (ours(&walked) || !is_remote(&walked.to_string_lossy()))
            && let Ok(target) = std::fs::read_link(&walked)
        {
            let target = match walked.parent() {
                Some(folder) => folder.join(&target),
                None => target,
            };
            if links == 0 || leaves_machine(&target, root, links - 1) {
                return true;
            }
        }
    }
    false
}

#[cfg(not(windows))]
fn leaves_machine(_: &Path, _: &Path, _: usize) -> bool {
    false
}

/// Whether `path` holds keys, passwords or browsing data.
pub fn is_private_path(path: &Path) -> bool {
    // `canonicalize` on Windows gives the `\\?\` form, which `home` is not in.
    home().is_some_and(|home| is_private(&plain(path.to_owned()), &home))
}

/// Whether `relative`, inside a workspace, is `.git` or Yai's settings or hooks.
pub fn is_protected_path(relative: &Path) -> bool {
    is_protected(relative)
}

/// Windows shells and prefix comparisons do not take the `\\?\` form.
pub(crate) fn plain(path: PathBuf) -> PathBuf {
    match path.to_str().and_then(|p| p.strip_prefix(r"\\?\")) {
        Some(rest) if cfg!(windows) && !rest.starts_with("UNC\\") => PathBuf::from(rest),
        _ => path,
    }
}

pub(crate) fn canonical(path: &Path) -> std::io::Result<PathBuf> {
    path.canonicalize().map(plain)
}

/// Whether writing to `real` changes `.git`, settings or hooks of the workspace
/// through the other name a link gives them.
fn is_linked_to_protected(root: &Path, real: &Path) -> bool {
    let follow = |path: PathBuf| {
        canonical(&path).ok().or_else(|| {
            // Still protected if the link points to something not created yet.
            let target = std::fs::read_link(&path).ok()?;
            Some(path.parent()?.join(target))
        })
    };
    let under = |folder: PathBuf| follow(folder).is_some_and(|folder| real.starts_with(folder));
    let yai = root.join(".yai");
    if under(root.join(".git")) || under(yai.join("hooks")) {
        return true;
    }
    if let Some(folder) = follow(yai.clone())
        && let Ok(inside) = real.strip_prefix(folder)
        && is_protected(&Path::new(".yai").join(inside))
    {
        return true;
    }
    std::fs::read_dir(&yai).is_ok_and(|entries| {
        entries.filter_map(Result::ok).any(|entry| {
            let name = Path::new(".yai").join(entry.file_name());
            is_protected(&name) && under(entry.path())
        })
    })
}

/// The real location of `path`, which may not exist yet: links and `..` are
/// followed in the part that does. `None` when that cannot be known.
pub(crate) fn real(path: &Path) -> Option<PathBuf> {
    let mut existing = path;
    let mut missing = Vec::new();
    loop {
        match canonical(existing) {
            Ok(mut found) => {
                found.extend(missing.iter().rev());
                return Some(found);
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {
                // A dangling link leads wherever it says, so it is not "missing".
                if existing.is_symlink() {
                    return None;
                }
                // `..` after something that does not exist has no meaning.
                let Some(Component::Normal(name)) = existing.components().next_back() else {
                    return None;
                };
                missing.push(name.to_owned());
                existing = existing.parent()?;
            }
            Err(_) => return None,
        }
    }
}

impl Workspace {
    /// Where `path` really leads, if the model may use it that way.
    pub(crate) fn resolve(&self, path: &str, access: Access) -> Result<PathBuf, ToolError> {
        let outside = || {
            ToolError(format!(
                "{path} is outside the workspace; only files inside it can be used"
            ))
        };
        let asked = self.root.join(path);
        if leaves_machine(&asked, &self.root, 8) {
            return Err(outside());
        }
        let real = real(&asked).ok_or_else(outside)?;
        if home().is_some_and(|home| is_private(&real, &home)) {
            return Err(ToolError(format!(
                "{path} holds keys, passwords or browsing data and is never used"
            )));
        }
        // The full output of a command is kept outside the project.
        if access == Access::Read && self.is_command_log(&real) {
            return Ok(real);
        }
        let relative = real.strip_prefix(&self.root).map_err(|_| outside())?;
        // A colon names a hidden stream of a file on Windows.
        if cfg!(windows) && relative.to_string_lossy().contains(':') {
            return Err(outside());
        }
        // Before the rules: it is Yai's, whatever they say.
        if self.is_server_auth(&real) {
            return Err(ToolError(format!("{path} belongs to Yai and is protected")));
        }
        if access == Access::Read && self.is_denied(&real) {
            return Err(ToolError(format!(
                "reading {path} is denied by a permission rule"
            )));
        }
        // Yai's folder may sit inside the project under any name (`YAI_HOME`).
        if self.is_yai_state(&real, access) {
            return Err(ToolError(format!("{path} belongs to Yai and is protected")));
        }
        // By the name asked for, by where it leads and by what links there.
        if access == Access::Write
            && (is_protected(Path::new(path))
                || is_protected(relative)
                || is_linked_to_protected(&self.root, &real))
        {
            return Err(ToolError(format!(
                "{path} is protected: the agent does not change .git or Yai's settings and hooks"
            )));
        }
        Ok(real)
    }

    /// The server's token, wherever Yai's folder is.
    pub(crate) fn is_server_auth(&self, real: &Path) -> bool {
        self.home.as_ref().is_some_and(|home| {
            let home = canonical(home).unwrap_or_else(|_| home.clone());
            parts(real).starts_with(&parts(&home.join(SERVER_AUTH)))
        })
    }

    /// Approvals and settings in Yai's own folder.
    fn is_yai_state(&self, real: &Path, access: Access) -> bool {
        let Some(home) = self.home.as_ref().and_then(|home| canonical(home).ok()) else {
            return false;
        };
        let Ok(inside) = real.strip_prefix(&home) else {
            return false;
        };
        let name = inside.to_string_lossy().to_ascii_lowercase();
        name == "trusted.json"
            || name.starts_with("audit.db")
            || name.starts_with("checkpoints")
            || (access == Access::Write && name.starts_with("settings") && name.ends_with(".json"))
    }

    fn is_command_log(&self, path: &Path) -> bool {
        self.logs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .any(|log| canonical(log.path()).is_ok_and(|log| log == path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network_and_device_paths_are_recognized() {
        for path in [
            r"\\host\share\x",
            "//host/share/x",
            r"\\?\UNC\host\share",
            r"\\.\pipe\x",
            r"\??\UNC\h\s",
        ] {
            assert!(is_remote(path), "{path}");
        }
        for path in [r"C:\code\a.rs", "src/a.rs", r"\\?\C:\code", r"\code\a.rs"] {
            assert!(!is_remote(path), "{path}");
        }
    }

    #[test]
    fn keys_and_browser_data_are_private() {
        let home = Path::new("/home/me");
        for path in [
            ".ssh/id_rsa",
            ".SSH/config",
            ".yai/credentials",
            ".yai/checkpoints",
            ".aws/credentials",
            ".netrc",
            ".config/gh/hosts.yml",
            ".mozilla/x",
            "Library/Keychains/a",
        ] {
            assert!(is_private(&home.join(path), home), "{path}");
        }
        for path in [
            "project/.ssh_notes",
            ".yai/models/x",
            "code/main.rs",
            ".sshx",
        ] {
            assert!(!is_private(&home.join(path), home), "{path}");
        }
        assert!(!is_private(Path::new("/srv/.ssh"), home));
    }
}
