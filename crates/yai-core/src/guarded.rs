//! Actions no rule and no mode short of full access releases
//! (`10-permissoes.md` §5). Like every rule about command text this is a
//! guard against mistakes; the sandbox is what holds.

/// Whether a line must be confirmed by the user each time.
pub(crate) fn must_confirm(line: &str) -> bool {
    // Quotes are dropped so that `bash -c '…'` shows what it runs.
    let plain = line.replace(['"', '\''], " ");
    plain.split([';', '|', '&', '\n', '(', ')', '`']).any(one)
}

fn one(command: &str) -> bool {
    let words: Vec<&str> = command.split_whitespace().collect();
    let has = |wanted: &[&str]| words.iter().any(|w| wanted.contains(w));
    // The program may come after `sudo`, `env` or a `NAME=value`.
    let runs = |name: &str| words.iter().any(|w| w.rsplit('/').next() == Some(name));
    if runs("sudo") || runs("doas") || runs("msiexec") || runs("installer") {
        return true;
    }
    if [
        "apt", "apt-get", "dnf", "yum", "pacman", "brew", "winget", "choco",
    ]
    .iter()
    .any(|manager| runs(manager))
        && has(&["install", "-S", "upgrade"])
    {
        return true;
    }
    if (runs("npm") || runs("pnpm") || runs("yarn")) && has(&["-g", "--global", "publish"]) {
        return true;
    }
    // Instructions for every later session are the user's to add.
    if runs("yai") && has(&["skills"]) && has(&["add", "remove", "new"]) {
        return true;
    }
    if runs("yai") && has(&["mcp"]) && has(&["add", "remove", "new", "test"]) {
        return true;
    }
    if runs("cargo") && has(&["install", "publish", "yank"]) {
        return true;
    }
    if runs("git") {
        let rewrites = has(&["filter-branch", "filter-repo"]);
        let forced = has(&["push"])
            && words.iter().any(|w| {
                w.starts_with("--force")
                    || w.starts_with("--mirror")
                    || w.starts_with("--del")
                    || w.starts_with('+')
                    || (w.len() > 1 && w.starts_with(':'))
                    || (w.starts_with('-') && !w.starts_with("--") && w.contains(['f', 'd']))
            });
        return rewrites || forced;
    }
    // Deleting everything, or anything outside the project.
    runs("rm")
        && words.iter().any(|w| {
            matches!(*w, "." | "./" | "*" | "./*" | "/")
                || w.starts_with('/')
                || w.starts_with('~')
                || w.starts_with("$HOME")
                || w.split('/').any(|part| part == "..")
        })
        // `/bin/rm` itself is not a target.
        && !words.iter().all(|w| w.ends_with("rm") || w.starts_with('-'))
}
