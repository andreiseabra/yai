//! The hooks and MCP servers there are, and accepting those a folder brings
//! (`docs/plano/04-agente.md` §9 and §10). The same trust rules as a session.

use std::path::Path;

use sha2::{Digest, Sha256};
use yai_ext::hooks::{Event, Hook};
use yai_mcp::ServerConfig;

use crate::mask;
use crate::permissions::{self, PermissionError};

/// Past this a thing is read in its file, not accepted from a screen.
const LONGEST: usize = 2_000;
/// Most of a file of the folder's that a command names.
const NAMED: u64 = 10 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct Listed<T> {
    pub item: T,
    pub of_project: bool,
    /// The folder's, not accepted yet.
    pub waiting: bool,
    /// What [`accept`] takes, for a waiting one that can be shown whole.
    pub id: Option<String>,
}

#[derive(Debug, Default)]
pub struct Configured {
    pub hooks: Vec<Listed<(Event, Hook)>>,
    pub servers: Vec<Listed<(String, ServerConfig)>>,
    /// Files that could not be read.
    pub problems: Vec<String>,
}

fn hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// What `asked` is accepted by: itself and the files of the folder that its
/// words name, as they are now. Nothing when one is too large to be read.
fn digest(asked: &str, folder: &Path, words: &[&str]) -> Option<String> {
    let root = folder.canonicalize().ok()?;
    let apart =
        |c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '|' | ';' | '&' | '<' | '>' | '=');
    let mut all = asked.to_owned();
    for word in words.iter().flat_map(|text| text.split(apart)) {
        let Ok(path) = root.join(word).canonicalize() else {
            continue;
        };
        let Ok(about) = path.metadata() else {
            continue;
        };
        if word.is_empty() || !path.starts_with(&root) || !about.is_file() {
            continue;
        }
        if about.len() > NAMED {
            return None;
        }
        let content = std::fs::read(&path).ok()?;
        all.push_str(&format!("\0{word}\0{}", hex(&content)));
    }
    Some(hex(all.as_bytes()))
}

/// The user's hooks and servers, then the folder's.
pub fn configured(home: &Path, folder: Option<&Path>) -> Configured {
    let mut found = Configured::default();
    // The user's own folder, seen as a project, is already theirs.
    let project =
        folder.filter(|folder| folder.join(".yai").canonicalize().ok() != home.canonicalize().ok());
    // Without knowing what was accepted, the folder's all wait.
    let waiting = project.map(|folder| permissions::pending(folder, home));
    let waiting = match waiting {
        Some(Err(error)) => {
            found.problems.push(error.to_string());
            None
        }
        Some(Ok(waiting)) => Some(waiting),
        None => None,
    };
    // `whole`: all of it can be put on a screen, nothing masked or left out.
    let entry = |asked: &str, of_project: bool, whole: bool, words: &[&str]| {
        let waits = of_project
            && waiting
                .as_ref()
                .is_none_or(|w| w.iter().any(|a| a == asked));
        let readable = waiting.is_some() && asked.chars().count() <= LONGEST;
        let id = project
            .filter(|_| waits && readable && whole)
            .and_then(|folder| digest(asked, folder, words));
        (waits, id)
    };
    let mut files = vec![(home.join("settings.json"), false)];
    let mut servers = vec![(home.join("mcp.json"), false)];
    if let Some(folder) = project {
        let yai = folder.join(".yai");
        files.push((yai.join("settings.json"), true));
        files.push((yai.join("settings.local.json"), true));
        servers.push((yai.join("mcp.json"), true));
    }
    for (path, of_project) in files {
        let settings = match project.filter(|_| of_project) {
            Some(folder) => permissions::read_project(folder, &path),
            None => permissions::read_settings(&path),
        };
        let declared = settings
            .map_err(|error| error.to_string())
            .and_then(|settings| {
                // Not the error: it can quote a command, and those may hold keys.
                yai_ext::hooks::declared(&settings)
                    .map_err(|_| format!("{}: its hooks could not be read", path.display()))
            });
        match declared {
            Err(error) => found.problems.push(error),
            Ok(declared) => {
                for (event, hook) in declared {
                    let asked = yai_ext::hooks::approval(event, &hook);
                    let whole = mask::command(&hook.command) == hook.command;
                    let (waiting, id) = entry(&asked, of_project, whole, &[&hook.command]);
                    found.hooks.push(Listed {
                        item: (event, hook),
                        of_project,
                        waiting,
                        id,
                    });
                }
            }
        }
    }
    for (path, of_project) in servers {
        let read = match project.filter(|_| of_project) {
            Some(folder) => permissions::project_servers(folder, &path),
            None => yai_mcp::read(&path).map_err(|error| error.to_string()),
        };
        match read {
            // Not the error: it can quote a value, and those hold keys.
            Err(_) => found.problems.push(format!(
                "{}: could not be read; check it with `yai mcp list`",
                path.display()
            )),
            Ok(servers) => {
                for (name, server) in servers {
                    let asked = crate::mcp::approval(&name, &server);
                    let whole = server.env.is_empty()
                        && server.headers.is_empty()
                        && server.url.as_deref().is_none_or(|u| mask::url(u) == u)
                        && mask::args(&server.args) == server.args;
                    let command = server.command.as_deref().unwrap_or_default();
                    let words: Vec<&str> = std::iter::once(command)
                        .chain(server.args.iter().map(String::as_str))
                        .collect();
                    let (waiting, id) = entry(&asked, of_project, whole, &words);
                    found.servers.push(Listed {
                        item: (name, server),
                        of_project,
                        waiting,
                        id,
                    });
                }
            }
        }
    }
    found
}

/// Accepts the one thing of the folder's whose id this is, as it is now.
/// False when there is none: it changed, or was already accepted.
pub fn accept(home: &Path, folder: &Path, id: &str) -> Result<bool, PermissionError> {
    let found = configured(home, Some(folder));
    let is = |other: &Option<String>| other.as_deref() == Some(id);
    // Only a hook or a server that is listed: never a permission rule.
    let hooks = found.hooks.iter().filter(|h| is(&h.id));
    let servers = found.servers.iter().filter(|s| is(&s.id));
    let asked = hooks
        .map(|h| yai_ext::hooks::approval(h.item.0, &h.item.1))
        .chain(servers.map(|s| crate::mcp::approval(&s.item.0, &s.item.1)))
        .next();
    match asked {
        Some(asked) => permissions::approve(folder, home, &[asked]).map(|()| true),
        None => Ok(false),
    }
}
