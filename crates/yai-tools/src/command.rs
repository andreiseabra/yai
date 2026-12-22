//! `run_command`: a shell in a pseudo-terminal, with a time limit (`04` §3).

use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use serde::Deserialize;
use sysinfo::{Pid, ProcessesToUpdate, System};

use crate::confine::Access;
use crate::read::cut;
use crate::sandbox::Wrapper;
use crate::{ToolError, Workspace};

const DEFAULT_SECONDS: u64 = 120;
const MAX_SECONDS: u64 = 600;
const HEAD_LINES: usize = 50;
const TAIL_LINES: usize = 150;
const HEAD_BYTES: usize = 8 * 1024;
const TAIL_BYTES: usize = 24 * 1024;
/// A line longer than this is broken, so output without newlines stays bounded.
const MAX_PENDING: usize = 64 * 1024;
/// The most `read_file` accepts, so the whole file stays readable.
const MAX_LOG_BYTES: u64 = 20 << 20;
const MAX_JOBS: usize = 8;
/// Size of the terminal; wide, so lines are not wrapped.
const ROWS: u16 = 50;
const COLUMNS: u16 = 1000;
const TICK: Duration = Duration::from_millis(20);
/// Time for the last output to arrive after the shell is gone.
const DRAIN: Duration = Duration::from_millis(500);
const QUIET: Duration = Duration::from_millis(200);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RunCommand {
    cmd: String,
    cwd: Option<String>,
    timeout: Option<u64>,
    #[serde(default)]
    background: bool,
    /// Runs without the sandbox; the permission flow always asks first.
    #[serde(default)]
    unsandboxed: bool,
}

/// The parts of the output that are shown, and the file with all of it.
struct Output {
    head: Vec<String>,
    head_bytes: usize,
    tail: VecDeque<String>,
    tail_bytes: usize,
    lines: usize,
    log: Option<File>,
    logged: u64,
    /// The file stopped before the output did.
    cut: bool,
    path: PathBuf,
    done: bool,
    /// When the terminal last gave something.
    heard: Instant,
}

impl Output {
    fn new(path: PathBuf, log: File) -> Self {
        Self {
            head: Vec::new(),
            head_bytes: 0,
            tail: VecDeque::new(),
            tail_bytes: 0,
            lines: 0,
            log: Some(log),
            logged: 0,
            cut: false,
            path,
            done: false,
            heard: Instant::now(),
        }
    }

    fn push(&mut self, raw: &[u8]) {
        let line = clean(raw);
        let size = line.len() as u64 + 1;
        self.cut |= self.logged + size > MAX_LOG_BYTES;
        if !self.cut
            && let Some(log) = &mut self.log
        {
            self.logged += size;
            if writeln!(log, "{line}").is_err() {
                self.log = None;
            }
        }
        self.lines += 1;
        let line = cut(&line);
        if self.tail.is_empty()
            && self.head.len() < HEAD_LINES
            && self.head_bytes + line.len() < HEAD_BYTES
        {
            self.head_bytes += line.len() + 1;
            self.head.push(line);
            return;
        }
        self.tail_bytes += line.len() + 1;
        self.tail.push_back(line);
        while self.tail.len() > TAIL_LINES || self.tail_bytes > TAIL_BYTES {
            let Some(dropped) = self.tail.pop_front() else {
                break;
            };
            self.tail_bytes -= dropped.len() + 1;
        }
    }

    fn shown(&self) -> String {
        let omitted = self.lines - self.head.len() - self.tail.len();
        let mut out = self.head.clone();
        if omitted > 0 {
            let what = if self.cut {
                "only the first 20 MB are in"
            } else {
                "full output in"
            };
            out.push(format!(
                "(... {omitted} lines omitted; {what} {}; read it with read_file)",
                self.path.display()
            ));
        }
        out.extend(self.tail.iter().cloned());
        while out.last().is_some_and(String::is_empty) {
            out.pop();
        }
        if out.is_empty() {
            "(no output)".into()
        } else {
            out.join("\n")
        }
    }
}

/// What a terminal would leave on screen, without colors and control codes.
fn clean(raw: &[u8]) -> String {
    let text = String::from_utf8_lossy(raw);
    let mut out = String::with_capacity(text.len());
    let mut chars = text.trim_end_matches(['\r', '\n']).chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\x1b' => match chars.next() {
                // Control sequence: parameters, then one final letter.
                Some('[') => {
                    let mut count = 0usize;
                    for c in chars.by_ref() {
                        if let Some(digit) = c.to_digit(10) {
                            count = (count * 10 + digit as usize).min(200);
                        } else if ('@'..='~').contains(&c) {
                            // Cursor forward: how a screen draws a run of spaces.
                            if c == 'C' {
                                out.extend(std::iter::repeat_n(' ', count.max(1)));
                            }
                            break;
                        }
                    }
                }
                // Operating system command, such as the window title.
                Some(']') => {
                    while let Some(c) = chars.next() {
                        if c == '\x07' || (c == '\x1b' && chars.next().is_some()) {
                            break;
                        }
                    }
                }
                _ => {}
            },
            // The line is being redrawn, as progress bars do.
            '\r' => out.clear(),
            '\t' => out.push('\t'),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// ConPTY sends what a screen would show, and may move the cursor instead of
/// writing line breaks and spaces. This writes them back.
#[derive(Default)]
struct Screen {
    row: usize,
    column: usize,
    /// The start of an escape sequence whose end has not arrived.
    held: Vec<u8>,
}

impl Screen {
    fn feed(&mut self, bytes: &[u8]) -> Vec<u8> {
        let mut data = std::mem::take(&mut self.held);
        data.extend_from_slice(bytes);
        let mut out = Vec::with_capacity(data.len());
        let mut at = 0;
        while at < data.len() {
            let byte = data[at];
            if byte == 0x1b {
                let length = match data.get(at + 1) {
                    Some(b'[') => data[at + 2..]
                        .iter()
                        .position(|b| (0x40..=0x7e).contains(b))
                        .map(|end| end + 3),
                    Some(b']') => data[at + 2..]
                        .iter()
                        .position(|&b| b == 0x07 || b == b'\\')
                        .map(|end| end + 3),
                    Some(_) => Some(2),
                    None => None,
                };
                let Some(length) = length else {
                    // A sequence that never ends is not one worth waiting for.
                    if data.len() - at < 256 {
                        self.held = data[at..].to_vec();
                    }
                    break;
                };
                let sequence = &data[at..at + length];
                match sequence {
                    [_, b'[', parameters @ .., b'H' | b'f'] => self.go(parameters, &mut out),
                    _ => out.extend_from_slice(sequence),
                }
                at += length;
                continue;
            }
            match byte {
                b'\n' => {
                    self.row = (self.row + 1).min(usize::from(ROWS) - 1);
                    self.column = 0;
                }
                b'\r' => self.column = 0,
                // Bytes that continue a character do not take a column.
                _ if byte >= 0x20 && byte & 0xc0 != 0x80 => self.column += 1,
                _ => {}
            }
            out.push(byte);
            at += 1;
        }
        out
    }

    /// Cursor position, `row;column` counted from 1.
    fn go(&mut self, parameters: &[u8], out: &mut Vec<u8>) {
        let mut numbers = parameters.split(|&b| b == b';').map(|number| {
            std::str::from_utf8(number)
                .ok()
                .and_then(|n| n.parse::<usize>().ok())
                .unwrap_or(1)
        });
        let row = numbers.next().unwrap_or(1).clamp(1, usize::from(ROWS)) - 1;
        let column = numbers.next().unwrap_or(1).clamp(1, usize::from(COLUMNS)) - 1;
        if row > self.row {
            out.extend(std::iter::repeat_n(b'\n', row - self.row));
            self.column = 0;
        }
        if row >= self.row && column > self.column {
            out.extend(std::iter::repeat_n(b' ', column - self.column));
        }
        self.row = row;
        self.column = column;
    }
}

/// Gathers the output until the terminal closes.
fn collect(
    mut reader: Box<dyn Read + Send>,
    mut writer: Box<dyn Write + Send>,
    output: Arc<Mutex<Output>>,
) {
    let lock = || output.lock().unwrap_or_else(PoisonError::into_inner);
    let mut pending = Vec::new();
    let mut chunk = [0; 8192];
    let mut screen = Screen::default();
    loop {
        let read = match reader.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(read) => read,
        };
        lock().heard = Instant::now();
        // ConPTY asks where the cursor is and waits for the answer.
        if cfg!(windows) && chunk[..read].windows(4).any(|w| w == b"\x1b[6n") {
            let _ = writer.write_all(b"\x1b[1;1R").and_then(|()| writer.flush());
        }
        if cfg!(windows) {
            pending.extend(screen.feed(&chunk[..read]));
        } else {
            pending.extend_from_slice(&chunk[..read]);
        }
        let mut start = 0;
        while let Some(end) = pending[start..].iter().position(|&b| b == b'\n') {
            lock().push(&pending[start..start + end]);
            start += end + 1;
        }
        pending.drain(..start);
        if pending.len() > MAX_PENDING {
            lock().push(&pending);
            pending.clear();
        }
    }
    // Kept open until here: closing it types an end of input, which is echoed.
    drop(writer);
    let mut output = lock();
    if !clean(&pending).is_empty() {
        output.push(&pending);
    }
    output.done = true;
}

/// Variables that usually hold a credential; the command does not need ours.
/// `SSH_AUTH_SOCK` stays: it is a socket, and `git push` needs it.
/// Our variables without the ones that look like credentials, for programs
/// that are not ours.
pub fn environment() -> Vec<(std::ffi::OsString, std::ffi::OsString)> {
    std::env::vars_os()
        .filter(|(name, value)| !is_secret(&name.to_string_lossy(), &value.to_string_lossy()))
        .collect()
}

fn is_secret(name: &str, value: &str) -> bool {
    let name = name.to_ascii_uppercase();
    if name == "SSH_AUTH_SOCK" || name.starts_with("GIT_AUTHOR_") {
        return false;
    }
    let part = [
        "KEY",
        "TOKEN",
        "SECRET",
        "PASSWORD",
        "PASSWD",
        "CREDENTIAL",
        "AUTH",
        "COOKIE",
        "DATABASE_URL",
    ]
    .iter()
    .any(|part| name.contains(part));
    let suffix = ["_PWD", "_PAT", "_DSN"].iter().any(|s| name.ends_with(s));
    // A URL with a password in it, as proxies often are.
    let url = value.split_once("://").is_some_and(|(_, rest)| {
        let authority = rest.split('/').next().unwrap_or_default();
        authority
            .split_once('@')
            .is_some_and(|(user, _)| user.contains(':'))
    });
    part || suffix || url
}

fn shell(cmd: &str, isolation: Option<Wrapper>) -> CommandBuilder {
    let (program, args) = if cfg!(windows) {
        // Ends with the command's own exit code instead of just 0 or 1.
        let script = format!(
            "{cmd}\nif ($LASTEXITCODE) {{ exit $LASTEXITCODE }} elseif (-not $?) {{ exit 1 }}"
        );
        let flags = ["-NoLogo", "-NoProfile", "-NonInteractive", "-Command"];
        let mut args: Vec<String> = flags.map(String::from).to_vec();
        args.push(script);
        ("powershell.exe", args)
    } else {
        // Nothing can be typed, so a command that asks gets the end of input.
        let script = format!("exec </dev/null\n{cmd}");
        ("/bin/sh", vec!["-c".to_owned(), script])
    };
    let isolated = isolation.is_some();
    let proxy = isolation.as_ref().and_then(|wrapper| wrapper.proxy);
    let mut command = match isolation {
        Some(wrapper) => {
            let mut command = CommandBuilder::new(wrapper.program);
            command.args(wrapper.args);
            command.arg(program);
            command
        }
        None => CommandBuilder::new(program),
    };
    command.args(args);
    command.env_clear();
    for (name, value) in std::env::vars_os() {
        if !is_secret(&name.to_string_lossy(), &value.to_string_lossy()) {
            command.env(name, value);
        }
    }
    // The agent of the user's keys would sign for whoever asks.
    if isolated {
        for name in [
            "SSH_AUTH_SOCK",
            "DBUS_SESSION_BUS_ADDRESS",
            "XDG_RUNTIME_DIR",
        ] {
            command.env_remove(name);
        }
    }
    if let Some(port) = proxy {
        let url = format!("http://127.0.0.1:{port}");
        for name in ["HTTP_PROXY", "HTTPS_PROXY", "http_proxy", "https_proxy"] {
            command.env(name, &url);
        }
        command.env("NO_PROXY", "localhost,127.0.0.1,::1");
        command.env("no_proxy", "localhost,127.0.0.1,::1");
    }
    // Nothing here can answer a pager or a prompt.
    for (name, value) in [
        ("TERM", "dumb"),
        ("NO_COLOR", "1"),
        ("PAGER", "cat"),
        ("GIT_PAGER", "cat"),
        ("GIT_TERMINAL_PROMPT", "0"),
    ] {
        command.env(name, value);
    }
    command
}

/// Kills what is left of the command. `reaped` means the shell already exited
/// and was collected: its id may belong to someone else by now.
pub(crate) fn kill_tree(child: &mut (dyn Child + Send + Sync), reaped: bool) {
    let root = child.process_id();
    // Listed before the group is killed, while parents are still known.
    let mut system = System::new().ok().filter(|_| !reaped);
    let mut tree = Vec::new();
    if let (Some(root), Some(system)) = (root, &mut system) {
        system.refresh_processes(ProcessesToUpdate::All, true);
        tree.push(Pid::from_u32(root));
        let mut next = 0;
        while next < tree.len() {
            let parent = tree[next];
            next += 1;
            for (pid, process) in system.processes() {
                if process.parent() == Some(parent) && !tree.contains(pid) {
                    tree.push(*pid);
                }
            }
        }
    }
    // The terminal made the shell a group leader: this also reaches processes
    // whose parent already exited. A daemon that starts its own session
    // escapes; only the sandbox of a later stage can hold it.
    #[cfg(unix)]
    if let Some(group) = root.and_then(|root| i32::try_from(root).ok()) {
        let _ = nix::sys::signal::killpg(
            nix::unistd::Pid::from_raw(group),
            nix::sys::signal::Signal::SIGKILL,
        );
    }
    if let Some(system) = &system {
        for pid in tree.iter().skip(1) {
            if let Some(process) = system.process(*pid) {
                process.kill();
            }
        }
    }
    if !reaped {
        let _ = child.kill();
        let _ = child.wait();
    }
}

/// A job object that takes its processes with it when closed, even if Yai
/// itself is killed. Parent ids alone miss orphaned grandchildren on Windows.
#[cfg(windows)]
pub(crate) fn contain(child: &(dyn Child + Send + Sync)) -> Option<win32job::Job> {
    let job = win32job::Job::create().ok()?;
    let mut info = job.query_extended_limit_info().ok()?;
    info.limit_kill_on_job_close();
    job.set_extended_limit_info(&info).ok()?;
    job.assign_process(child.as_raw_handle()? as isize).ok()?;
    Some(job)
}

/// `portable-pty` loads `conpty.dll` by name, which would pick one planted in the
/// project's folder or in `PATH`. Only the system's own folders are searched.
#[cfg(windows)]
#[allow(unsafe_code)]
pub(crate) fn harden_library_search() {
    use windows_sys::Win32::System::LibraryLoader::{
        LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, SetDefaultDllDirectories,
    };
    // SAFETY: takes a flag by value and only changes where this process looks
    // for libraries loaded from now on.
    unsafe {
        SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_DEFAULT_DIRS);
    }
}

/// A command and everything it started.
pub(crate) struct Job {
    child: Box<dyn Child + Send + Sync>,
    /// What the command must not leave behind.
    sweep: Vec<PathBuf>,
    reaped: bool,
    /// Closing the terminal would hang up on the process.
    _master: Box<dyn MasterPty + Send>,
    #[cfg(windows)]
    _contained: Option<win32job::Job>,
}

impl Job {
    fn status(&mut self) -> std::io::Result<Option<portable_pty::ExitStatus>> {
        let status = self.child.try_wait()?;
        self.reaped |= status.is_some();
        Ok(status)
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        kill_tree(self.child.as_mut(), self.reaped);
        for path in &self.sweep {
            // Never through a link: only the link itself goes.
            let Ok(found) = path.symlink_metadata() else {
                continue;
            };
            // Best effort: what stays is still refused by the next command.
            let _ = match found.is_dir() {
                true => std::fs::remove_dir_all(path),
                false => std::fs::remove_file(path),
            };
        }
    }
}

/// The file with a command's output, removed with the session.
#[derive(Debug)]
pub(crate) struct Log(PathBuf);

impl Log {
    pub(crate) fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for Log {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn log_file() -> std::io::Result<(PathBuf, File)> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let path = std::env::temp_dir().join(format!(
        "yai-command-{}-{nanos}-{}.log",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let mut options = OpenOptions::new();
    // Refuses a file someone else put there, and keeps ours private.
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let file = options.open(&path)?;
    Ok((path, file))
}

fn directory(workspace: &Workspace, cwd: &str) -> Result<PathBuf, ToolError> {
    workspace
        .resolve(cwd, Access::Read)
        .ok()
        .filter(|path| path.is_dir())
        .ok_or_else(|| {
            ToolError(format!(
                "cwd must be a directory inside the workspace: {cwd}"
            ))
        })
}

pub(crate) fn run_command(workspace: &Workspace, args: RunCommand) -> Result<String, ToolError> {
    if args.cmd.trim().is_empty() {
        return Err(ToolError("cmd is empty".into()));
    }
    // Counted before looking, so that whoever closes waits for this one too.
    let _running = workspace.closing.enter();
    if workspace.closing.is_closed() {
        return Err(ToolError("Yai is closing; the command was not run".into()));
    }
    let cwd = directory(workspace, args.cwd.as_deref().unwrap_or("."))?;
    let failed = |e: &dyn std::fmt::Display| ToolError(format!("could not run the command: {e}"));

    // Finished background commands are collected, and only so many may run.
    {
        let mut jobs = workspace
            .jobs
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        jobs.retain_mut(|job| !matches!(job.status(), Ok(Some(_))));
        if args.background && jobs.len() >= MAX_JOBS {
            return Err(ToolError(format!(
                "{MAX_JOBS} commands are already running in the background; wait for one to end"
            )));
        }
    }
    #[cfg(windows)]
    harden_library_search();

    let (path, log) = log_file().map_err(|e| failed(&e))?;
    let file = Log(path.clone());
    let pair = native_pty_system()
        .openpty(PtySize {
            rows: ROWS,
            cols: COLUMNS,
            pixel_width: 0,
            pixel_height: 0,
        })
        .map_err(|e| failed(&e))?;
    let reader = pair.master.try_clone_reader().map_err(|e| failed(&e))?;
    let writer = pair.master.take_writer().map_err(|e| failed(&e))?;
    let isolation = match args.unsandboxed {
        true => None,
        false => {
            #[cfg(unix)]
            let tty = pair.master.tty_name();
            #[cfg(not(unix))]
            let tty: Option<PathBuf> = None;
            workspace.isolation(tty.as_deref())
        }
    };
    let isolated = isolation.is_some();
    let sweep = isolation
        .as_ref()
        .map_or_else(Vec::new, |w| w.created.clone());
    let mut command = shell(&args.cmd, isolation);
    command.cwd(&cwd);
    let child = pair.slave.spawn_command(command).map_err(|e| failed(&e))?;
    drop(pair.slave);
    let output = Arc::new(Mutex::new(Output::new(path.clone(), log)));
    let collected = output.clone();
    thread::spawn(move || collect(reader, writer, collected));
    let mut job = Job {
        #[cfg(windows)]
        _contained: contain(child.as_ref()),
        child,
        sweep,
        reaped: false,
        _master: pair.master,
    };

    let seconds = args
        .timeout
        .unwrap_or(DEFAULT_SECONDS)
        .clamp(1, MAX_SECONDS);
    let limit = if args.background {
        // Long enough to report a command that fails right away.
        DRAIN
    } else {
        Duration::from_secs(seconds)
    };
    let started = Instant::now();
    let status = loop {
        match job.status().map_err(|e| failed(&e))? {
            Some(status) => break Some(status),
            None if started.elapsed() >= limit || workspace.cancelled() => break None,
            None => thread::sleep(TICK),
        }
    };

    if status.is_none() && args.background && !workspace.cancelled() {
        let pid = job.child.process_id().unwrap_or_default();
        {
            let mut jobs = workspace
                .jobs
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            // Closed meanwhile: dropped here, which stops it.
            if !workspace.closing.is_closed() {
                jobs.push(job);
            }
        }
        workspace
            .logs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(file);
        return Ok(format!(
            "Running in the background (pid {pid}). Output goes to {}; read it with read_file.",
            path.display()
        ));
    }

    // ConPTY may still be writing what a command printed before it ended, and
    // loses it when closed: wait for it to go quiet.
    if cfg!(windows) && status.is_some() {
        let ended = Instant::now();
        while ended.elapsed() < DRAIN * 4 {
            let output = output.lock().unwrap_or_else(PoisonError::into_inner);
            if output.done || output.heard.elapsed().min(ended.elapsed()) >= QUIET {
                break;
            }
            drop(output);
            thread::sleep(TICK);
        }
    }

    // Also stops what the shell left behind, which would hold the terminal open.
    drop(job);
    let drained = Instant::now();
    while !output.lock().unwrap_or_else(PoisonError::into_inner).done && drained.elapsed() < DRAIN {
        thread::sleep(TICK);
    }
    let (shown, omitted) = {
        let output = output.lock().unwrap_or_else(PoisonError::into_inner);
        let omitted = output.lines > output.head.len() + output.tail.len();
        (output.shown(), omitted)
    };
    // The file is only kept when the answer points to it.
    if omitted {
        workspace
            .logs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(file);
    }
    match status {
        Some(status) => {
            let code = status.exit_code();
            // So that the model does not take the refusal for a broken machine.
            let refused = ["Operation not permitted", "Read-only file system"];
            let blocked =
                code != 0 && refused.iter().any(|words| shown.contains(words)) && isolated;
            let note = if blocked {
                "\n(the command runs isolated: it writes only inside the project and temporary \
                 folders, and cannot read keys. Do not work around it. If the task really needs more, \
                 ask for unsandboxed: true and say why)"
            } else {
                ""
            };
            Ok(format!("{shown}\n(exit code {code}){note}"))
        }
        None => Err(ToolError(format!(
            "{shown}\n(timed out after {seconds} s and was stopped; for servers and watchers use \
             background: true)"
        ))),
    }
}

// Needed by `Workspace`, which is `Debug`.
impl std::fmt::Debug for Job {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Job({:?})", self.child.process_id())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_credentials_and_keeps_what_tools_need() {
        for name in [
            "GITHUB_TOKEN",
            "AWS_SECRET_ACCESS_KEY",
            "MYSQL_PWD",
            "GH_PAT",
            "DATABASE_URL",
            "SENTRY_DSN",
            "npm_config__auth",
        ] {
            assert!(is_secret(name, "x"), "{name}");
        }
        assert!(is_secret("HTTP_PROXY", "http://me:hunter2@proxy:3128"));
        for name in [
            "GIT_AUTHOR_NAME",
            "GIT_AUTHOR_EMAIL",
            "SSH_AUTH_SOCK",
            "PATH",
            "PWD",
            "OLDPWD",
            "HOME",
        ] {
            assert!(!is_secret(name, "/x"), "{name}");
        }
        assert!(!is_secret("HTTP_PROXY", "http://proxy:3128"));
    }

    #[test]
    fn cursor_jumps_become_line_breaks_and_spaces() {
        let mut screen = Screen::default();
        let raw = b"\x1b[2J\x1b[Ha      b\x1b[3;1Hc\x1b[3;5Hd\r\n";
        // Cut in the middle of a sequence, as reads from a terminal can be.
        let mut out = screen.feed(&raw[..16]);
        out.extend(screen.feed(&raw[16..]));
        let lines: Vec<String> = out.split(|&b| b == b'\n').map(clean).collect();
        assert_eq!(lines, ["a      b", "", "c   d", ""]);
    }

    #[test]
    fn a_huge_output_leaves_a_file_that_can_still_be_read() {
        let (path, log) = log_file().expect("log");
        let mut output = Output::new(path.clone(), log);
        let line = vec![b'x'; 1024];
        for _ in 0..21_000 {
            output.push(&line);
        }
        assert!(fs::metadata(&path).expect("meta").len() <= MAX_LOG_BYTES);
        assert!(
            output.shown().contains("only the first 20 MB are in"),
            "{}",
            &output.shown()[..100]
        );
        let _ = fs::remove_file(path);
    }
}
