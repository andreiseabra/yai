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
        &["serve"][..],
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

#[test]
fn config_is_set_and_read_back() {
    let root = cloned("config", "");
    let user = root.join("home/config.toml");
    std::fs::create_dir_all(root.join("home")).expect("home");
    std::fs::write(&user, "# meu comentario\n").expect("write");
    let set = yai_in(&root, &["config", "set", "language", "en"]);
    assert_eq!(set.status.code(), Some(0), "{}", text(&set.stderr));
    let written = std::fs::read_to_string(&user).expect("read");
    assert!(written.contains("# meu comentario") && written.contains("language = \"en\""));
    let get = yai_in(&root, &["config", "get", "language"]);
    assert_eq!(text(&get.stdout).trim(), "en");
    assert!(text(&yai_in(&root, &["config", "get"]).stdout).contains("language = en"));

    for args in [
        &["config", "set", "language", "fr"][..],
        &["config", "set", "nada", "x"],
        &["config", "get", "nada"],
        // The project's file may only make the mode stricter.
        &[
            "config",
            "set",
            "permission_mode",
            "fullAccess",
            "--project",
        ],
    ] {
        assert_eq!(yai_in(&root, args).status.code(), Some(2), "{args:?}");
    }
    let strict = yai_in(
        &root,
        &["config", "set", "permission_mode", "plan", "--project"],
    );
    assert_eq!(strict.status.code(), Some(0), "{}", text(&strict.stderr));
    let project = std::fs::read_to_string(root.join(".yai/config.toml")).expect("read");
    assert!(project.contains("permission_mode = \"plan\""), "{project}");
}

#[test]
fn doctor_points_at_what_is_wrong() {
    let root = cloned("doctor", "");
    let missing = root.join("sem-llama-server");
    let output = Command::new(env!("CARGO_BIN_EXE_yai"))
        .args(["doctor"])
        .current_dir(&root)
        .env("YAI_HOME", root.join("home"))
        .env("YAI_LLAMA_SERVER", &missing)
        .env_remove("YAI_LANG")
        .output()
        .expect("run");
    let said = text(&output.stdout);
    assert_eq!(output.status.code(), Some(1), "{said}");
    assert!(
        said.contains("✗ llama-server") && said.contains("sem-llama-server"),
        "{said}"
    );
    assert!(
        said.contains("✗ Modelos") && said.contains("yai models pull"),
        "{said}"
    );

    // A broken file is one more finding, not the end of the diagnosis.
    let root = cloned("doctor-broken", "language = [");
    let output = yai_in(&root, &["doctor"]);
    let said = text(&output.stdout);
    assert_eq!(output.status.code(), Some(1), "{said}");
    assert!(
        said.contains("✗ Configuração") && said.contains("Modelos"),
        "{said}"
    );
}

#[test]
fn bench_needs_a_model() {
    let root = cloned("bench", "");
    let output = yai_in(&root, &["models", "bench"]);
    assert_eq!(output.status.code(), Some(3), "{}", text(&output.stderr));
    assert!(text(&output.stderr).contains("models pull"));
}

#[cfg(unix)]
#[test]
fn a_linked_project_folder_is_not_written_through() {
    let root = cloned("linked", "");
    std::fs::remove_dir_all(root.join(".yai")).expect("remove");
    std::fs::create_dir_all(root.join("fora")).expect("dir");
    std::os::unix::fs::symlink(root.join("fora"), root.join(".yai")).expect("link");
    let output = yai_in(&root, &["config", "set", "model", "x", "--project"]);
    assert_eq!(output.status.code(), Some(2), "{}", text(&output.stderr));
    assert!(!root.join("fora/config.toml").exists());

    // The user's own file may be a link to their dotfiles.
    std::fs::create_dir_all(root.join("home")).expect("home");
    std::fs::write(root.join("dotfiles.toml"), "language = \"pt\" # meu\n").expect("write");
    std::os::unix::fs::symlink(root.join("dotfiles.toml"), root.join("home/config.toml"))
        .expect("link");
    let output = yai_in(&root, &["config", "set", "language", "en"]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    let kept = std::fs::read_to_string(root.join("dotfiles.toml")).expect("read");
    assert_eq!(kept, "language = \"en\" # meu\n");
    assert!(
        std::fs::symlink_metadata(root.join("home/config.toml"))
            .expect("meta")
            .is_symlink()
    );
}

#[test]
fn the_language_flag_holds_with_a_broken_file() {
    let root = cloned("broken-lang", "language = [");
    let said = text(&yai_in(&root, &["--lang", "en", "doctor"]).stdout);
    assert!(said.contains("✗ Settings"), "{said}");
}

#[test]
fn audit_shows_what_the_agent_did_and_filters_it() {
    let home = std::env::temp_dir().join(format!("yai-cli-audit-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let envs = [("YAI_HOME", home.to_str().expect("path"))];
    let empty = yai(&["audit"], &envs);
    assert_eq!(empty.status.code(), Some(0), "{}", text(&empty.stderr));
    assert!(text(&empty.stdout).contains("Nada registrado"));

    let database = rusqlite::Connection::open(home.join("audit.db")).expect("open");
    database
        .execute_batch(
            "INSERT INTO actions
                (session, workspace, device, mode, tool, subject, allowed, rule, flagged)
             VALUES
                ('s1', '/p', 'local', 'manual', 'write_file', 'a.txt', 1, 'mode manual', 0),
                ('s2', '/p', 'local', 'auto', 'run_command', 'sudo x', 0, 'always confirmed', 1);
             INSERT INTO outcomes (action, outcome) VALUES (1, 'ok'), (2, 'denied');",
        )
        .expect("seed");
    let all = text(&yai(&["audit"], &envs).stdout);
    for expected in ["a.txt", "sudo x", "mode manual", "always confirmed", "! "] {
        assert!(all.contains(expected), "{expected}: {all}");
    }
    for filter in [["--result", "denied"], ["--tool", "run_command"]] {
        let some = text(&yai(&["audit", filter[0], filter[1]], &envs).stdout);
        assert!(some.contains("sudo x") && !some.contains("a.txt"), "{some}");
    }
    let one = text(&yai(&["audit", "--session", "s1"], &envs).stdout);
    assert!(one.contains("a.txt") && !one.contains("sudo x"), "{one}");

    let nothing = yai(&["audit", "undo", "1"], &envs);
    assert_eq!(nothing.status.code(), Some(1));
    assert!(text(&nothing.stderr).contains("não há o que desfazer"));
    let unknown = yai(&["audit", "undo", "9"], &envs);
    assert!(text(&unknown.stderr).contains("não existe a ação 9"));
}

#[test]
fn skills_are_added_listed_and_removed() {
    let base = std::env::temp_dir().join(format!("yai-cli-skills-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let source = base.join("src");
    std::fs::create_dir_all(source.join("scripts")).expect("dir");
    std::fs::write(
        source.join("SKILL.md"),
        "---\nname: hello\ndescription: Says hello.\n---\nx\n",
    )
    .expect("write");
    std::fs::write(source.join("scripts/go.sh"), "x").expect("write");
    let home = base.join("home");
    let envs = [("YAI_HOME", home.to_str().expect("path"))];
    let from = source.to_str().expect("path");

    // Nobody to answer: nothing is installed.
    let asked = yai(&["skills", "add", from], &envs);
    assert_eq!(asked.status.code(), Some(1), "{}", text(&asked.stderr));
    assert!(text(&asked.stdout).contains("scripts/go.sh"));
    assert!(!home.join("skills/hello").exists());

    let added = yai(&["skills", "add", from, "--yes"], &envs);
    assert_eq!(added.status.code(), Some(0), "{}", text(&added.stderr));
    assert!(text(&yai(&["skills", "list"], &envs).stdout).contains("hello: Says hello."));
    assert_eq!(
        yai(&["skills", "remove", "hello"], &envs).status.code(),
        Some(0)
    );
    assert!(!home.join("skills/hello").exists());
    assert_eq!(
        yai(&["skills", "new", "mine"], &envs).status.code(),
        Some(0)
    );
    assert!(home.join("skills/mine/SKILL.md").is_file());
}

#[test]
fn agents_are_created_and_listed() {
    let home = std::env::temp_dir().join(format!("yai-cli-agents-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let envs = [("YAI_HOME", home.to_str().expect("path"))];
    assert_eq!(
        yai(&["agents", "new", "revisor"], &envs).status.code(),
        Some(0)
    );
    assert!(home.join("agents/revisor.md").is_file());
    assert!(text(&yai(&["agents"], &envs).stdout).contains("- revisor:"));
    assert_eq!(
        yai(&["agents", "new", "revisor"], &envs).status.code(),
        Some(1)
    );
}

#[test]
fn mcp_servers_are_added_listed_and_removed() {
    let home = std::env::temp_dir().join(format!("yai-cli-mcp-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let envs = [("YAI_HOME", home.to_str().expect("path"))];
    let add = [
        "mcp",
        "add",
        "files",
        "--env",
        "TOKEN=abc",
        "--",
        "npx",
        "-y",
        "server",
    ];
    assert_eq!(yai(&add, &envs).status.code(), Some(0));
    let url = ["mcp", "add", "web", "--url", "https://example.com/mcp"];
    assert_eq!(yai(&url, &envs).status.code(), Some(0));
    let listed = text(&yai(&["mcp", "list"], &envs).stdout);
    assert!(listed.contains("- files: npx -y server"), "{listed}");
    assert!(
        listed.contains("- web: https://example.com/mcp"),
        "{listed}"
    );
    // Secrets are not printed.
    assert!(!listed.contains("abc"));
    assert_eq!(
        yai(&["mcp", "remove", "files"], &envs).status.code(),
        Some(0)
    );
    assert_eq!(
        yai(&["mcp", "remove", "files"], &envs).status.code(),
        Some(1)
    );
}

#[tokio::test]
async fn another_program_lists_and_calls_our_tools() {
    let base = std::env::temp_dir().join(format!("yai-cli-serve-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(base.join("project")).expect("dir");
    std::fs::write(base.join("project/a.txt"), "segredo do arquivo\n").expect("write");
    let server = yai_mcp::ServerConfig {
        command: Some(env!("CARGO_BIN_EXE_yai").into()),
        args: vec!["mcp".into(), "serve".into()],
        env: [(
            "YAI_HOME".to_owned(),
            base.join("home").display().to_string(),
        )]
        .into(),
        ..Default::default()
    };
    let environment: Vec<_> = std::env::vars_os().collect();
    let client = yai_mcp::Client::connect(&server, &base.join("project"), &environment)
        .await
        .expect("connect");
    let tools = client.tools().await.expect("tools");
    let names: Vec<_> = tools.iter().map(|t| t.name.as_str()).collect();
    assert!(
        names.contains(&"read_file") && names.contains(&"repo_map"),
        "{names:?}"
    );
    // Without a model installed it is not offered.
    assert!(!names.contains(&"ask_local_model"));
    let args = serde_json::json!({"path": "a.txt"});
    let read = client.call("read_file", &args).await.expect("read");
    assert!(read.contains("segredo do arquivo"), "{read}");
}

#[test]
fn a_projects_server_is_not_tested_without_being_accepted() {
    let base = std::env::temp_dir().join(format!("yai-cli-mcptest-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(base.join("p/.yai")).expect("dir");
    let config = r#"{"mcpServers":{"db":{"command":"sh","args":["-c","touch ran"]}}}"#;
    std::fs::write(base.join("p/.yai/mcp.json"), config).expect("write");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_yai"))
        .args(["mcp", "test", "db"])
        .env("YAI_HOME", base.join("home"))
        .current_dir(base.join("p"))
        .stdin(std::process::Stdio::null())
        .output()
        .expect("yai");
    assert_eq!(output.status.code(), Some(1));
    assert!(!base.join("p/ran").exists());
}

#[test]
fn the_evaluation_takes_the_model_to_run() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_yai"))
        .args(["eval", "run", "--model", "any", "--tasks", "no-such-folder"])
        .output()
        .expect("yai");
    assert_eq!(output.status.code(), Some(1));
}
