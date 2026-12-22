//! Leaving stops what was left running in the background.

#[cfg(unix)]
#[test]
fn closing_stops_background_commands_and_starts_no_other() {
    use std::process::Command;

    use serde_json::json;
    use yai_tools::{Closing, Workspace, run};

    let root = std::env::temp_dir().join(format!("yai-closing-{}", std::process::id()));
    std::fs::create_dir_all(&root).expect("dir");
    let closing = Closing::default();
    let workspace = Workspace::new(root.clone())
        .closed_by(closing.clone())
        .unsandboxed();
    let started = run(
        &workspace,
        "run_command",
        &json!({"cmd": "nohup sleep 300", "background": true}),
    )
    .expect("start");
    let pid: String = started
        .split("pid ")
        .nth(1)
        .expect("pid")
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    let runs = || {
        Command::new("kill")
            .args(["-0", &pid])
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    };
    assert!(runs());
    closing.close();
    workspace.kill_jobs();
    assert!(!runs(), "still running");
    assert_eq!(closing.running(), 0);
    assert!(run(&workspace, "run_command", &json!({"cmd": "true"})).is_err());
    let _ = std::fs::remove_dir_all(&root);
}
