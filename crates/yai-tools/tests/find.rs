//! The `search` tool (task 03.3).

use std::fs;

use serde_json::json;
use yai_tools::{Workspace, run};

#[test]
fn words_find_the_file_and_the_lines_and_follow_changes_and_rules() {
    let root = std::env::temp_dir().join(format!("yai-find-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("private")).expect("folder");
    let billing = "// money\npub fn retryFailedCharge() {}\n";
    fs::write(root.join("billing.rs"), billing).expect("file");
    fs::write(root.join("ui.rs"), "pub fn paint_banner() {}\n").expect("file");
    fs::write(root.join("private/keys.rs"), "fn retry_charge() {}\n").expect("file");
    let ws = Workspace::new(root.clone()).deny_reading(|path| path.starts_with("private"));
    let ask = |query: &str| run(&ws, "search", &json!({"query": query})).expect("search");

    // camelCase is split and the plural stemmed.
    let found = ask("repetir as cobranças: retry charges");
    assert!(
        found.starts_with("billing.rs:2: pub fn retryFailedCharge()"),
        "{found}"
    );
    assert!(
        !found.contains("private") && !found.contains("ui.rs"),
        "{found}"
    );

    fs::write(root.join("ui.rs"), "pub fn draw_the_invoice_header() {}\n").expect("write");
    assert!(ask("invoice header").starts_with("ui.rs:1:"));
    fs::remove_file(root.join("billing.rs")).expect("remove");
    assert!(ask("retry charge").starts_with("Nothing matches"));
    assert!(run(&ws, "search", &json!({"query": "the"})).is_err());
    fs::remove_dir_all(&root).expect("clean");
}
