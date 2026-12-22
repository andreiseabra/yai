//! The folder's own `allow` rules wait for the user (task 04.1).

use std::fs;
use std::path::PathBuf;

use serde_json::json;
use yai_core::permissions::{Permissions, approve, pending};
use yai_protocol::{PermissionMode, PermissionRule};

fn folder(name: &str, rules: &str) -> (PathBuf, PathBuf) {
    let base = std::env::temp_dir().join(format!("yai-trust-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(base.join("ws/.yai")).expect("folder");
    fs::create_dir_all(base.join("home")).expect("folder");
    write(&base.join("ws"), rules);
    (base.join("ws"), base.join("home"))
}

fn write(root: &std::path::Path, rules: &str) {
    let text = format!(r#"{{"permissions": {{"allow": [{rules}]}}}}"#);
    fs::write(root.join(".yai/settings.json"), text).expect("settings");
}

fn decide(root: &std::path::Path, home: &std::path::Path, command: &str) -> PermissionRule {
    Permissions::load(root, home).expect("load").decide(
        PermissionMode::Manual,
        "run_command",
        &json!({"cmd": command}),
    )
}

#[test]
fn a_repository_cannot_allow_itself_and_new_rules_ask_again() {
    let (root, home) = folder("new", r#""Shell(npm test)""#);
    assert_eq!(decide(&root, &home, "npm test"), PermissionRule::Ask);
    let waiting = pending(&root, &home).expect("pending");
    assert_eq!(waiting, ["Shell(npm test)"]);
    approve(&root, &home, &waiting).expect("approve");
    assert_eq!(decide(&root, &home, "npm test"), PermissionRule::Allow);
    assert!(pending(&root, &home).expect("pending").is_empty());

    // A later commit brings another one: only the approved one holds.
    write(&root, r#""Shell(npm test)", "Shell(rm *)""#);
    assert_eq!(decide(&root, &home, "rm x"), PermissionRule::Ask);
    assert_eq!(decide(&root, &home, "npm test"), PermissionRule::Allow);
    assert_eq!(pending(&root, &home).expect("pending"), ["Shell(rm *)"]);
}

#[test]
fn what_the_user_asked_to_remember_holds_in_the_next_session() {
    let (root, home) = folder("remember", "");
    let mut session = Permissions::load(&root, &home).expect("load");
    session.remember("Shell(cargo test)").expect("remember");
    assert_eq!(decide(&root, &home, "cargo test"), PermissionRule::Allow);
    assert!(pending(&root, &home).expect("pending").is_empty());
}

#[cfg(unix)]
#[test]
fn a_link_planted_as_the_temporary_file_is_not_followed() {
    let (root, home) = folder("link", "");
    let target = home.join("victim");
    fs::write(&target, "untouched").expect("victim");
    let name = format!(".yai/settings.local.{}.tmp", std::process::id());
    std::os::unix::fs::symlink(&target, root.join(name)).expect("link");
    let mut session = Permissions::load(&root, &home).expect("load");
    session.remember("Shell(make)").expect("remember");
    assert_eq!(fs::read_to_string(&target).expect("victim"), "untouched");
}
