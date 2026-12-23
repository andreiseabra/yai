//! The `llama-server` binary: which release, where it is, and how to start it.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use serde::Deserialize;

use crate::hardware::{Backend, Hardware, system_tool};
use crate::profiles::{Llm, ModelFile};
use crate::sidecar::{Launch, SidecarError, Supervisor};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::store::{Progress, StoreError, agent, fetch, sha256_of};

const BUILTIN: &str = include_str!("../../../resources/llama-server.toml");
pub const DOWNLOADS: &str = "https://github.com/ggml-org/llama.cpp/releases/download";
const BINARY: &str = if cfg!(windows) {
    "llama-server.exe"
} else {
    "llama-server"
};

#[derive(Debug, thiserror::Error)]
pub enum LlamaError {
    #[error("invalid llama-server releases file: {0}")]
    Toml(#[from] toml::de::Error),
    #[error(transparent)]
    Download(#[from] StoreError),
    #[error("{0}")]
    Io(#[from] io::Error),
    #[error("could not unpack {0}")]
    Unpack(String),
    #[error(transparent)]
    Sidecar(#[from] SidecarError),
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Releases {
    pub tag: String,
    #[serde(rename = "build")]
    pub builds: Vec<Build>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Build {
    pub os: String,
    pub arch: String,
    pub backend: String,
    /// Archives unpacked into the same folder.
    pub files: Vec<ModelFile>,
}

/// The build this machine should use, as `(os, arch, backend)`.
pub fn wanted(hardware: &Hardware) -> (&'static str, &'static str, &'static str) {
    let os = std::env::consts::OS;
    let has = |backend| hardware.gpus.iter().any(|gpu| gpu.backend == backend);
    let backend = match os {
        "macos" => "metal",
        "windows" if has(Backend::Cuda) => "cuda",
        _ if !hardware.gpus.is_empty() => "vulkan",
        _ => "cpu",
    };
    (os, std::env::consts::ARCH, backend)
}

impl Releases {
    pub fn builtin() -> Result<Self, LlamaError> {
        Ok(toml::from_str(BUILTIN)?)
    }

    /// The build for a platform, falling back to the CPU one.
    pub fn build(&self, os: &str, arch: &str, backend: &str) -> Option<&Build> {
        let find = |backend: &str| {
            self.builds
                .iter()
                .find(|b| b.os == os && b.arch == arch && b.backend == backend)
        };
        find(backend).or_else(|| find("cpu"))
    }

    fn folder(&self, home: &Path, build: &Build) -> PathBuf {
        home.join("bin")
            .join(format!("llama.cpp-{}-{}", self.tag, build.backend))
    }

    pub fn installed(&self, home: &Path, build: &Build) -> Option<PathBuf> {
        find_binary(&self.folder(home, build))
    }

    /// Downloads, verifies and unpacks a build under `home`.
    pub fn install(
        &self,
        home: &Path,
        build: &Build,
        base_url: &str,
        progress: &mut dyn FnMut(Progress<'_>),
    ) -> Result<PathBuf, LlamaError> {
        self.install_cancellable(home, build, base_url, &AtomicBool::new(false), progress)
    }

    /// [`Self::install`] that stops downloading when `cancel` is raised.
    pub fn install_cancellable(
        &self,
        home: &Path,
        build: &Build,
        base_url: &str,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(Progress<'_>),
    ) -> Result<PathBuf, LlamaError> {
        if let Some(binary) = self.installed(home, build) {
            return Ok(binary);
        }
        let downloads = home.join("downloads");
        fs::create_dir_all(&downloads)?;
        let folder = self.folder(home, build);
        // One install at a time: a second one would unpack over the first.
        let lock = fs::File::create(downloads.join("install.lock"))?;
        let stop = || match cancel.load(Ordering::SeqCst) {
            true => Err(StoreError::Cancelled),
            false => Ok(()),
        };
        loop {
            match lock.try_lock() {
                Ok(()) => break,
                Err(fs::TryLockError::WouldBlock) => {
                    stop()?;
                    std::thread::sleep(Duration::from_millis(100));
                }
                Err(fs::TryLockError::Error(error)) => return Err(error.into()),
            }
        }
        if let Some(binary) = self.installed(home, build) {
            return Ok(binary);
        }
        fs::create_dir_all(folder.parent().unwrap_or(home))?;
        // Unpacked aside and renamed, so a half install is never picked up.
        let mut staging = folder.clone().into_os_string();
        staging.push(".partial");
        let staging = PathBuf::from(staging);
        let _ = fs::remove_dir_all(&staging);
        fs::create_dir_all(&staging)?;
        let agent = agent();
        for file in &build.files {
            let url = format!("{base_url}/{}/{}", self.tag, file.path);
            let archive = downloads.join(&file.path);
            fetch(
                &agent,
                &url,
                &archive,
                file,
                Duration::from_secs(60),
                cancel,
                progress,
            )?;
            // `fetch` trusts its note of an earlier check; what is unpacked and then
            // run is read again.
            if !sha256_of(&archive, cancel)?.eq_ignore_ascii_case(&file.sha256) {
                fs::remove_file(&archive)?;
                return Err(StoreError::HashMismatch {
                    file: file.path.clone(),
                }
                .into());
            }
            stop()?;
            // The system's tar reads both formats: bsdtar on Windows and macOS.
            let status = Command::new(system_tool("tar"))
                .arg("-xf")
                .arg(&archive)
                .arg("-C")
                .arg(&staging)
                .status()?;
            if !status.success() {
                return Err(LlamaError::Unpack(file.path.clone()));
            }
        }
        // Extra archives (CUDA libraries) sit at the top: move them next to the binary.
        let binary = find_binary(&staging).ok_or_else(|| LlamaError::Unpack(BINARY.to_owned()))?;
        if let Some(beside) = binary.parent().filter(|parent| *parent != staging) {
            for entry in fs::read_dir(&staging)? {
                let entry = entry?;
                if entry.file_type()?.is_file() {
                    fs::rename(entry.path(), beside.join(entry.file_name()))?;
                }
            }
        }
        // On disk before the name says it is installed.
        sync_all(&staging)?;
        stop()?;
        let _ = fs::remove_dir_all(&folder);
        fs::rename(&staging, &folder)?;
        for file in &build.files {
            for suffix in ["", ".lock", ".sha256"] {
                let _ = fs::remove_file(downloads.join(format!("{}{suffix}", file.path)));
            }
        }
        let _ = lock.unlock();
        self.installed(home, build)
            .ok_or_else(|| LlamaError::Unpack(BINARY.to_owned()))
    }
}

/// Flushes every file under `folder` to disk. Links are not followed.
fn sync_all(folder: &Path) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_dir() {
            sync_all(&entry.path())?;
        } else if kind.is_file() {
            // Windows only flushes through a handle that may write.
            fs::OpenOptions::new()
                .read(true)
                .write(cfg!(windows))
                .open(entry.path())?
                .sync_all()?;
        }
    }
    // A folder's own entries; Windows cannot open one like this.
    #[cfg(unix)]
    fs::File::open(folder)?.sync_all()?;
    Ok(())
}

/// Looks in `folder` and its immediate subfolders.
fn find_binary(folder: &Path) -> Option<PathBuf> {
    let direct = folder.join(BINARY);
    if direct.is_file() {
        return Some(direct);
    }
    fs::read_dir(folder)
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path().join(BINARY))
        .find(|path| path.is_file())
}

/// `YAI_LLAMA_SERVER`, then the pinned build under `home`, then the `PATH`.
pub fn locate(home: &Path, hardware: &Hardware) -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("YAI_LLAMA_SERVER") {
        return Some(path.into());
    }
    let releases = Releases::builtin().ok()?;
    let (os, arch, backend) = wanted(hardware);
    releases
        .build(os, arch, backend)
        .and_then(|build| releases.installed(home, build))
        .or_else(|| {
            let path = std::env::var_os("PATH").unwrap_or_default();
            // An app opened from the Finder gets a `PATH` without Homebrew's.
            let homebrew: &[&str] = match cfg!(target_os = "macos") {
                true => &["/opt/homebrew/bin", "/usr/local/bin"],
                false => &[],
            };
            std::env::split_paths(&path)
                .chain(homebrew.iter().map(PathBuf::from))
                .map(|folder| folder.join(BINARY))
                .find(|path| path.is_absolute() && path.is_file())
        })
}

/// Arguments for a model with its profile's parameters, without the address.
pub fn server_args(gguf: &Path, llm: &Llm) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec!["-m".into(), gguf.into()];
    let mut add = |flag: &str, value: String| args.extend([flag.into(), value.into()]);
    add("-c", llm.ctx.to_string());
    add("--cache-type-k", llm.kv_cache_type.clone());
    add("--cache-type-v", llm.kv_cache_type.clone());
    add("--reasoning-budget", llm.reasoning_budget.to_string());
    add("--spec-type", llm.spec.kind.clone());
    let draft_max = if llm.spec.kind == "ngram-mod" {
        "--spec-ngram-mod-n-max"
    } else {
        "--spec-draft-n-max"
    };
    add(draft_max, llm.spec.draft_max.to_string());
    // With "auto", leaving both unset lets llama-server fit the model itself.
    match llm.n_cpu_moe.as_deref() {
        Some("auto") => {}
        other => {
            if let Some(layers) = llm.n_gpu_layers {
                add("-ngl", layers.to_string());
            }
            if let Some(experts) = other {
                add("--n-cpu-moe", experts.to_owned());
            }
        }
    }
    args.extend(["--jinja".into(), "--no-ui".into()]);
    args
}

/// One slot, so that there is one place to save and restore, and where to.
pub fn slot_args(folder: &Path) -> Vec<OsString> {
    let mut args: Vec<OsString> = ["-np", "1", "--slot-save-path"].map(Into::into).into();
    args.push(folder.into());
    args
}

/// A running `llama-server` and the key its requests need.
pub struct LlamaServer {
    pub process: Supervisor,
    pub api_key: String,
}

/// Starts the server on a free local port. Other programs on the machine, web
/// pages included, can reach that port, so it requires a key made for this run.
pub fn start(
    binary: PathBuf,
    args: Vec<OsString>,
    home: &Path,
    guard: Vec<OsString>,
) -> Result<LlamaServer, LlamaError> {
    let mut bytes = [0; 24];
    getrandom::fill(&mut bytes).map_err(io::Error::other)?;
    let api_key: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    let key = api_key.clone();
    let process = Supervisor::start(Launch {
        program: binary,
        args,
        // The key goes in the environment: arguments are visible to other users.
        port_args: Box::new(move |port| {
            (
                ["--host", "127.0.0.1", "--port", &port.to_string()]
                    .iter()
                    .map(OsString::from)
                    .collect(),
                vec![("LLAMA_API_KEY".into(), key.clone().into())],
            )
        }),
        guard,
        log: home.join("logs").join("llama-server.log"),
        // Loading tens of GiB from a slow disk takes minutes.
        startup_timeout: Duration::from_secs(600),
    })?;
    Ok(LlamaServer { process, api_key })
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use sha2::{Digest, Sha256};

    use super::*;
    use crate::profiles::Catalog;
    use crate::store::tests::{scratch, serve};

    fn args(profile: &str) -> Vec<String> {
        let catalog = Catalog::builtin().expect("catalog");
        let profile = catalog
            .profiles
            .iter()
            .find(|p| p.id == profile)
            .expect("profile");
        server_args(Path::new("m.gguf"), &profile.llm)
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }

    fn value<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
        let at = args.iter().position(|a| a == flag)?;
        args.get(at + 1).map(String::as_str)
    }

    #[test]
    fn arguments_come_from_the_profile() {
        let small = args("P0");
        assert_eq!(value(&small, "-m"), Some("m.gguf"));
        assert_eq!(value(&small, "-c"), Some("8192"));
        assert_eq!(value(&small, "--cache-type-k"), Some("q8_0"));
        assert_eq!(value(&small, "--cache-type-v"), Some("q8_0"));
        assert_eq!(value(&small, "--reasoning-budget"), Some("2048"));
        assert_eq!(value(&small, "--spec-type"), Some("ngram-mod"));
        assert_eq!(value(&small, "--spec-ngram-mod-n-max"), Some("64"));
        assert_eq!(value(&small, "-ngl"), None);
        assert!(small.contains(&"--no-ui".to_owned()));
        // "auto" means llama-server's own fitting decides the split.
        let moe = args("P2");
        assert_eq!(value(&moe, "-ngl"), None);
        assert!(!moe.contains(&"--n-cpu-moe".to_owned()));
        assert_eq!(value(&args("P3"), "-ngl"), Some("999"));
    }

    #[test]
    fn every_platform_the_project_targets_has_a_pinned_build() {
        let releases = Releases::builtin().expect("releases");
        for (os, arch, backend) in [
            ("macos", "aarch64", "metal"),
            ("linux", "x86_64", "cpu"),
            ("linux", "x86_64", "vulkan"),
            ("linux", "aarch64", "cpu"),
            ("windows", "x86_64", "cpu"),
            ("windows", "x86_64", "vulkan"),
            ("windows", "x86_64", "cuda"),
            ("windows", "aarch64", "cpu"),
        ] {
            let build = releases.build(os, arch, backend).expect("build");
            assert!(
                build.files.iter().all(|f| f.sha256.len() == 64),
                "{os} {backend}"
            );
        }
        assert!(releases.build("macos", "x86_64", "cpu").is_none());
    }

    #[test]
    fn installs_a_release_archive_and_finds_the_binary() {
        let dir = scratch("llama");
        let source = dir.join("src/llama-b1");
        std::fs::create_dir_all(&source).expect("dir");
        std::fs::write(source.join(BINARY), b"#!/bin/sh\n").expect("binary");
        let archive = dir.join("llama.tar.gz");
        let packed = Command::new("tar")
            .arg("-czf")
            .arg(&archive)
            .arg("-C")
            .arg(dir.join("src"))
            .arg("llama-b1")
            .status()
            .expect("tar");
        assert!(packed.success());
        let body = std::fs::read(&archive).expect("archive");
        let releases = Releases {
            tag: "b1".into(),
            builds: vec![Build {
                os: "x".into(),
                arch: "y".into(),
                backend: "z".into(),
                files: vec![ModelFile {
                    path: "llama.tar.gz".into(),
                    size: body.len() as u64,
                    sha256: Sha256::digest(&body)
                        .iter()
                        .map(|b| format!("{b:02x}"))
                        .collect(),
                }],
            }],
        };
        let (url, seen) = serve(body, 0, true);
        let home = dir.join("home");
        let build = &releases.builds[0];
        assert_eq!(releases.installed(&home, build), None);
        let binary = releases
            .install(&home, build, &url, &mut |_| {})
            .expect("install");
        assert!(binary.ends_with(BINARY) && binary.exists());
        assert_eq!(releases.installed(&home, build), Some(binary.clone()));
        assert_eq!(
            releases
                .install(&home, build, &url, &mut |_| {})
                .expect("again"),
            binary
        );
        assert_eq!(seen.lock().expect("log").len(), 1);
    }

    /// A release whose archive is already in `downloads`, noted as verified.
    fn downloaded(name: &str, content: &[u8], expected: &[u8]) -> (PathBuf, Releases) {
        let home = scratch(name);
        let downloads = home.join("downloads");
        fs::create_dir_all(&downloads).expect("dir");
        let sha: String = Sha256::digest(expected)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        fs::write(downloads.join("llama.tar.gz"), content).expect("archive");
        fs::write(downloads.join("llama.tar.gz.sha256"), &sha).expect("note");
        let releases = Releases {
            tag: "b1".into(),
            builds: vec![Build {
                os: "x".into(),
                arch: "y".into(),
                backend: "z".into(),
                files: vec![ModelFile {
                    path: "llama.tar.gz".into(),
                    size: expected.len() as u64,
                    sha256: sha,
                }],
            }],
        };
        (home, releases)
    }

    fn install(
        home: &Path,
        releases: &Releases,
        cancel: &AtomicBool,
    ) -> Result<PathBuf, LlamaError> {
        let build = &releases.builds[0];
        releases.install_cancellable(home, build, "http://127.0.0.1:1", cancel, &mut |_| {})
    }

    #[test]
    fn an_archive_changed_since_it_was_noted_is_not_unpacked() {
        let (home, releases) = downloaded("llama-changed", b"evil", b"good");
        let refused = install(&home, &releases, &AtomicBool::new(false));
        assert!(
            matches!(
                refused,
                Err(LlamaError::Download(StoreError::HashMismatch { .. }))
            ),
            "{refused:?}"
        );
        assert!(!home.join("downloads/llama.tar.gz").exists());
        assert_eq!(releases.installed(&home, &releases.builds[0]), None);
    }

    #[test]
    fn a_cancel_is_heard_before_unpacking_and_while_waiting_for_another_install() {
        let cancelled = |outcome: Result<PathBuf, LlamaError>| {
            assert!(
                matches!(outcome, Err(LlamaError::Download(StoreError::Cancelled))),
                "{outcome:?}"
            );
        };
        let (home, releases) = downloaded("llama-cancel", b"good", b"good");
        cancelled(install(&home, &releases, &AtomicBool::new(true)));
        assert_eq!(releases.installed(&home, &releases.builds[0]), None);

        let held = fs::File::create(home.join("downloads/install.lock")).expect("lock");
        held.lock().expect("locked");
        let cancel = std::sync::Arc::new(AtomicBool::new(false));
        let (sender, receiver) = std::sync::mpsc::channel();
        let flag = cancel.clone();
        std::thread::spawn(move || sender.send(install(&home, &releases, &flag)));
        std::thread::sleep(Duration::from_millis(200));
        cancel.store(true, std::sync::atomic::Ordering::SeqCst);
        cancelled(
            receiver
                .recv_timeout(Duration::from_secs(10))
                .expect("still waiting for the lock"),
        );
    }

    #[cfg(unix)]
    #[test]
    fn system_tools_are_never_looked_up_by_name() {
        assert!(system_tool("tar").is_absolute());
        assert!(system_tool("no-such-tool").is_absolute());
    }
}
