//! What the agent's commands may touch (`10-permissoes.md` §4): Seatbelt on
//! macOS, bubblewrap on Linux, nothing yet on Windows. The network is left open
//! until the proxy of task 04.5 exists.

use std::path::{Path, PathBuf};

use crate::confine::SERVER_AUTH;

/// Where build tools keep what they fetched, under the home folder. Narrow on
/// purpose: a folder with programs that run later would outlive the sandbox.
const CACHES: &[&str] = &[
    ".cargo/registry",
    ".cargo/git",
    ".cargo/.package-cache",
    ".cargo/.package-cache-mutate",
    ".cargo/.global-cache",
    ".npm/_cacache",
    ".npm/_logs",
    ".cache/pip",
    ".cache/uv",
    "go/pkg/mod",
    "Library/Caches/go-build",
    "Library/Caches/pip",
    "Library/pnpm/store",
];

/// Credentials besides the folders the file tools never open.
/// The audit log in Yai's folder: it holds the commands of every project.
const LOG: [&str; 2] = ["audit.db", "audit.db-journal"];

const SECRETS: &[&str] = &[
    ".npmrc",
    ".cargo/credentials",
    ".cargo/credentials.toml",
    ".docker/config.json",
    ".kube",
    ".git-credentials",
    ".bash_history",
    ".zsh_history",
];

/// What, inside a repository's folder, decides which programs git runs.
const GIT_RUNS: &[&str] = &["hooks", "config", "config.worktree", "commondir", "modules"];

/// How far down the project other repositories are looked for.
const DEPTH: usize = 3;

/// `.git` of the project and of the repositories already inside it.
fn repositories(root: &Path) -> Vec<PathBuf> {
    let mut found = vec![root.join(".git")];
    let mut folders = vec![(root.to_owned(), 0)];
    while let Some((folder, depth)) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            if name == ".git" {
                found.push(entry.path());
            } else if depth < DEPTH
                && name != "node_modules"
                && name != "target"
                && entry.file_type().is_ok_and(|kind| kind.is_dir())
            {
                folders.push((entry.path(), depth + 1));
            }
        }
    }
    found.sort();
    found.dedup();
    found
}

/// The path as asked for and where it really leads: a link must not be a way in.
fn both(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = paths.iter().map(|path| real(path)).collect();
    all.extend(paths);
    all.sort();
    all.dedup();
    all
}

/// A path as a string of the profile language.
fn quoted(path: &Path) -> String {
    let text = path
        .to_string_lossy()
        .replace('\\', r"\\")
        .replace('"', "\\\"");
    format!("\"{text}\"")
}

/// The real location, which is what the system checks.
fn real(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_owned())
}

/// The program that starts the shell inside the sandbox, with its arguments.
pub(crate) struct Wrapper {
    pub program: PathBuf,
    pub args: Vec<String>,
    /// Protected paths that did not exist: what a mount cannot cover is removed
    /// once the command is gone.
    pub created: Vec<PathBuf>,
    /// The proxy the command must use: it reaches nothing else outside.
    pub proxy: Option<u16>,
}

/// Only this machine is reachable: the proxy, and the servers a test starts.
const NETWORK: &str = "(deny network*)\n\
    (allow network-bind network-inbound (local ip \"localhost:*\"))\n\
    (allow network* (remote ip \"localhost:*\"))\n";

/// The ports of the servers that left a token in either of Yai's folders. One
/// started after the command is not among them.
fn server_ports(home: Option<&Path>, yai: Option<&Path>) -> Vec<u16> {
    let folders = [
        yai.map(|yai| yai.join(SERVER_AUTH)),
        home.map(|home| home.join(".yai").join(SERVER_AUTH)),
    ];
    let mut ports: Vec<u16> = folders
        .into_iter()
        .flatten()
        .filter_map(|folder| std::fs::read_dir(folder).ok())
        .flat_map(|entries| entries.flatten())
        .filter_map(|entry| {
            let name = entry.file_name();
            name.to_str()?.strip_suffix(".token")?.parse().ok()
        })
        .collect();
    ports.sort_unstable();
    ports.dedup();
    ports
}

/// The real location of what may not exist yet: links are followed in the
/// part that does.
fn resolved(path: &Path) -> PathBuf {
    path.ancestors()
        .find_map(|existing| {
            let rest = path.strip_prefix(existing).ok()?;
            Some(existing.canonicalize().ok()?.join(rest))
        })
        .unwrap_or_else(|| path.to_owned())
}

/// `None` where there is no way to isolate here.
/// Whether commands can be isolated on this system.
pub fn available() -> bool {
    cfg!(target_os = "macos") || (cfg!(target_os = "linux") && bubblewrap().is_some())
}

/// `tty` is the command's own pseudo-terminal, where there is one to name.
pub(crate) fn wrapper(
    root: &Path,
    home: Option<&Path>,
    yai: Option<&Path>,
    tty: Option<&Path>,
) -> Option<Wrapper> {
    if cfg!(target_os = "macos") {
        // `YAI_NETWORK=open` leaves the network as it is.
        let open = std::env::var("YAI_NETWORK").as_deref() == Ok("open");
        let proxy = (!open).then(crate::proxy::port).flatten();
        let mut text = profile(root, home, yai);
        if let Some(tty) = tty {
            text.push_str(&format!(
                "(allow file-read* file-write* (literal {}))\n",
                quoted(tty)
            ));
        }
        if !open {
            text.push_str(NETWORK);
        }
        // Last, so that nothing above opens them again: `yai-server` obeys
        // whoever holds its token, and a command may have got it elsewhere.
        // It wins because it names a narrower operation than the allow above
        // (`network*`): between two of the same one, the system kept the allow.
        for port in server_ports(home, yai) {
            text.push_str(&format!(
                "(deny network-outbound (remote ip \"localhost:{port}\"))\n"
            ));
        }
        return Some(Wrapper {
            program: "/usr/bin/sandbox-exec".into(),
            args: vec!["-p".into(), text],
            created: Vec::new(),
            proxy,
        });
    }
    if cfg!(target_os = "linux") {
        // A mount covers only what exists: a server started after the command
        // must find its folder already hidden.
        if let Some(yai) = yai.filter(|yai| yai.is_dir()) {
            private_folder(&yai.join(SERVER_AUTH));
        }
        return Some(Wrapper {
            program: bubblewrap()?.to_owned(),
            args: mounts(root, home, yai),
            created: missing(root),
            proxy: None,
        });
    }
    None
}

fn private_folder(folder: &Path) {
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    // Already there, or nowhere to make it: the server makes its own.
    let _ = builder.create(folder);
}

/// Where `bwrap` is, when it can really make a sandbox here: some systems have
/// it installed and forbid the namespaces it needs.
pub(crate) fn bubblewrap() -> Option<&'static Path> {
    static FOUND: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    FOUND
        .get_or_init(|| {
            // Never from the current folder or a relative entry of `PATH`.
            std::env::split_paths(&std::env::var_os("PATH")?)
                .map(|folder| folder.join("bwrap"))
                .filter(|path| path.is_absolute() && path.is_file())
                .find(|path| {
                    std::process::Command::new(path)
                        // With the namespaces of the real run, or it says nothing.
                        .args(NAMESPACES)
                        .args([
                            "--ro-bind",
                            "/",
                            "/",
                            "--proc",
                            "/proc",
                            "--",
                            "/bin/sh",
                            "-c",
                            ":",
                        ])
                        .output()
                        .is_ok_and(|out| out.status.success())
                })
        })
        .as_deref()
}

/// Its own processes: nothing outside can be seen, signalled or read through
/// `/proc`, and everything it started ends with it.
const NAMESPACES: [&str; 3] = ["--unshare-user", "--unshare-pid", "--unshare-ipc"];

/// What git would run that does not exist yet in the project's repositories.
fn missing(root: &Path) -> Vec<PathBuf> {
    let root = real(root);
    repositories(&root)
        .iter()
        .filter(|git| !git.is_file())
        .flat_map(|git| GIT_RUNS.iter().map(move |name| git.join(name)))
        .chain(own_files(&root))
        .filter(|path| path.symlink_metadata().is_err())
        .collect()
}

/// What in a project steers Yai: commands may read it, never write it.
fn own_files(root: &Path) -> Vec<PathBuf> {
    [
        "hooks",
        "skills",
        "agents",
        "settings.json",
        "settings.local.json",
        "mcp.json",
    ]
    .iter()
    .map(|name| root.join(".yai").join(name))
    .collect()
}

/// The mounts of `bwrap`, the whole system read-only first; later ones cover
/// earlier ones.
fn mounts(root: &Path, home: Option<&Path>, yai: Option<&Path>) -> Vec<String> {
    let root = real(root);
    let home = home.map(real);
    let mut args: Vec<String> = NAMESPACES.map(String::from).to_vec();
    // The system's sockets (session bus, systemd, containers) and everyone's
    // temporary files are ways out: both folders start empty. The name server's
    // settings live under `/run` and stay.
    args.extend(
        [
            "--ro-bind",
            "/",
            "/",
            "--dev",
            "/dev",
            "--proc",
            "/proc",
            "--tmpfs",
            "/run",
            "--ro-bind-try",
            "/run/systemd/resolve",
            "/run/systemd/resolve",
            "--ro-bind-try",
            "/run/NetworkManager",
            "/run/NetworkManager",
            "--ro-bind-try",
            "/run/resolvconf",
            "/run/resolvconf",
            "--tmpfs",
            "/tmp",
            "--tmpfs",
            "/var/tmp",
            "--setenv",
            "TMPDIR",
            "/tmp",
        ]
        .map(String::from),
    );
    let mut mount = |flag: &str, from: &Path, to: &Path| {
        args.extend([flag, &from.to_string_lossy(), &to.to_string_lossy()].map(String::from));
    };
    // A project that holds the whole home would make every file of it writable.
    let writable = !home.as_ref().is_some_and(|home| home.starts_with(&root));
    if writable {
        mount("--bind", &root, &root);
    }
    if let Some(home) = &home {
        for cache in CACHES {
            let path = home.join(cache);
            mount("--bind-try", &path, &path);
        }
    }
    let repositories = repositories(&root);
    if writable {
        // A mount point cannot be renamed, but a folder above one can: every
        // folder on the way to a protected one is made a mount point too.
        let own = root.join(".yai");
        // Nor may a folder above Yai's own be moved away.
        let real_yai = yai.map(resolved);
        let yai_parent = real_yai
            .as_deref()
            .filter(|yai| {
                let cached = |home: &PathBuf| CACHES.iter().any(|c| yai.starts_with(home.join(c)));
                yai.starts_with(&root) || home.as_ref().is_some_and(cached)
            })
            .and_then(Path::parent);
        let mut pinned: Vec<PathBuf> = repositories
            .iter()
            .chain([&own])
            .map(PathBuf::as_path)
            .chain(yai_parent)
            .flat_map(|folder| folder.ancestors().take_while(|a| *a != root))
            .filter(|folder| folder.is_dir())
            .map(Path::to_owned)
            .collect();
        // Parents before what is inside them.
        pinned.sort();
        pinned.dedup();
        for folder in &pinned {
            mount("--bind", folder, folder);
        }
    }
    let mut protected = own_files(&root);
    for git in &repositories {
        if git.is_file() {
            protected.push(git.clone());
        }
        protected.extend(GIT_RUNS.iter().map(|name| git.join(name)));
    }
    protected.extend(yai.map(Path::to_owned));
    for path in protected {
        mount("--ro-bind-try", &path, &path);
    }
    // Secrets are covered: an empty folder, or nothing to read in a file.
    let secrets = home.iter().flat_map(|home| {
        let private = crate::confine::PRIVATE.iter().chain(SECRETS);
        private.map(move |path| home.join(path))
    });
    let sockets = home
        .iter()
        .flat_map(|home| [home.join(".docker/run"), home.join(".1password")]);
    let log = yai.iter().flat_map(|yai| LOG.map(|name| yai.join(name)));
    let token = yai.map(|yai| yai.join(SERVER_AUTH));
    for path in both(secrets.chain(sockets).chain(log).chain(token).collect()) {
        let path = real(&path);
        if path.is_dir() {
            args.extend(["--tmpfs".into(), path.to_string_lossy().into_owned()]);
        } else if path.exists() {
            let path = path.to_string_lossy().into_owned();
            args.extend(["--ro-bind".into(), "/dev/null".into(), path]);
        }
    }
    args.push("--".into());
    args
}

/// Later rules win, so what is protected inside the project comes last.
pub(crate) fn profile(root: &Path, home: Option<&Path>, yai: Option<&Path>) -> String {
    let root = real(root);
    let home = home.map(real);
    let mut writable: Vec<PathBuf> = vec!["/private/tmp".into(), "/private/var/folders".into()];
    // A project that holds the whole home would make every file of it writable.
    if !home.as_ref().is_some_and(|home| home.starts_with(&root)) {
        writable.push(root.clone());
    }
    let mut hidden = Vec::new();
    if let Some(home) = &home {
        writable.extend(CACHES.iter().map(|cache| home.join(cache)));
        let private = crate::confine::PRIVATE.iter().chain(SECRETS);
        hidden.extend(private.map(|path| home.join(path)));
    }
    if let Some(yai) = yai {
        // The log may not exist yet: its folder is what can be resolved.
        let folder = real(yai);
        hidden.extend(LOG.map(|name| folder.join(name)));
        hidden.extend(LOG.map(|name| yai.join(name)));
        hidden.extend([folder.join(SERVER_AUTH), yai.join(SERVER_AUTH)]);
    }
    let each = |filter: &str, paths: &[PathBuf]| {
        paths
            .iter()
            .map(|path| format!(" ({filter} {})", quoted(path)))
            .collect::<String>()
    };
    let mut protected = own_files(&root);
    // Renaming a folder above a protected path would take the path out from
    // under its rule.
    let mut pinned = vec![root.join(".yai")];
    pinned.extend(root.ancestors().map(Path::to_owned));
    for git in repositories(&root) {
        // A file named `.git` says where the real one is.
        if git.is_file() {
            protected.push(git.clone());
        }
        protected.extend(GIT_RUNS.iter().map(|name| git.join(name)));
        pinned.push(git);
    }
    // The same for Yai's folders wherever they can be moved from: the project,
    // a temporary folder or a cache, under their real names.
    let writable_really: Vec<PathBuf> = writable.iter().map(|path| resolved(path)).collect();
    let folders = [
        yai.map(Path::to_owned),
        home.as_ref().map(|h| h.join(".yai")),
    ];
    for folder in folders.into_iter().flatten().map(|f| resolved(&f)) {
        if writable_really.iter().any(|area| folder.starts_with(area)) {
            pinned.extend(folder.ancestors().map(Path::to_owned));
        }
    }
    protected.extend(yai.map(Path::to_owned));

    let mut text = String::from("(version 1)\n(allow default)\n(deny file-write*)\n");
    text.push_str(&format!(
        "(allow file-write*{} (literal \"/dev/null\") (literal \"/dev/ptmx\") (literal \"/dev/tty\") (regex #\"^/dev/fd/\"))\n",
        each("subpath", &writable)
    ));
    // Every other terminal is someone's: the user's shells among them. Those the
    // command makes itself carry the extension the system gives for it.
    text.push_str(
        "(deny file-read* file-write* (regex #\"^/dev/(tty|pty)[p-w]\"))\n\
         (allow pseudo-tty)\n\
         (allow file-read* file-write* (require-all (regex #\"^/dev/ttys[0-9]+\") \
         (extension \"com.apple.sandbox.pty\")))\n",
    );
    text.push_str(&format!(
        "(deny file-write*{})\n",
        each("subpath", &both(protected))
    ));
    text.push_str(&format!(
        "(deny file-write-unlink{})\n",
        each("literal", &both(pinned))
    ));
    if !hidden.is_empty() {
        text.push_str(&format!(
            "(deny file-read*{})\n",
            each("subpath", &both(hidden))
        ));
    }
    // Ways of asking something outside the sandbox to act.
    text.push_str("(deny lsopen)\n(deny appleevent-send)\n");
    text.push_str(
        "(deny network-outbound (remote unix-socket (path-regex #\"/docker[^/]*[.]sock$\")))\n",
    );
    text
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use std::process::Command;

    fn run(profile: &str, script: &str) -> bool {
        Command::new("/usr/bin/sandbox-exec")
            .args(["-p", profile, "/bin/sh", "-c", script])
            .output()
            .expect("sandbox-exec")
            .status
            .success()
    }

    /// The user's terminals are ttys too: a command reaches its own only.
    #[test]
    fn a_command_reaches_no_terminal_but_its_own() {
        use portable_pty::{PtySize, native_pty_system};
        let open = || {
            native_pty_system()
                .openpty(PtySize::default())
                .expect("pty")
        };
        let (own, other) = (open(), open());
        let name = |pair: &portable_pty::PtyPair| pair.master.tty_name().expect("name");
        let (own, other) = (name(&own), name(&other));
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let wrapper = wrapper(&root, None, None, Some(&own)).expect("wrapper");
        let text = &wrapper.args[1];
        let write = |tty: &Path| run(text, &format!("echo x > '{}'", tty.display()));
        let read = |tty: &Path| run(text, &format!("exec 3<'{}'", tty.display()));

        assert!(!write(&other), "{text}");
        assert!(!read(&other), "{text}");
        assert!(write(&own), "{text}");
        assert!(read(&own));
        // A terminal the command makes for itself still works.
        assert!(run(
            text,
            "python3 -c 'import os,pty; m,s=pty.openpty(); n=os.ttyname(s); os.close(s); \
             s=os.open(n,os.O_RDWR|os.O_NOCTTY); os.write(s,b\"x\"); assert os.read(m,1)==b\"x\"'"
        ));
        assert!(run(text, "script -q /dev/null true </dev/null"));
    }

    #[test]
    fn writes_stay_in_the_project_and_keys_stay_unread() {
        // Under `target/`, which is neither a temporary folder nor the project.
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/sandbox-test")
            .join(std::process::id().to_string());
        let (root, home, yai) = (base.join("ws"), base.join("home"), base.join("ws/state"));
        for folder in [
            root.join(".git/hooks"),
            root.join(".yai"),
            home.join(".ssh"),
            yai.clone(),
        ] {
            std::fs::create_dir_all(folder).expect("folder");
        }
        std::fs::write(home.join(".ssh/id_test"), "secret").expect("key");
        let profile = profile(&root, Some(&home), Some(&yai));
        let at = |path: &Path| format!("'{}'", path.display());
        let write = |path: PathBuf| run(&profile, &format!("echo x > {}", at(&path)));

        assert!(write(root.join("main.rs")), "{profile}");
        assert!(write(root.join(".git/HEAD")));
        assert!(!write(base.join("outside")));
        assert!(!write(home.join(".profile")));
        assert!(!write(root.join(".git/hooks/pre-commit")));
        assert!(!write(root.join(".git/config")));
        assert!(!write(root.join(".yai/settings.local.json")));
        assert!(!write(yai.join("trusted.json")));
        assert!(!run(
            &profile,
            &format!("mkdir -p {}", at(&root.join(".yai/skills/x")))
        ));
        std::fs::write(yai.join("audit.db"), "x").expect("log");
        assert!(!write(yai.join("audit.db")));
        assert!(!run(
            &profile,
            &format!("cat {}", at(&yai.join("audit.db")))
        ));
        // Moving the folder away would have taken the rules with it.
        assert!(!run(&profile, &format!("cd {} && mv .git g", at(&root))));
        assert!(!write(root.join(".git/commondir")));
        // A new project inside this one is still possible.
        let new = "mkdir -p sub/.git && echo x > sub/.git/config";
        assert!(run(&profile, &format!("cd {} && {new}", at(&root))));
        // A project that holds the home folder writes nowhere in it.
        let wide = self::profile(&base, Some(&home), None);
        assert!(!run(
            &wide,
            &format!("echo x > {}", at(&home.join(".zshrc")))
        ));
        let key = at(&home.join(".ssh/id_test"));
        assert!(!run(&profile, &format!("cat {key}")));
        assert!(run(&profile, &format!("cat {}", at(&root.join("main.rs")))));
        // The network ends at this machine.
        let closed = format!("{profile}{NETWORK}");
        assert!(!run(&closed, "curl -sm 5 https://1.1.1.1 -o /dev/null"));
        // A server of the command's own still answers it.
        let local = "python3 -c 'import socket as s; a=s.socket(); a.bind((\"127.0.0.1\",0)); \
            a.listen(); s.create_connection(a.getsockname()).close()'";
        assert!(run(&closed, local));
        let _ = std::fs::remove_dir_all(&base);
    }
}

#[cfg(all(test, target_os = "linux"))]
mod linux_tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn writes_stay_in_the_project_and_keys_stay_unread() {
        let Some(bwrap) = bubblewrap() else {
            // The CI installs it: there, not having it is a failure.
            assert!(std::env::var_os("YAI_CI_OS").is_none(), "no bubblewrap");
            return;
        };
        // Under `target/`: `/tmp` is writable inside the sandbox.
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/sandbox-test")
            .join(std::process::id().to_string());
        let (root, home) = (base.join("ws"), base.join("home"));
        for folder in [
            root.join(".git/hooks"),
            root.join(".yai"),
            home.join(".ssh"),
            root.join("vendor/lib/.git"),
        ] {
            std::fs::create_dir_all(folder).expect("folder");
        }
        std::fs::write(root.join(".git/config"), "").expect("config");
        std::fs::write(home.join(".ssh/id_test"), "secret").expect("key");
        let base = real(&base);
        let (root, home) = (base.join("ws"), base.join("home"));
        let args = mounts(&root, Some(&home), None);
        let run = |script: String| {
            Command::new(bwrap)
                .args(&args)
                .args(["/bin/sh", "-c", &script])
                .output()
                .expect("bwrap")
        };
        let ok = |script: String| run(script).status.success();
        let at = |path: PathBuf| format!("'{}'", path.display());

        let made = run(format!("echo x > {}", at(root.join("main.rs"))));
        assert!(made.status.success(), "{made:?}");
        assert!(!ok(format!("echo x > {}", at(base.join("outside")))));
        assert!(!ok(format!("echo x > {}", at(home.join(".profile")))));
        assert!(!ok(format!(
            "echo x > {}",
            at(root.join(".git/hooks/pre-commit"))
        )));
        assert!(!ok(format!("echo x > {}", at(root.join(".git/config")))));
        assert!(!ok(format!("cd {} && mv .git g", at(root.clone()))));
        assert!(!ok(format!("cat {}", at(home.join(".ssh/id_test")))));
        // Another repository's folder cannot be moved out from under its rules.
        assert!(!ok(format!("cd {} && mv vendor v", at(root.clone()))));
        // Nothing of the host's processes or system sockets is there.
        assert!(!ok(format!("kill -0 {}", std::process::id())));
        assert!(!ok("test -e /run/dbus/system_bus_socket".into()));
        let _ = std::fs::remove_dir_all(&base);
    }
}
