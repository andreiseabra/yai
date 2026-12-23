//! HTTP and WebSocket server exposing the core (`docs/plano/07-api-remota.md`
//! §3 and §4), and the client `yai --connect` uses.
//!
//! Whoever holds the token drives an agent that runs commands: the server
//! listens on the loopback address only, and every request has to show it.

pub mod app;
pub mod attach;
mod claim;
pub mod client;
mod ext;
pub mod feed;
pub mod host;
pub mod markdown;
mod models;
pub mod relay;
mod routes;
mod terminal;
mod token;

use std::future::Future;
use std::io::Write;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use hyper::server::conn::http1;
use hyper_util::rt::{TokioIo, TokioTimer};
use hyper_util::service::TowerToHyperService;
use tokio::net::TcpListener;
use tokio::sync::{Notify, Semaphore};
use yai_core::Core;
use yai_tools::Terminals;

pub use claim::Claim;
pub use models::{ModelSource, RuntimeSource};

use token::{Token, TokenFile};

/// Connections being served at once.
const CONNECTIONS: usize = 64;
/// How long a connection has to send its request's headers.
const HEADER_WAIT: Duration = Duration::from_secs(3);

#[derive(Debug, thiserror::Error)]
pub enum ServerError {
    #[error("Yai's folder is outside the user profile, where others could read the token")]
    HomeOutsideProfile,
    #[error("could not listen on the loopback address: {0}")]
    Listen(std::io::Error),
    #[error("could not write the access token: {0}")]
    Token(std::io::Error),
    #[error("the server could not start: {0}")]
    Serve(std::io::Error),
    #[error("a server is already running in the background for this folder")]
    AlreadyRunning,
}

/// A server that is listening and not yet answering.
pub struct Server {
    core: Core,
    /// The user's shells: they end with the server.
    terminals: Arc<Terminals>,
    listener: TcpListener,
    addr: SocketAddr,
    router: axum::Router,
    /// Raised by a client that asks the server to leave.
    asked_to_stop: Arc<Notify>,
    /// Set by a program that is the server alone: once told to stop it is ended
    /// by force after a while, removing these files.
    bounded: Option<Vec<PathBuf>>,
    /// Removes the token when the server goes, however it goes.
    _file: TokenFile,
}

impl Server {
    /// Listens on a port of the system's choosing and leaves a new token under
    /// `home` for the clients of this user.
    pub async fn bind(core: Core, home: &Path) -> Result<Self, ServerError> {
        Self::bind_with(core, home, false).await
    }

    /// As [`Self::bind`]; `stoppable` lets whoever holds the token end the
    /// server, which is how the app ends one it left in the background.
    pub async fn bind_with(core: Core, home: &Path, stoppable: bool) -> Result<Self, ServerError> {
        let models = ModelSource::builtin();
        Self::bind_from(core, home, stoppable, models).await
    }

    /// [`Self::bind_with`] with another catalogue and download site, which only
    /// the program embedding the server chooses: no client can.
    pub async fn bind_from(
        core: Core,
        home: &Path,
        stoppable: bool,
        models: ModelSource,
    ) -> Result<Self, ServerError> {
        // Only the profile's own permissions keep the token private there.
        let profile = std::env::home_dir();
        if cfg!(windows) && !profile.is_some_and(|profile| within(home, &profile)) {
            return Err(ServerError::HomeOutsideProfile);
        }
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .map_err(ServerError::Listen)?;
        let addr = listener.local_addr().map_err(ServerError::Listen)?;
        let token = Token::new().map_err(ServerError::Token)?;
        let file = token.write(home, addr.port()).map_err(ServerError::Token)?;
        let asked_to_stop = Arc::new(Notify::new());
        let stop = stoppable.then(|| asked_to_stop.clone());
        let terminals = Arc::new(Terminals::default());
        let router = routes::router(
            core.clone(),
            terminals.clone(),
            token,
            addr.port(),
            folders(home),
            home.to_owned(),
            stop,
            models,
        );
        Ok(Self {
            core,
            terminals,
            listener,
            addr,
            router,
            asked_to_stop,
            bounded: None,
            _file: file,
        })
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// Answers until `shutdown` ends. Open connections are not waited for: an
    /// event stream never ends by itself.
    pub async fn run(self, shutdown: impl Future<Output = ()>) -> Result<(), ServerError> {
        tokio::select! {
            () = accept(self.listener, self.router) => {}
            () = shutdown => {}
            () = self.asked_to_stop.notified() => {}
        }
        if let Some(files) = self.bounded {
            leave_by_force(files);
        }
        // Shells, turns and commands end here: nothing may outlive the server.
        let terminals = self.terminals.clone();
        if let Err(error) = tokio::task::spawn_blocking(move || terminals.close_all()).await {
            tracing::warn!(%error, "could not close the terminals");
        }
        self.core.shutdown(COMMANDS_END_WITHIN).await;
        self.core.save_cache().await;
        Ok(())
    }
}

/// Anyone on this machine can open a connection, token or not: they are few at
/// a time, each has to say its request at once and carries only one. An event
/// stream stops counting once it is open, which takes the token.
async fn accept(listener: TcpListener, router: axum::Router) {
    let slots = Arc::new(Semaphore::new(CONNECTIONS));
    let mut http = http1::Builder::new();
    http.timer(TokioTimer::new())
        .header_read_timeout(HEADER_WAIT)
        .keep_alive(false);
    loop {
        // Never closed.
        let Ok(slot) = slots.clone().acquire_owned().await else {
            return;
        };
        let stream = match listener.accept().await {
            Ok((stream, _)) => stream,
            Err(error) => {
                // Out of descriptors, for instance: do not spin on it.
                tracing::warn!(%error, "could not accept a connection");
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
        };
        let service = TowerToHyperService::new(router.clone());
        let connection = http
            .serve_connection(TokioIo::new(stream), service)
            .with_upgrades();
        tokio::spawn(async move {
            // What goes wrong here is between hyper and that client.
            let _ = connection.await;
            drop(slot);
        });
    }
}

/// Whether `folder`, which may not exist yet, is inside `profile`.
fn within(folder: &Path, profile: &Path) -> bool {
    let parts = |path: &Path| -> Option<Vec<String>> {
        let real = path.ancestors().find_map(|existing| {
            let rest = path.strip_prefix(existing).ok()?;
            Some(existing.canonicalize().ok()?.join(rest))
        })?;
        real.components()
            .map(|part| match part {
                Component::ParentDir => None,
                part => Some(part.as_os_str().to_string_lossy().to_lowercase()),
            })
            .collect()
    };
    match (parts(folder), parts(profile)) {
        (Some(folder), Some(profile)) => folder.starts_with(&profile),
        _ => false,
    }
}

/// What an error message must not spell out, with what to say instead.
fn folders(home: &Path) -> Vec<(PathBuf, &'static str)> {
    let mut all = Vec::new();
    let user = std::env::home_dir();
    for (folder, name) in [(Some(home.to_owned()), "<yai>"), (user, "~")] {
        let Some(folder) = folder.filter(|f| f.parent().is_some()) else {
            continue;
        };
        if let Ok(real) = folder.canonicalize() {
            all.push((real, name));
        }
        all.push((folder, name));
    }
    // The longer one first, or the shorter would leave its tail behind.
    all.sort_by_key(|(folder, _)| std::cmp::Reverse(folder.as_os_str().len()));
    all
}

/// Binds, says the address on standard output and serves until the program is
/// asked to stop. What `yai serve` and `yai-server` do.
pub fn run_blocking(core: Core, home: &Path) -> Result<(), ServerError> {
    run_blocking_with(core, home, Lifetime::UntilSignal, None)
}

/// When the server ends, besides being signalled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lifetime {
    UntilSignal,
    /// Also when standard input closes: the system does that however the
    /// program that started us ends, crash and kill included.
    UntilParentGone,
    /// Also when a client with the token asks.
    UntilAsked,
}

/// How long leaving may take, whatever asked for it.
const LEAVE_WITHIN: Duration = Duration::from_secs(10);
/// How long commands being stopped have to be gone.
const COMMANDS_END_WITHIN: Duration = Duration::from_secs(5);

/// A tool or a model still loading could keep the process up for long: after a
/// while it is ended by force. What it started is held by pipes that close with
/// it.
fn leave_by_force(files: Vec<PathBuf>) {
    std::thread::spawn(move || {
        std::thread::sleep(LEAVE_WITHIN);
        for file in files {
            let _ = std::fs::remove_file(file);
        }
        std::process::exit(0);
    });
}

/// Ends when standard input does.
fn parent_gone() -> impl Future<Output = ()> {
    let (gone, waiting) = tokio::sync::oneshot::channel::<()>();
    std::thread::spawn(move || {
        let mut sink = [0; 64];
        let mut input = std::io::stdin();
        while matches!(std::io::Read::read(&mut input, &mut sink), Ok(1..)) {}
        let _ = gone.send(());
    });
    async move {
        let _ = waiting.await;
    }
}

/// [`run_blocking`] with another end. A server left in the background needs the
/// [`Claim`] of its folder, taken before anything costly is started.
pub fn run_blocking_with(
    core: Core,
    home: &Path,
    lifetime: Lifetime,
    claim: Option<Claim>,
) -> Result<(), ServerError> {
    log_to_stderr();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(ServerError::Serve)?;
    runtime.block_on(async {
        // Listening for signals first: one that came early must not leave the
        // token behind.
        let stop = stop_signal();
        let mut server = Server::bind_with(core, home, lifetime == Lifetime::UntilAsked).await?;
        let url = format!("http://{}", server.addr());
        let mut files = vec![server._file.path().to_owned()];
        if let Some(claim) = &claim {
            claim.publish(&url).map_err(ServerError::Serve)?;
            files.push(claim.url_file().to_owned());
        }
        server.bounded = Some(files);
        let gone = async {
            match lifetime {
                Lifetime::UntilParentGone => parent_gone().await,
                _ => std::future::pending().await,
            }
        };
        let mut out = std::io::stdout();
        // Whoever started us reads the address from the first line.
        let _ = writeln!(out, "{url}").and_then(|()| out.flush());
        server
            .run(async {
                tokio::select! {
                    () = stop => {}
                    () = gone => {}
                }
            })
            .await
    })
}

#[cfg(unix)]
fn stop_signal() -> impl Future<Output = ()> {
    use tokio::signal::unix::{SignalKind, signal};
    let mut kinds = [
        SignalKind::interrupt(),
        SignalKind::terminate(),
        SignalKind::hangup(),
    ]
    .map(|kind| signal(kind).ok());
    async move {
        let [a, b, c] = &mut kinds;
        tokio::select! {
            () = received(a) => {}
            () = received(b) => {}
            () = received(c) => {}
        }
    }
}

#[cfg(not(unix))]
async fn stop_signal() {
    if tokio::signal::ctrl_c().await.is_err() {
        std::future::pending::<()>().await;
    }
}

#[cfg(unix)]
async fn received(signal: &mut Option<tokio::signal::unix::Signal>) {
    match signal {
        Some(signal) => {
            signal.recv().await;
        }
        None => std::future::pending().await,
    }
}

/// Requests and warnings go to standard error; nothing leaves the machine.
fn log_to_stderr() {
    use tracing::level_filters::LevelFilter;
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::util::SubscriberInitExt;

    let filter = tracing_subscriber::filter::Targets::new()
        .with_default(LevelFilter::WARN)
        .with_target("yai_server", LevelFilter::INFO);
    // Already set by whoever embeds us: theirs stays.
    let _ = tracing_subscriber::registry()
        .with(tracing_subscriber::fmt::layer().with_writer(std::io::stderr))
        .with(filter)
        .try_init();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_folders_inside_the_profile_are_taken() {
        let base = std::env::temp_dir().join(format!("yai-within-{}", std::process::id()));
        let profile = base.join("me");
        std::fs::create_dir_all(&profile).expect("dir");
        assert!(within(&profile.join(".yai"), &profile));
        assert!(within(&profile.join("not/yet/there"), &profile));
        assert!(!within(&base.join("shared"), &profile));
        assert!(!within(&base.join("me-too"), &profile));
        assert!(!within(&profile.join("gone/../../shared"), &profile));
    }
}
