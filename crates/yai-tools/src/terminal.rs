//! The user's own terminals (`07` task 07.4): their shell, in a pseudo-terminal,
//! with their rights. Not a tool of the agent, which has no way to reach one:
//! only the server holds [`Terminals`].

use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
#[cfg(unix)]
use std::time::{Duration, Instant};

use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};

/// Terminals open at once.
pub const MAX_TERMINALS: usize = 8;
/// What a shell has to leave after being told the terminal is gone, so that it
/// can save its history.
#[cfg(unix)]
const HANG_UP: Duration = Duration::from_millis(300);

#[derive(Debug, thiserror::Error)]
pub enum TerminalError {
    #[error("there are already {MAX_TERMINALS} terminals: close one")]
    TooMany,
    #[error("the server is leaving")]
    Closed,
    #[error("could not start the shell: {0}")]
    Start(String),
}

/// The program a terminal runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shell {
    pub program: PathBuf,
    pub args: Vec<String>,
}

impl Shell {
    /// The user's: `$SHELL` as a login shell, so their `PATH` is there even when
    /// the app was not started from a terminal. PowerShell on Windows.
    pub fn user() -> Self {
        if cfg!(windows) {
            // By its full path: a name would be looked for in the project first.
            let system = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
            return Self {
                program: PathBuf::from(system)
                    .join("System32\\WindowsPowerShell\\v1.0\\powershell.exe"),
                args: vec!["-NoLogo".into()],
            };
        }
        let program = std::env::var_os("SHELL")
            .map(PathBuf::from)
            .filter(|shell| shell.is_absolute() && shell.is_file())
            .unwrap_or_else(|| "/bin/sh".into());
        Self {
            program,
            args: vec!["-l".into()],
        }
    }
}

/// The server's variables, as the user's shell gets them: all of the user's,
/// none of Yai's but the folder it uses.
fn environment(
    vars: impl IntoIterator<Item = (OsString, OsString)>,
    macos: bool,
) -> Vec<(OsString, OsString)> {
    let mut out: Vec<(OsString, OsString)> = vars
        .into_iter()
        .filter(|(name, _)| {
            let name = name.to_string_lossy().to_ascii_uppercase();
            let ours = name.starts_with("YAI_") && name != "YAI_HOME";
            let theirs = ["TERM", "COLORTERM", "TERM_PROGRAM", "TERM_SESSION_ID"];
            !ours && !theirs.contains(&name.as_str())
        })
        .collect();
    let mut set = |name: &str, value: &str| out.push((name.into(), value.into()));
    set("TERM", "xterm-256color");
    set("COLORTERM", "truecolor");
    let has_locale = out
        .iter()
        .any(|(name, _)| ["LANG", "LC_ALL", "LC_CTYPE"].iter().any(|n| name == n));
    // An app started from the Finder has none, and accents would break.
    if macos && !has_locale {
        out.push(("LC_CTYPE".into(), "UTF-8".into()));
    }
    out
}

struct Process {
    child: Box<dyn Child + Send + Sync>,
    master: Box<dyn MasterPty + Send>,
    ended: Option<u32>,
    #[cfg(windows)]
    _contained: Option<win32job::Job>,
}

impl Process {
    fn poll(&mut self) -> Option<u32> {
        if self.ended.is_none()
            && let Ok(Some(status)) = self.child.try_wait()
        {
            self.ended = Some(status.exit_code());
            // What it left running goes with it.
            if let Some(root) = self.child.process_id() {
                sweep(root);
            }
        }
        self.ended
    }

    /// Kills it all; the exit code, if the shell had ended by itself.
    fn end(mut self) -> Option<u32> {
        // A program is not gone while its last output waits to be read (and
        // Windows does not close the terminal): whoever reads may have stopped.
        if let Ok(mut rest) = self.master.try_clone_reader() {
            std::thread::spawn(move || std::io::copy(&mut rest, &mut std::io::sink()));
        }
        if let Some(code) = self.poll() {
            return Some(code);
        }
        #[cfg(unix)]
        {
            if let Some(group) = self
                .child
                .process_id()
                .and_then(|id| i32::try_from(id).ok())
            {
                let _ = nix::sys::signal::killpg(
                    nix::unistd::Pid::from_raw(group),
                    nix::sys::signal::Signal::SIGHUP,
                );
            }
            let until = Instant::now() + HANG_UP;
            while Instant::now() < until {
                if self.poll().is_some() {
                    return None;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        // Everything of its session first, while parents are still known.
        if let Some(root) = self.child.process_id() {
            sweep(root);
        }
        crate::command::kill_tree(self.child.as_mut(), false);
        None
    }
}

/// Kills what belongs to the terminal of the shell `root`: its session holds
/// every job, also those whose parent is gone. On Windows the job object does.
fn sweep(root: u32) {
    #[cfg(unix)]
    {
        use sysinfo::{Pid, ProcessesToUpdate, Signal, System};
        let Ok(mut system) = System::new() else {
            return;
        };
        system.refresh_processes(ProcessesToUpdate::All, true);
        let root = Pid::from_u32(root);
        for (pid, process) in system.processes() {
            if *pid != root && process.session_id() == Some(root) {
                process.kill_with(Signal::Kill);
            }
        }
    }
    #[cfg(not(unix))]
    let _ = root;
}

#[derive(Default)]
struct State {
    process: Option<Process>,
    /// The exit code of a shell that ended by itself.
    ended: Option<u32>,
}

type Slot = Arc<Mutex<State>>;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Default)]
struct Registry {
    closed: bool,
    last: u64,
    open: Vec<(u64, Slot)>,
}

/// The terminals of one server.
#[derive(Default)]
pub struct Terminals(Mutex<Registry>);

/// One terminal. Dropping it closes it.
pub struct Terminal {
    held: Held,
    pid: Option<u32>,
}

/// What ends a terminal.
#[derive(Clone)]
struct Held {
    id: u64,
    slot: Slot,
    all: Arc<Terminals>,
}

impl Held {
    fn close(&self) {
        {
            // Held until it is gone, so that `close_all` waits for it.
            let mut state = lock(&self.slot);
            if let Some(process) = state.process.take() {
                state.ended = state.ended.or(process.end());
            }
        }
        lock(&self.all.0).open.retain(|(id, _)| *id != self.id);
    }
}

/// What types into a terminal. Dropping portable-pty's writer sends a line break,
/// which would run what was left unsent: the shell is ended first.
struct Typing {
    writer: Box<dyn Write + Send>,
    held: Held,
}

impl Write for Typing {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.writer.write(bytes)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.writer.flush()
    }
}

impl Drop for Typing {
    // Runs before the fields are dropped, the writer included.
    fn drop(&mut self) {
        self.held.close();
    }
}

/// A terminal, with what it prints and what is typed into it.
pub type Opened = (Terminal, Box<dyn Read + Send>, Box<dyn Write + Send>);

fn size(cols: u16, rows: u16) -> PtySize {
    PtySize {
        rows: rows.clamp(1, 1000),
        cols: cols.clamp(2, 1000),
        pixel_width: 0,
        pixel_height: 0,
    }
}

impl Terminals {
    pub fn open(
        self: &Arc<Self>,
        folder: &Path,
        shell: &Shell,
        (cols, rows): (u16, u16),
    ) -> Result<Opened, TerminalError> {
        let failed = |e: &dyn std::fmt::Display| TerminalError::Start(e.to_string());
        #[cfg(windows)]
        crate::command::harden_library_search();
        // Held while starting: `close_all` must not miss one.
        let mut registry = lock(&self.0);
        if registry.closed {
            return Err(TerminalError::Closed);
        }
        if registry.open.len() >= MAX_TERMINALS {
            return Err(TerminalError::TooMany);
        }
        let pty = native_pty_system()
            .openpty(size(cols, rows))
            .map_err(|e| failed(&e))?;
        let mut command = CommandBuilder::new(&shell.program);
        command.args(&shell.args);
        command.cwd(folder);
        command.env_clear();
        for (name, value) in environment(std::env::vars_os(), cfg!(target_os = "macos")) {
            command.env(name, value);
        }
        let reader = pty.master.try_clone_reader().map_err(|e| failed(&e))?;
        let writer = pty.master.take_writer().map_err(|e| failed(&e))?;
        #[cfg_attr(not(windows), allow(unused_mut))]
        let mut child = pty.slave.spawn_command(command).map_err(|e| failed(&e))?;
        // Ours would keep the terminal open after the shell is gone.
        drop(pty.slave);
        let pid = child.process_id();
        // Without its job object, what the shell starts would outlive it.
        #[cfg(windows)]
        let Some(contained) = crate::command::contain(child.as_ref()) else {
            let _ = child.kill();
            return Err(TerminalError::Start(
                "could not contain the shell's processes".into(),
            ));
        };
        let process = Process {
            #[cfg(windows)]
            _contained: Some(contained),
            child,
            master: pty.master,
            ended: None,
        };
        registry.last += 1;
        let id = registry.last;
        let slot: Slot = Arc::new(Mutex::new(State {
            process: Some(process),
            ended: None,
        }));
        registry.open.push((id, slot.clone()));
        let held = Held {
            id,
            slot,
            all: self.clone(),
        };
        let typing = Typing {
            writer,
            held: held.clone(),
        };
        Ok((Terminal { held, pid }, reader, Box::new(typing)))
    }

    /// Ends every terminal and opens no more.
    pub fn close_all(&self) {
        let open = {
            let mut registry = lock(&self.0);
            registry.closed = true;
            std::mem::take(&mut registry.open)
        };
        for (_, slot) in open {
            // Waits for a `close` already under way.
            let mut state = lock(&slot);
            if let Some(process) = state.process.take() {
                state.ended = state.ended.or(process.end());
            }
        }
    }
}

impl Terminal {
    pub fn pid(&self) -> Option<u32> {
        self.pid
    }

    pub fn resize(&self, cols: u16, rows: u16) -> Result<(), TerminalError> {
        match lock(&self.held.slot).process.as_ref() {
            Some(process) => process
                .master
                .resize(size(cols, rows))
                .map_err(|e| TerminalError::Start(e.to_string())),
            None => Ok(()),
        }
    }

    /// The shell's exit code, once it ended by itself.
    pub fn exit_code(&self) -> Option<u32> {
        let mut state = lock(&self.held.slot);
        let ended = state.process.as_mut().and_then(Process::poll);
        state.ended = state.ended.or(ended);
        state.ended
    }

    /// Kills the shell and everything it started, whether or not the output is
    /// being read.
    pub fn close(&self) {
        self.held.close();
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(vars: &[(&str, &str)], macos: bool) -> Vec<(String, String)> {
        let vars = vars.iter().map(|(n, v)| (n.into(), v.into()));
        environment(vars, macos)
            .into_iter()
            .map(|(n, v)| {
                (
                    n.to_string_lossy().into_owned(),
                    v.to_string_lossy().into_owned(),
                )
            })
            .collect()
    }

    #[test]
    fn the_users_variables_stay_and_yais_do_not() {
        let got = names(
            &[
                ("PATH", "/bin"),
                ("GITHUB_TOKEN", "theirs"),
                ("YAI_HOME", "/h"),
                ("YAI_API_KEY", "ours"),
                ("YAI_MODEL", "m"),
                ("TERM", "dumb"),
                ("LANG", "pt_BR.UTF-8"),
            ],
            true,
        );
        let has = |name: &str| got.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str());
        assert_eq!(has("PATH"), Some("/bin"));
        assert_eq!(has("GITHUB_TOKEN"), Some("theirs"));
        assert_eq!(has("YAI_HOME"), Some("/h"));
        assert_eq!(has("YAI_API_KEY"), None);
        assert_eq!(has("YAI_MODEL"), None);
        assert_eq!(has("TERM"), Some("xterm-256color"));
        assert_eq!(has("LC_CTYPE"), None);
    }

    #[test]
    fn a_mac_without_a_locale_gets_utf8() {
        let ctype = ("LC_CTYPE".to_owned(), "UTF-8".to_owned());
        assert!(names(&[], true).contains(&ctype));
        assert!(!names(&[], false).contains(&ctype));
    }
}
