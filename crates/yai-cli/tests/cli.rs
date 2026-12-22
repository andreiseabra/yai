use std::process::{Command, Output};

fn yai(args: &[&str], envs: &[(&str, &str)]) -> Output {
    let home = std::env::temp_dir().join(format!("yai-cli-{}", std::process::id()));
    let mut command = Command::new(env!("CARGO_BIN_EXE_yai"));
    command
        .args(args)
        .current_dir(std::env::temp_dir())
        .env("YAI_HOME", home)
        .env_remove("YAI_LANG")
        .envs(envs.iter().copied());
    command.output().expect("run")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn help_is_in_portuguese_unless_english_is_asked_for() {
    let help = text(&yai(&["--help"], &[]).stdout);
    for expected in [
        "Uso:",
        "Comandos:",
        "Opções",
        "exec",
        "models",
        "--permission-mode",
        "--lang",
    ] {
        assert!(help.contains(expected), "{expected}: {help}");
    }
    assert!(
        !help.contains("Commands:") && !help.contains("Usage:"),
        "{help}"
    );
    for output in [
        yai(&["--lang", "en", "--help"], &[]),
        yai(&["--help"], &[("YAI_LANG", "en")]),
    ] {
        let help = text(&output.stdout);
        assert!(
            help.contains("Usage:") && help.contains("Commands:"),
            "{help}"
        );
        assert!(!help.contains("Opções"), "{help}");
    }
    let sub = text(&yai(&["models", "--help"], &[]).stdout);
    assert!(sub.contains("Uso:") && sub.contains("pull"), "{sub}");
}

#[test]
fn what_is_not_ready_says_so_instead_of_doing_something_else() {
    for args in [
        &["acp"][..],
        &["mcp", "list"],
        &["--connect", "http://x", "hw"],
        &["--permission-mode", "plan", "hw"],
    ] {
        let output = yai(args, &[]);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(
            text(&output.stderr).contains("em breve"),
            "{args:?}: {}",
            text(&output.stderr)
        );
    }
}

#[test]
fn wrong_usage_exits_with_two() {
    for args in [
        &["--nope"][..],
        &["models", "pull"],
        &["--permission-mode", "yolo", "hw"],
        &["--lang", "fr", "hw"],
    ] {
        assert_eq!(yai(args, &[]).status.code(), Some(2), "{args:?}");
    }
    assert_eq!(yai(&["--version"], &[]).status.code(), Some(0));
}

#[test]
fn the_ready_commands_still_work() {
    let output = yai(&["models", "list"], &[]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
}

/// A folder of its own with the given project config.
fn cloned(name: &str, config: &str) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("yai-cli-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join(".yai")).expect("dir");
    std::fs::write(root.join(".yai/config.toml"), config).expect("write");
    root
}

fn yai_in(root: &std::path::Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_yai"))
        .args(args)
        .current_dir(root)
        .env("YAI_HOME", root.join("home"))
        .env_remove("YAI_LANG")
        .output()
        .expect("run")
}

#[test]
fn a_cloned_project_cannot_drive_the_terminal() {
    for (name, config) in [
        ("model", "model = \"a\\u001b]0;PWN\\u0007\""),
        ("language", "language = \"\\u001b[2J\""),
        ("mode", "permission_mode = \"\\u001b[2J\""),
    ] {
        let output = yai_in(&cloned(name, config), &["chat", "oi"]);
        assert_ne!(output.status.code(), Some(0));
        let shown = text(&output.stderr);
        assert!(!shown.contains(['\u{1b}', '\u{7}']), "{name}: {shown:?}");
    }
}

#[test]
fn options_that_would_be_ignored_are_refused() {
    for args in [
        &["--model", "x", "models", "list"][..],
        &["hw", "--model", "x"],
        &["conserte", "hw"],
    ] {
        assert_eq!(yai(args, &[]).status.code(), Some(2), "{args:?}");
    }
    // After `--` it is text: the usage stays in Portuguese.
    let error = text(&yai(&["chat", "--", "a", "--lang=en"], &[]).stderr);
    assert!(error.contains("[OPÇÕES]"), "{error}");
}

#[test]
fn a_broken_config_is_reported_and_help_still_works() {
    let root = cloned("broken", "model = ");
    let output = yai_in(&root, &["models", "list"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(text(&output.stderr).contains("config.toml"));
    assert_eq!(yai_in(&root, &["--help"]).status.code(), Some(0));
}

/// A repository can version a link to anything.
#[cfg(unix)]
#[test]
fn a_config_that_is_not_a_small_file_is_refused() {
    let root = cloned("endless", "");
    let path = root.join(".yai/config.toml");
    std::fs::remove_file(&path).expect("remove");
    std::os::unix::fs::symlink("/dev/zero", &path).expect("link");
    assert_eq!(yai_in(&root, &["models", "list"]).status.code(), Some(2));
    std::fs::remove_file(&path).expect("remove");
    std::fs::write(&path, "#".repeat(100_000)).expect("write");
    assert_eq!(yai_in(&root, &["models", "list"]).status.code(), Some(2));
}

/// The parser keeps only one side, and a lost `deny` is silent.
#[test]
fn rules_split_around_the_command_are_refused() {
    let args = [
        "--disallowed-tools",
        "Shell",
        "exec",
        "--disallowed-tools",
        "Edit",
        "-p",
        "oi",
    ];
    let output = yai(&args, &[]);
    assert_eq!(output.status.code(), Some(2), "{}", text(&output.stderr));
    assert!(text(&output.stderr).contains("--disallowed-tools"));
}

/// With no model installed the TUI says what to do, and `--plain` is its only.
#[test]
fn the_interactive_mode_needs_a_model() {
    let root = cloned("tui", "");
    let output = yai_in(&root, &["corrija os testes"]);
    assert_eq!(output.status.code(), Some(1), "{}", text(&output.stderr));
    assert!(text(&output.stderr).contains("models pull"));
    assert_eq!(yai(&["--plain", "hw"], &[]).status.code(), Some(2));
}
