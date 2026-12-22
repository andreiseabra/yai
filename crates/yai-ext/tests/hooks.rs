//! Hooks: what they are told, and that they only tighten.

use std::path::Path;

use serde_json::json;
use yai_ext::hooks::{Event, declared};
#[cfg(unix)]
use yai_ext::hooks::{Gate, Hooks};

#[cfg(unix)]
fn hooks(settings: serde_json::Value) -> Hooks {
    let found = declared(&settings).expect("hooks");
    let environment = std::env::vars_os().collect();
    Hooks::new(found, &std::env::temp_dir(), environment)
}

#[test]
fn a_wrong_declaration_is_refused() {
    assert!(declared(&json!({"hooks": {"pre_tools": []}})).is_err());
    assert!(declared(&json!({"hooks": {"stop": [{"cmd": "x"}]}})).is_err());
    assert!(declared(&json!({})).expect("none").is_empty());
    assert_eq!(Event::PreTool.name(), "pre_tool");
    assert!(Path::new("/").exists() || cfg!(windows));
}

#[cfg(unix)]
#[tokio::test]
async fn hooks_refuse_ask_and_add_context() {
    let hooks = hooks(json!({"hooks": {
        "pre_tool": [
            {"match": "run_command", "command": "echo no >&2; exit 2"},
            {"match": "edit_file|write_file", "command": "echo '{\"decision\":\"ask\"}'"},
            {"match": "read_file", "command": "echo '{\"decision\":\"allow\"}'"},
            {"match": "grep", "command": "exit 1"},
            {"match": "glob", "command": "echo log; echo '{\"decision\":\"deny\"}'"}
        ],
        "post_tool": [{"match": "edit_file", "command": "printf '{\"context\":\"%s\"}' \"$(grep -o write_me)\""}],
        "session_start": [{"command": "echo '{\"context\":\"branch main\"}'"}],
        "stop": [{"command": "echo '{\"continue\":\"run the tests\"}'"}]
    }}));
    let args = json!({"path": "write_me"});
    assert_eq!(
        hooks.pre_tool("run_command", &args).await,
        Gate::Deny("no".into())
    );
    assert_eq!(hooks.pre_tool("write_file", &args).await, Gate::Ask);
    assert_eq!(hooks.pre_tool("read_file", &args).await, Gate::Pass);
    assert!(matches!(hooks.pre_tool("grep", &args).await, Gate::Deny(_)));
    assert!(matches!(hooks.pre_tool("glob", &args).await, Gate::Deny(_)));
    // What it is told arrives on its input.
    let added = hooks.post_tool("edit_file", &args, "ok").await;
    assert_eq!(added.as_deref(), Some("write_me"));
    assert_eq!(hooks.session_start().await.as_deref(), Some("branch main"));
    assert_eq!(hooks.stop("done").await.as_deref(), Some("run the tests"));
}
