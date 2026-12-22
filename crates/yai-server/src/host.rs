//! Starting, finding and ending the `yai-server` behind the app.
//!
//! By default the server is the app's: it holds the write end of the server's
//! standard input, and the system closes it however the app ends. A server told
//! to stay in the background is found again through `<home>/app/server-url`,
//! and only trusted after proving it has the token.

use std::io;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::{Child, Command};

use crate::client::{ConnectError, Remote};
use yai_protocol::Health;

/// How long a new server has to say its address.
const ADDRESS_WITHIN: Duration = Duration::from_secs(30);
/// How long the server has to leave before being killed.
const LEAVE_WITHIN: Duration = Duration::from_secs(12);
/// How long a running server has to answer a request to leave.
const ASK_WITHIN: Duration = Duration::from_secs(3);
const MAX_LOG_BYTES: u64 = 10 << 20;

#[derive(Debug, thiserror::Error)]
pub enum HostError {
    #[error("could not run the server: {0}")]
    Spawn(io::Error),
    #[error("the server did not start; see {0}")]
    NoAddress(PathBuf),
    #[error(transparent)]
    Connect(#[from] ConnectError),
}

/// Yai's folder: `YAI_HOME`, or `.yai` in the user's home.
pub fn default_home() -> Option<PathBuf> {
    std::env::var_os("YAI_HOME")
        .map(PathBuf::from)
        .filter(|folder| folder.is_absolute())
        .or_else(|| Some(std::env::home_dir()?.join(".yai")))
}

/// The server binary that ships beside this program.
pub fn server_beside(program: &Path) -> PathBuf {
    program.with_file_name(format!("yai-server{}", std::env::consts::EXE_SUFFIX))
}

/// Where the server left in the background says it is. It writes it.
pub(crate) fn url_file(home: &Path) -> PathBuf {
    home.join("app").join("server-url")
}

/// The server in use. Dropping it closes the pipe of a server of our own.
pub struct Hosted {
    /// Absent once it stopped answering: the token is never sent there again.
    remote: Option<Remote>,
    /// Absent when the server was already running.
    child: Option<Child>,
    keep: bool,
}

impl Hosted {
    /// Uses the server left in the background, or starts one. With `keep` the
    /// new one stays after [`Self::stop`].
    pub async fn start(program: &Path, home: &Path, keep: bool) -> Result<Self, HostError> {
        if let Some(remote) = running(home).await {
            return Ok(Self {
                remote: Some(remote),
                child: None,
                keep,
            });
        }
        let log = home.join("logs").join("app-server.log");
        let mut command = Command::new(program);
        command
            .arg(if keep {
                "--background"
            } else {
                "--parent-pipe"
            })
            .env("YAI_HOME", home)
            .stdin(if keep { Stdio::null() } else { Stdio::piped() })
            .stdout(Stdio::piped())
            .stderr(open_log(&log).map_err(HostError::Spawn)?);
        apart(&mut command, keep);
        let mut child = command.spawn().map_err(HostError::Spawn)?;
        let connected = match first_line(&mut child).await {
            Some(url) => Remote::connect(&url, home).await.map_err(HostError::from),
            None => Err(HostError::NoAddress(log.clone())),
        };
        let remote = match connected {
            Ok(remote) => remote,
            Err(error) => {
                let _ = child.kill().await;
                // Another app may have started the one that stays: use it.
                if keep && let Some(remote) = awaited(home).await {
                    return Ok(Self {
                        remote: Some(remote),
                        child: None,
                        keep,
                    });
                }
                return Err(error);
            }
        };
        Ok(Self {
            remote: Some(remote),
            child: Some(child),
            keep,
        })
    }

    /// The process id of a server started here.
    pub fn pid(&self) -> Option<u32> {
        self.child.as_ref().and_then(Child::id)
    }

    /// Absent once the server stopped answering.
    pub fn remote(&self) -> Option<Remote> {
        self.remote.clone()
    }

    /// Asks the server about itself. After one failure it is given up for good.
    pub async fn health(&mut self) -> Result<Health, String> {
        if self.exited() {
            self.remote = None;
        }
        let Some(remote) = &self.remote else {
            return Err("the server stopped".into());
        };
        match remote.check().await {
            Ok(health) => Ok(health),
            Err(error) => {
                self.remote = None;
                Err(error.to_string())
            }
        }
    }

    /// Whether a server started here has ended.
    pub fn exited(&mut self) -> bool {
        self.child
            .as_mut()
            .is_some_and(|child| !matches!(child.try_wait(), Ok(None)))
    }

    /// What closing the app does: ends the server, unless it is to be kept.
    pub async fn stop(mut self) {
        if self.keep {
            return;
        }
        let pipe = self.child.as_mut().and_then(|child| child.stdin.take());
        let owned = pipe.is_some();
        drop(pipe);
        if !owned && let Some(remote) = self.remote.take() {
            // Left in the background before: it has no pipe to us. The token
            // goes only to what still proves it has it.
            let asked = tokio::time::timeout(ASK_WITHIN, async {
                if remote.check().await.is_ok() {
                    let _ = remote.stop_server().await;
                }
            });
            let _ = asked.await;
        }
        if let Some(mut child) = self.child.take()
            && tokio::time::timeout(LEAVE_WITHIN, child.wait())
                .await
                .is_err()
        {
            let _ = child.kill().await;
        }
    }
}

/// Waits for a server another app is starting to say where it is.
async fn awaited(home: &Path) -> Option<Remote> {
    for _ in 0..100 {
        if let Some(remote) = running(home).await {
            return Some(remote);
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    None
}

/// The server a previous run left, if it still answers and knows the token.
async fn running(home: &Path) -> Option<Remote> {
    let mut url = String::new();
    let file = tokio::task::block_in_place(|| std::fs::File::open(url_file(home))).ok()?;
    io::Read::read_to_string(&mut io::Read::take(file, 64), &mut url).ok()?;
    Remote::connect(url.trim(), home).await.ok()
}

async fn first_line(child: &mut Child) -> Option<String> {
    let mut line = String::new();
    let mut output = BufReader::new(child.stdout.take()?.take(128));
    let read = tokio::time::timeout(ADDRESS_WITHIN, output.read_line(&mut line)).await;
    matches!(read, Ok(Ok(1..))).then(|| line.trim().to_owned())
}

fn open_log(path: &Path) -> io::Result<std::fs::File> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    if std::fs::metadata(path).is_ok_and(|meta| meta.len() > MAX_LOG_BYTES) {
        std::fs::rename(path, path.with_extension("log.old"))?;
    }
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
}

/// No console window on Windows; a server that stays does not get the signals
/// of the terminal the app may have been started from.
fn apart(command: &mut Command, keep: bool) {
    #[cfg(unix)]
    if keep {
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        // CREATE_NO_WINDOW, and CREATE_NEW_PROCESS_GROUP when it stays.
        command.creation_flags(0x0800_0000 | if keep { 0x200 } else { 0 });
    }
    #[cfg(not(unix))]
    let _ = keep;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_server_is_looked_for_beside_the_program() {
        let found = server_beside(Path::new("/opt/yai/yai-desktop"));
        let name = format!("yai-server{}", std::env::consts::EXE_SUFFIX);
        assert_eq!(found, Path::new("/opt/yai").join(name));
    }
}
