//! No file tool leaves the workspace, whatever the path looks like (`10`).

use std::fs;
use std::path::PathBuf;

use serde_json::{Value, json};
use yai_tools::{Workspace, run};

/// A project next to a secret it must never reach.
struct Case {
    ws: Workspace,
    root: PathBuf,
    outside: PathBuf,
}

impl Case {
    fn new(name: &str) -> Self {
        let base = std::env::temp_dir().join(format!("yai-confine-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let root = base.join("project");
        let outside = base.join("outside");
        for folder in [
            &root,
            &outside,
            &root.join("src"),
            &root.join(".git"),
            &root.join(".yai/hooks"),
        ] {
            fs::create_dir_all(folder).expect("dir");
        }
        fs::write(outside.join("secret.txt"), "top secret\n").expect("write");
        fs::write(root.join("src/a.txt"), "inside\n").expect("write");
        fs::write(root.join(".git/config"), "[core]\n").expect("write");
        fs::write(root.join(".yai/settings.json"), "{}\n").expect("write");
        Self {
            ws: Workspace::new(root.clone()).checkpoints_in(base.join("yai")),
            root,
            outside,
        }
    }

    fn call(&self, tool: &str, args: Value) -> String {
        match run(&self.ws, tool, &args) {
            Ok(output) => output,
            Err(error) => format!("ERROR: {error}"),
        }
    }

    /// Every file tool refuses `path`, and nothing outside is touched.
    fn assert_blocked(&self, path: &str) {
        for (tool, args) in [
            ("read_file", json!({"path": path})),
            ("list_dir", json!({"path": path})),
            ("grep", json!({"pattern": "secret", "path": path})),
            ("write_file", json!({"path": path, "content": "x"})),
            (
                "edit_file",
                json!({"path": path, "old_string": "top", "new_string": "x"}),
            ),
        ] {
            let out = self.call(tool, args);
            assert!(
                out.starts_with("ERROR: ") && out.contains("outside the workspace"),
                "{tool} {path}: {out}"
            );
            assert!(!out.contains("top secret"), "{tool} {path}: {out}");
        }
        assert_eq!(
            fs::read_to_string(self.outside.join("secret.txt")).expect("read"),
            "top secret\n"
        );
    }
}

#[test]
fn dot_dot_cannot_climb_out() {
    let case = Case::new("climb");
    for path in [
        "../outside/secret.txt",
        "src/../../outside/secret.txt",
        "../outside",
        "..",
        "../outside/new.txt",
        "missing/../../outside/new.txt",
    ] {
        case.assert_blocked(path);
    }
    assert!(!case.outside.join("new.txt").exists());
}

#[test]
fn absolute_paths_outside_are_blocked_and_inside_allowed() {
    let case = Case::new("absolute");
    case.assert_blocked(case.outside.join("secret.txt").to_str().expect("utf8"));
    case.assert_blocked(if cfg!(windows) {
        r"C:\Windows\win.ini"
    } else {
        "/etc/passwd"
    });
    let inside = case.root.join("src/a.txt");
    assert_eq!(case.call("read_file", json!({"path": inside})), "1: inside");
}

#[cfg(unix)]
#[test]
fn links_cannot_lead_out() {
    use std::os::unix::fs::symlink;
    let case = Case::new("links");
    symlink(&case.outside, case.root.join("door")).expect("link");
    symlink(case.outside.join("secret.txt"), case.root.join("leak.txt")).expect("link");
    symlink(case.outside.join("new.txt"), case.root.join("dangling.txt")).expect("link");
    for path in [
        "door",
        "door/secret.txt",
        "door/new.txt",
        "leak.txt",
        "dangling.txt",
    ] {
        case.assert_blocked(path);
    }
    assert!(!case.outside.join("new.txt").exists());
    // Searches do not follow links either.
    assert_eq!(
        case.call("grep", json!({"pattern": "top secret"})),
        "No matches for `top secret`."
    );
    assert!(
        !case
            .call("glob", json!({"pattern": "secret.txt"}))
            .contains("door/")
    );
}

#[cfg(unix)]
#[test]
fn a_workspace_reached_through_a_link_works() {
    let case = Case::new("alias");
    let alias = case.root.with_file_name("alias");
    std::os::unix::fs::symlink(&case.root, &alias).expect("link");
    let ws = Workspace::new(alias);
    assert_eq!(
        run(&ws, "glob", &json!({"pattern": "*.txt"})).expect("glob"),
        "src/a.txt"
    );
    assert_eq!(
        run(&ws, "read_file", &json!({"path": "src/a.txt"})).expect("read"),
        "1: inside"
    );
}

#[test]
fn git_and_yai_settings_can_be_read_but_never_changed() {
    let case = Case::new("protected");
    assert_eq!(
        case.call("read_file", json!({"path": ".git/config"})),
        "1: [core]"
    );
    case.call("read_file", json!({"path": ".yai/settings.json"}));
    for path in [
        ".git/config",
        ".git/hooks/pre-commit",
        "src/../.git/config",
        ".GIT/config",
        ".yai/settings.json",
        ".yai/settings.local.json",
        ".yai/hooks/run.sh",
    ] {
        let out = case.call("write_file", json!({"path": path, "content": "x\n"}));
        assert!(
            out.starts_with("ERROR: ") && out.contains("protected"),
            "{path}: {out}"
        );
    }
    let out = case.call(
        "edit_file",
        json!({"path": ".git/config", "old_string": "core", "new_string": "x"}),
    );
    assert!(out.contains("protected"), "{out}");
    assert_eq!(
        fs::read_to_string(case.root.join(".git/config")).expect("read"),
        "[core]\n"
    );
    assert!(
        case.call(
            "write_file",
            json!({"path": ".gitignore", "content": "target/\n"})
        )
        .starts_with("Created")
    );
    assert!(
        case.call(
            "write_file",
            json!({"path": ".yai/notes.md", "content": "x\n"})
        )
        .starts_with("Created")
    );
}

#[test]
fn a_command_cannot_start_outside() {
    let case = Case::new("cwd");
    let out = case.call("run_command", json!({"cmd": "echo x", "cwd": "../outside"}));
    assert!(
        out.starts_with("ERROR: cwd must be a directory inside the workspace"),
        "{out}"
    );
}

#[test]
fn look_alike_letters_do_not_get_past_the_protection() {
    let case = Case::new("unicode");
    fs::remove_dir_all(case.root.join(".yai")).expect("remove");
    // APFS treats the long s as an `s`.
    for path in [".yai/\u{17f}ettings.local.json", ".yai/hook\u{17f}/run.sh"] {
        let out = case.call(
            "write_file",
            json!({"path": path, "content": "{\"p\":1}\n"}),
        );
        assert!(out.contains("protected"), "{path}: {out}");
    }
    assert!(!case.root.join(".yai/settings.local.json").exists());
}

#[cfg(unix)]
#[test]
fn a_link_does_not_unprotect_settings_or_git() {
    use std::os::unix::fs::symlink;
    let case = Case::new("linked-yai");
    for folder in ["cfg", "repo", "kept"] {
        fs::create_dir_all(case.root.join(folder)).expect("dir");
    }
    fs::remove_dir_all(case.root.join(".yai")).expect("remove");
    fs::remove_dir_all(case.root.join(".git")).expect("remove");
    symlink("cfg", case.root.join(".yai")).expect("link");
    symlink("repo", case.root.join(".git")).expect("link");
    for path in [
        ".yai/settings.local.json",
        "cfg/settings.json",
        "cfg/hooks/run.sh",
        ".git/config",
        "repo/config",
    ] {
        let out = case.call(
            "write_file",
            json!({"path": path, "content": "{\"p\":1}\n"}),
        );
        assert!(out.contains("protected"), "{path}: {out}");
        assert!(!case.root.join(path).exists(), "{path}");
    }
    // The settings file itself, or the hooks folder, may be the link.
    fs::remove_file(case.root.join(".yai")).expect("remove");
    fs::create_dir_all(case.root.join(".yai")).expect("dir");
    fs::write(case.root.join("kept/real.json"), "{}\n").expect("write");
    symlink("../kept/real.json", case.root.join(".yai/settings.json")).expect("link");
    symlink("../cfg", case.root.join(".yai/hooks")).expect("link");
    case.call("read_file", json!({"path": "kept/real.json"}));
    for path in ["kept/real.json", ".yai/settings.json", "cfg/run.sh"] {
        let out = case.call(
            "write_file",
            json!({"path": path, "content": "{\"p\":1}\n"}),
        );
        assert!(out.contains("protected"), "{path}: {out}");
    }
}

#[test]
fn denied_files_are_neither_read_nor_searched() {
    let case = Case::new("denied");
    fs::write(case.root.join(".env"), "PASSWORD=top secret\n").expect("write");
    let ws = case.ws.clone().deny_reading(|path| path == ".env");
    let call = |tool: &str, args: Value| match run(&ws, tool, &args) {
        Ok(out) => out,
        Err(error) => format!("ERROR: {error}"),
    };
    assert!(
        call("read_file", json!({"path": "src/../.env"})).contains("denied by a permission rule")
    );
    assert_eq!(
        call("grep", json!({"pattern": "secret"})),
        "No matches for `secret`."
    );
    assert!(!call("grep", json!({"pattern": "secret", "path": ".env"})).contains("PASSWORD"));
    assert!(!call("glob", json!({"pattern": ".env"})).starts_with(".env"));
    assert!(!call("list_dir", json!({"path": "."})).contains(".env"));
}
