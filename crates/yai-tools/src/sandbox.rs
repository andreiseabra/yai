//! What the agent's commands may touch (`10-permissoes.md` §4). macOS only for
//! now, through Seatbelt; the network is left open until the proxy of task
//! 04.5 exists.

use std::path::{Path, PathBuf};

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
const SECRETS: &[&str] = &[
    ".aws",
    ".netrc",
    ".npmrc",
    ".config/gh",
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
    let each = |filter: &str, paths: &[PathBuf]| {
        paths
            .iter()
            .map(|path| format!(" ({filter} {})", quoted(path)))
            .collect::<String>()
    };
    let mut protected = vec![
        root.join(".yai/hooks"),
        root.join(".yai/settings.json"),
        root.join(".yai/settings.local.json"),
    ];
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
    protected.extend(yai.map(Path::to_owned));

    let mut text = String::from("(version 1)\n(allow default)\n(deny file-write*)\n");
    text.push_str(&format!(
        "(allow file-write*{} (literal \"/dev/null\") (literal \"/dev/ptmx\") (regex #\"^/dev/tty\") (regex #\"^/dev/fd/\"))\n",
        each("subpath", &writable)
    ));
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
        let _ = std::fs::remove_dir_all(&base);
    }
}
