//! Keeps one server process alive on a local port.

use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const TICK: Duration = Duration::from_millis(100);
const HEALTH_EVERY: Duration = Duration::from_secs(5);
const HEALTH_FAILURES: u32 = 3;
const FIRST_BACKOFF: Duration = Duration::from_millis(500);
const MAX_BACKOFF: Duration = Duration::from_secs(30);
/// A server that stayed up this long starts over with the shortest backoff.
const STABLE_AFTER: Duration = Duration::from_secs(60);
const MAX_LOG_BYTES: u64 = 10 << 20;

#[derive(Debug, thiserror::Error)]
pub enum SidecarError {
    #[error("could not run the server: {0}")]
    Io(#[from] io::Error),
    #[error("the server exited while starting; see {log}")]
    Exited { log: PathBuf },
    #[error("the server did not become ready in time; see {log}")]
    Timeout { log: PathBuf },
}

/// Extra arguments and environment that tell the server which port to use.
pub type PortArgs = Box<dyn Fn(u16) -> (Vec<OsString>, Vec<(OsString, OsString)>) + Send>;

pub struct Launch {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub port_args: PortArgs,
    /// Command that runs `guard` around the server, such as `[yai, "__guard"]`.
    /// Without it the server outlives a Yai that is killed or crashes.
    pub guard: Vec<OsString>,
    /// Receives the server's output.
    pub log: PathBuf,
    pub startup_timeout: Duration,
}

struct State {
    child: Option<Child>,
    port: u16,
    /// The child has answered its health check.
    ready: bool,
    restarts: u32,
}

struct Shared {
    state: Mutex<State>,
    stopping: AtomicBool,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        // The state stays usable even if a holder panicked.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A running server, restarted if it dies and stopped when dropped.
pub struct Supervisor {
    shared: Arc<Shared>,
    monitor: Option<JoinHandle<()>>,
}

fn free_port() -> io::Result<u16> {
    Ok(TcpListener::bind("127.0.0.1:0")?.local_addr()?.port())
}

fn open_log(path: &Path) -> io::Result<File> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    if fs::metadata(path).is_ok_and(|meta| meta.len() > MAX_LOG_BYTES) {
        fs::rename(path, path.with_extension("log.old"))?;
    }
    OpenOptions::new().create(true).append(true).open(path)
}

fn spawn(launch: &Launch) -> io::Result<(Child, u16)> {
    let port = free_port()?;
    let (port_args, env) = (launch.port_args)(port);
    let mut command = match launch.guard.split_first() {
        Some((first, rest)) => {
            let mut command = Command::new(first);
            command
                .args(rest)
                .arg(&launch.program)
                .stdin(Stdio::piped());
            own_group(&mut command);
            command
        }
        None => {
            let mut command = Command::new(&launch.program);
            command.stdin(Stdio::null());
            command
        }
    };
    let log = open_log(&launch.log)?;
    let child = command
        .args(&launch.args)
        .args(port_args)
        .envs(env)
        .stdout(log.try_clone()?)
        .stderr(log)
        .spawn()?;
    Ok((child, port))
}

/// Keeps a terminal's Ctrl+C or hangup from killing the guard before it can act:
/// the closing pipe is how it learns that Yai is gone.
fn own_group(command: &mut Command) {
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(command, 0);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(command, 0x200); // CREATE_NEW_PROCESS_GROUP
}

/// How long to wait before the next start. Only a server that was up for a while
/// earns the short delay again, and only once per time it came up.
fn next_delay(backoff: &mut Duration, ready_at: &mut Option<Instant>) -> Duration {
    if ready_at
        .take()
        .is_some_and(|at| at.elapsed() >= STABLE_AFTER)
    {
        *backoff = FIRST_BACKOFF;
    }
    let delay = *backoff;
    *backoff = (delay * 2).min(MAX_BACKOFF);
    delay
}

/// Closes the guard's input so it can take the server down with it, then insists.
fn end(mut child: Child) {
    if child.stdin.take().is_some() {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(5) {
            if !matches!(child.try_wait(), Ok(None)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn healthy(agent: &ureq::Agent, port: u16) -> bool {
    agent
        .get(format!("http://127.0.0.1:{port}/health"))
        .call()
        .is_ok()
}

fn health_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(2)))
        .proxy(None)
        .build()
        .new_agent()
}

/// Waits for the child now in `shared` to answer its health check.
fn wait_ready(shared: &Shared, launch: &Launch) -> Result<(), SidecarError> {
    let agent = health_agent();
    let start = Instant::now();
    loop {
        let port = {
            let mut state = shared.state();
            let running = state
                .child
                .as_mut()
                .is_some_and(|child| matches!(child.try_wait(), Ok(None)));
            if !running {
                return Err(SidecarError::Exited {
                    log: launch.log.clone(),
                });
            }
            state.port
        };
        if healthy(&agent, port) {
            return Ok(());
        }
        if shared.stopping.load(Ordering::SeqCst) || start.elapsed() > launch.startup_timeout {
            return Err(SidecarError::Timeout {
                log: launch.log.clone(),
            });
        }
        std::thread::sleep(TICK);
    }
}

fn monitor(shared: &Shared, launch: &Launch) {
    let agent = health_agent();
    let mut backoff = FIRST_BACKOFF;
    let mut ready_at = Some(Instant::now());
    let mut checked_at = Instant::now();
    let mut failures = 0;
    while !shared.stopping.load(Ordering::SeqCst) {
        std::thread::sleep(TICK);
        let (alive, port) = {
            let mut state = shared.state();
            let alive = state
                .child
                .as_mut()
                .is_some_and(|child| matches!(child.try_wait(), Ok(None)));
            (alive, state.port)
        };
        if alive && checked_at.elapsed() >= HEALTH_EVERY {
            checked_at = Instant::now();
            failures = if healthy(&agent, port) {
                0
            } else {
                failures + 1
            };
        }
        if alive && failures < HEALTH_FAILURES {
            continue;
        }

        let delay = next_delay(&mut backoff, &mut ready_at);
        let dead = {
            let mut state = shared.state();
            state.ready = false;
            state.child.take()
        };
        if let Some(child) = dead {
            tracing::warn!("server stopped answering; restarting in {delay:?}");
            end(child);
        }
        let waiting = Instant::now();
        while waiting.elapsed() < delay && !shared.stopping.load(Ordering::SeqCst) {
            std::thread::sleep(TICK);
        }
        if shared.stopping.load(Ordering::SeqCst) {
            break;
        }
        match spawn(launch) {
            Ok((child, port)) => {
                let mut state = shared.state();
                state.child = Some(child);
                state.port = port;
            }
            Err(error) => {
                tracing::error!("could not restart the server: {error}");
                continue;
            }
        }
        match wait_ready(shared, launch) {
            Ok(()) => {
                {
                    let mut state = shared.state();
                    state.restarts += 1;
                    state.ready = true;
                }
                failures = 0;
                ready_at = Some(Instant::now());
                checked_at = Instant::now();
            }
            Err(error) => {
                tracing::error!("restart failed: {error}");
                failures = HEALTH_FAILURES;
            }
        }
    }
}

impl Supervisor {
    /// Starts the server and returns once it answers `/health`.
    pub fn start(launch: Launch) -> Result<Self, SidecarError> {
        let (child, port) = spawn(&launch)?;
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                child: Some(child),
                port,
                ready: false,
                restarts: 0,
            }),
            stopping: AtomicBool::new(false),
        });
        let mut supervisor = Self {
            shared: shared.clone(),
            monitor: None,
        };
        // On failure, dropping `supervisor` ends the child.
        wait_ready(&shared, &launch)?;
        shared.state().ready = true;
        supervisor.monitor = Some(std::thread::spawn(move || monitor(&shared, &launch)));
        Ok(supervisor)
    }

    /// Current address, or `None` while restarting: the old port may belong to
    /// someone else by then. A restart may move ports, so ask each time.
    pub fn url(&self) -> Option<String> {
        let state = self.shared.state();
        state
            .ready
            .then(|| format!("http://127.0.0.1:{}", state.port))
    }

    /// Process id of the server, or of its guard.
    pub fn pid(&self) -> Option<u32> {
        self.shared.state().child.as_ref().map(Child::id)
    }

    pub fn restarts(&self) -> u32 {
        self.shared.state().restarts
    }
}

impl Drop for Supervisor {
    fn drop(&mut self) {
        self.shared.stopping.store(true, Ordering::SeqCst);
        if let Some(monitor) = self.monitor.take() {
            let _ = monitor.join();
        }
        let child = self.shared.state().child.take();
        if let Some(child) = child {
            end(child);
        }
    }
}

/// Runs `program` and kills it when this process's input closes, which the system
/// does however the parent ends: exit, crash or kill, on all three systems.
pub fn guard(program: &Path, args: &[OsString]) -> i32 {
    let mut child = match Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(error) => {
            eprintln!("could not run {}: {error}", program.display());
            return 127;
        }
    };
    let orphaned = Arc::new(AtomicBool::new(false));
    let flag = orphaned.clone();
    std::thread::spawn(move || {
        let mut sink = [0; 64];
        while matches!(io::stdin().read(&mut sink), Ok(1..)) {}
        flag.store(true, Ordering::SeqCst);
    });
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.code().unwrap_or(1),
            Ok(None) if !orphaned.load(Ordering::SeqCst) => std::thread::sleep(TICK),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return 0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::net::{TcpListener, TcpStream};
    use std::process::{Command, Stdio};
    use std::time::Instant;

    use super::*;

    /// Not a test: the process the other tests supervise. It answers `/health`
    /// and exits on `/die`.
    #[test]
    #[ignore = "helper process"]
    fn fake_server() {
        let Ok(port) = std::env::var("FAKE_PORT") else {
            return;
        };
        let listener = TcpListener::bind(format!("127.0.0.1:{port}")).expect("bind");
        println!("fake server listening");
        for stream in listener.incoming() {
            let mut stream = stream.expect("connection");
            let mut first = String::new();
            BufReader::new(&stream)
                .read_line(&mut first)
                .expect("request");
            let _ = stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            if first.contains("/die") {
                std::process::exit(1);
            }
        }
    }

    /// Not a test: runs `guard` around the fake server, as `yai __guard` does.
    #[test]
    #[ignore = "helper process"]
    fn fake_guard() {
        if std::env::var("FAKE_GUARD").is_err() {
            return;
        }
        let args = helper("fake_server");
        let code = guard(&std::env::current_exe().expect("exe"), &args);
        std::process::exit(code);
    }

    fn helper(name: &str) -> Vec<OsString> {
        ["--ignored", "--exact", "--nocapture", "--test-threads=1"]
            .iter()
            .map(OsString::from)
            .chain([format!("sidecar::tests::{name}").into()])
            .collect()
    }

    fn launch(name: &str) -> Launch {
        let log =
            std::env::temp_dir().join(format!("yai-sidecar-{name}-{}.log", std::process::id()));
        let _ = std::fs::remove_file(&log);
        Launch {
            program: std::env::current_exe().expect("exe"),
            args: helper("fake_server"),
            port_args: Box::new(|port| {
                (
                    Vec::new(),
                    vec![("FAKE_PORT".into(), port.to_string().into())],
                )
            }),
            guard: Vec::new(),
            log,
            startup_timeout: Duration::from_secs(20),
        }
    }

    fn get(url: &str) -> bool {
        ureq::get(url).call().is_ok()
    }

    fn wait_for(limit: Duration, mut done: impl FnMut() -> bool) -> bool {
        let start = Instant::now();
        while start.elapsed() < limit {
            if done() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        false
    }

    #[test]
    fn restarts_a_dead_server_within_five_seconds() {
        let launch = launch("restart");
        let log = launch.log.clone();
        let server = Supervisor::start(launch).expect("start");
        let url = || server.url().expect("ready");
        let first = url();
        assert!(first.starts_with("http://127.0.0.1:"));
        assert!(get(&format!("{first}/health")));

        let _ = get(&format!("{first}/die"));
        let died = Instant::now();
        assert!(wait_for(Duration::from_secs(5), || server.restarts() == 1));
        assert!(died.elapsed() < Duration::from_secs(5));
        assert!(get(&format!("{}/health", url())));
        let log = std::fs::read_to_string(log).expect("log");
        assert!(log.contains("fake server listening"), "{log}");
    }

    #[test]
    fn backoff_keeps_growing_while_restarts_fail() {
        let long_ago = Instant::now().checked_sub(STABLE_AFTER * 2).expect("clock");
        let mut ready_at = Some(long_ago);
        let mut backoff = MAX_BACKOFF;
        assert_eq!(next_delay(&mut backoff, &mut ready_at), FIRST_BACKOFF);
        // It never came back up, so the old uptime must not count again.
        assert_eq!(next_delay(&mut backoff, &mut ready_at), FIRST_BACKOFF * 2);
        assert_eq!(next_delay(&mut backoff, &mut ready_at), FIRST_BACKOFF * 4);
    }

    /// Ctrl+C reaches the whole terminal group; the guard must survive it to clean up.
    #[cfg(unix)]
    #[test]
    fn the_guard_has_its_own_process_group() {
        let group = |pid: u32| {
            let out = Command::new("ps")
                .args(["-o", "pgid=", "-p", &pid.to_string()])
                .output()
                .expect("ps");
            String::from_utf8_lossy(&out.stdout).trim().to_owned()
        };
        let mut launch = launch("group");
        launch.args = Vec::new();
        launch.guard = std::iter::once(std::env::current_exe().expect("exe").into())
            .chain(helper("fake_guard"))
            .collect();
        let port_args = launch.port_args;
        launch.port_args = Box::new(move |port| {
            let (args, mut env) = port_args(port);
            env.push(("FAKE_GUARD".into(), "1".into()));
            (args, env)
        });
        let server = Supervisor::start(launch).expect("start");
        let pid = server.pid().expect("pid");
        assert_eq!(group(pid), pid.to_string());
    }

    #[test]
    fn stopping_ends_the_child_with_and_without_a_guard() {
        for guarded in [false, true] {
            let mut launch = launch(if guarded { "stop-guard" } else { "stop" });
            if guarded {
                // The harness would reject the server's own flags given twice.
                launch.args = Vec::new();
                launch.guard = std::iter::once(std::env::current_exe().expect("exe").into())
                    .chain(helper("fake_guard"))
                    .collect();
                let port_args = launch.port_args;
                launch.port_args = Box::new(move |port| {
                    let (args, mut env) = port_args(port);
                    env.push(("FAKE_GUARD".into(), "1".into()));
                    (args, env)
                });
            }
            let server = Supervisor::start(launch).expect("start");
            let url = format!("{}/health", server.url().expect("ready"));
            assert!(get(&url));
            drop(server);
            assert!(
                wait_for(Duration::from_secs(5), || !get(&url)),
                "guarded: {guarded}"
            );
        }
    }

    #[test]
    fn the_guard_kills_the_child_when_its_parent_goes_away() {
        let port = free_port().expect("port");
        let mut parent = Command::new(std::env::current_exe().expect("exe"))
            .args(helper("fake_guard"))
            .env("FAKE_GUARD", "1")
            .env("FAKE_PORT", port.to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .expect("guard");
        let open = || TcpStream::connect(("127.0.0.1", port)).is_ok();
        assert!(wait_for(Duration::from_secs(20), open));
        // What the system does to the pipe when a parent dies, however it dies.
        drop(parent.stdin.take());
        assert!(wait_for(Duration::from_secs(5), || !open()));
        let _ = parent.wait();
    }

    #[test]
    fn a_server_that_never_starts_is_an_error_that_names_the_log() {
        let mut launch = launch("broken");
        launch.args = vec!["--no-such-flag".into()];
        let log = launch.log.clone();
        let error = Supervisor::start(launch).err().expect("error");
        assert!(
            matches!(&error, SidecarError::Exited { log: path } if *path == log),
            "{error}"
        );
    }

    /// Set `YAI_LLAMA_SERVER` to run against the real binary, without a model.
    #[test]
    #[ignore = "needs llama-server"]
    fn a_real_llama_server_is_restarted_after_being_killed() {
        let program = std::env::var_os("YAI_LLAMA_SERVER").expect("YAI_LLAMA_SERVER");
        let mut launch = launch("real");
        launch.program = program.into();
        launch.args = Vec::new();
        launch.port_args = Box::new(|port| {
            let args = ["--host", "127.0.0.1", "--port", &port.to_string()];
            (args.iter().map(OsString::from).collect(), Vec::new())
        });
        let server = Supervisor::start(launch).expect("start");
        let pid = server.pid().expect("running").to_string();
        let killed = Instant::now();
        assert!(
            Command::new("kill")
                .args(["-9", &pid])
                .status()
                .expect("kill")
                .success()
        );
        assert!(wait_for(Duration::from_secs(5), || server.restarts() == 1));
        println!("back after {:?}", killed.elapsed());
        let url = format!("{}/health", server.url().expect("ready"));
        assert!(get(&url));
        drop(server);
        assert!(wait_for(Duration::from_secs(5), || !get(&url)));
    }
}
