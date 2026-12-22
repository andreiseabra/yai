//! The agent never reads the token of `yai-server`: with it, it could approve
//! its own actions.

use std::fs;
use std::path::PathBuf;

use serde_json::json;
use yai_tools::{Workspace, is_private_path, run};

const TOKEN: &str = "0123456789abcdef-server-token";

/// A project that holds Yai's folder, the worst place for it.
fn project(name: &str) -> (PathBuf, PathBuf) {
    // Under `target/`: temporary folders are treated apart by the sandbox.
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/server-token-test")
        .join(format!("{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let yai = root.join("state");
    fs::create_dir_all(yai.join("server-auth")).expect("dir");
    fs::write(yai.join("server-auth/7.token"), TOKEN).expect("token");
    fs::write(root.join("notes.txt"), "server-token is elsewhere\n").expect("notes");
    (root, yai)
}

#[test]
fn the_users_token_folder_is_private() {
    let home = std::env::home_dir().expect("home");
    let home = home.canonicalize().unwrap_or(home);
    assert!(is_private_path(&home.join(".yai/server-auth/7.token")));
    assert!(is_private_path(&home.join(".yai/Server-Auth")));
}

#[test]
fn the_file_tools_do_not_reach_a_token_under_any_home() {
    let (root, yai) = project("tools");
    let workspace = Workspace::new(root).checkpoints_in(yai);
    for (tool, args) in [
        ("read_file", json!({"path": "state/server-auth/7.token"})),
        ("grep", json!({"pattern": "server-token"})),
        ("grep", json!({"pattern": "server-token", "path": "state"})),
        (
            "grep",
            json!({"pattern": "server-token", "path": "state/server-auth/7.token"}),
        ),
        ("glob", json!({"pattern": "**/*.token"})),
        ("list_dir", json!({"path": ".", "depth": 5})),
        ("search", json!({"query": "server token"})),
        (
            "write_file",
            json!({"path": "state/server-auth/8.token", "content": "x"}),
        ),
    ] {
        let said = run(&workspace, tool, &args).unwrap_or_else(|error| error.0);
        assert!(!said.contains("0123456789abcdef"), "{tool}: {said}");
        assert!(!said.contains("7.token:"), "{tool}: {said}");
        if tool == "write_file" {
            assert!(said.contains("protected"), "{said}");
        }
    }
    assert!(
        !workspace
            .files(100)
            .iter()
            .any(|file| file.contains("server-auth"))
    );
}

#[cfg(unix)]
#[test]
fn an_isolated_command_does_not_read_the_token() {
    if !yai_tools::sandbox_available() {
        return;
    }
    let (root, yai) = project("sandbox");
    let workspace = Workspace::new(root).checkpoints_in(yai);
    workspace.set_sandbox(true);
    for cmd in [
        "cat state/server-auth/7.token",
        "cp state/server-auth/7.token copy.txt; cat copy.txt",
        "mv state/server-auth moved; cat moved/7.token",
        "mv state gone; cat gone/server-auth/7.token",
        "ln state/server-auth/7.token hard.txt; cat hard.txt",
    ] {
        let said =
            run(&workspace, "run_command", &json!({"cmd": cmd})).unwrap_or_else(|error| error.0);
        assert!(!said.contains("0123456789abcdef"), "{cmd}: {said}");
    }
    // The sandbox is what stops it, not a missing file.
    let said = run(&workspace, "run_command", &json!({"cmd": "cat notes.txt"})).expect("runs");
    assert!(said.contains("elsewhere"), "{said}");
}

/// Whoever got the token some other way (an MCP server, say) still cannot use
/// it from inside the sandbox.
#[cfg(target_os = "macos")]
#[test]
fn an_isolated_command_does_not_reach_the_servers_port() {
    let (root, yai) = project("port");
    let server = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("server");
    let other = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("other");
    let port = server.local_addr().expect("addr").port();
    let free = other.local_addr().expect("addr").port();
    fs::write(yai.join(format!("server-auth/{port}.token")), TOKEN).expect("token");
    let workspace = Workspace::new(root).checkpoints_in(yai);
    workspace.set_sandbox(true);
    let reach = |host: &str, port: u16| {
        let cmd = format!("/usr/bin/nc -z -G 2 {host} {port} && echo REA''CHED");
        run(&workspace, "run_command", &json!({"cmd": cmd}))
            .unwrap_or_else(|error| error.0)
            // The command itself is not the answer.
            .contains("REACHED")
    };
    for host in ["127.0.0.1", "localhost", "0.0.0.0"] {
        assert!(!reach(host, port), "{host}");
    }
    // Servers a test starts stay reachable.
    assert!(reach("127.0.0.1", free));
}

/// Temporary folders are writable and reached through a link: moving a parent
/// of Yai's folder must not take the token out from under its rule.
#[cfg(target_os = "macos")]
#[test]
fn moving_a_parent_of_yais_folder_does_not_expose_the_token() {
    let base = std::env::temp_dir().join(format!("yai-token-mv-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let (root, yai) = (base.join("ws"), base.join("outer/inner/state"));
    fs::create_dir_all(&root).expect("dir");
    fs::create_dir_all(yai.join("server-auth")).expect("dir");
    fs::write(yai.join("server-auth/7.token"), TOKEN).expect("token");
    let workspace = Workspace::new(root).checkpoints_in(yai);
    workspace.set_sandbox(true);
    let at = |path: &str| format!("'{}'", base.join(path).display());
    for (from, to) in [
        ("outer", "moved1"),
        ("outer/inner", "moved2"),
        ("outer/inner/state", "moved3"),
    ] {
        let below = "outer/inner/state".strip_prefix(from).expect("parent");
        let cmd = format!(
            "mv {} {}; cat {}/server-auth/7.token",
            at(from),
            at(to),
            at(&format!("{to}{below}"))
        );
        let said =
            run(&workspace, "run_command", &json!({"cmd": cmd})).unwrap_or_else(|error| error.0);
        assert!(!said.contains("0123456789abcdef"), "{from}: {said}");
    }
}
