//! Read-only tools: what the model sees, exactly.

use std::fs;
use std::path::PathBuf;

use insta::assert_snapshot;
use serde_json::{Value, json};
use yai_tools::{Workspace, definitions, run};

/// A small project; `target/` and `*.log` are ignored, without a git repository.
fn project(name: &str) -> (Workspace, PathBuf) {
    let root = std::env::temp_dir().join(format!("yai-tools-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    for (path, content) in [
        (".gitignore", "target/\n*.log\n"),
        (".git/HEAD", "ref: refs/heads/main\n"),
        ("Cargo.toml", "[package]\nname = \"demo\"\n"),
        ("src/main.rs", "fn main() {\n    greet();\n}\n"),
        (
            "src/util/greet.rs",
            "pub fn greet() {\n    println!(\"olá\");\n}\n",
        ),
        ("target/debug/out.rs", "fn greet() {}\n"),
        ("run.log", "greet\n"),
        ("empty.txt", ""),
    ] {
        let file = root.join(path);
        fs::create_dir_all(file.parent().expect("parent")).expect("dir");
        fs::write(file, content).expect("write");
    }
    fs::create_dir_all(root.join("nothing")).expect("dir");
    (Workspace::new(root.clone()), root)
}

fn call(workspace: &Workspace, tool: &str, arguments: Value) -> String {
    match run(workspace, tool, &arguments) {
        Ok(output) => output,
        Err(error) => format!("ERROR: {error}"),
    }
}

#[test]
fn read_file_numbers_lines_and_paginates() {
    let (ws, root) = project("read");
    assert_snapshot!(call(&ws, "read_file", json!({"path": "src/main.rs"})), @r"
    1: fn main() {
    2:     greet();
    3: }
    ");
    assert_snapshot!(call(&ws, "read_file", json!({"path": "src/main.rs", "offset": 2, "limit": 1})), @r"
    2:     greet();
    (lines 2-2 of 3; use offset=3 to continue)
    ");
    assert_snapshot!(call(&ws, "read_file", json!({"path": "empty.txt"})), @"(empty file)");
    assert_snapshot!(call(&ws, "read_file", json!({"path": "src/main.rs", "offset": 9})), @"ERROR: offset 9 is past the end: the file has 3 lines");
    assert_snapshot!(call(&ws, "read_file", json!({"path": "src/mian.rs"})), @"ERROR: src/mian.rs does not exist; use glob or list_dir to find the right path");
    assert_snapshot!(call(&ws, "read_file", json!({"path": "src"})), @"ERROR: src is a directory; use list_dir");
    fs::write(root.join("blob.bin"), [0u8, 1, 2]).expect("write");
    assert_snapshot!(call(&ws, "read_file", json!({"path": "blob.bin"})), @"ERROR: blob.bin is a binary file and cannot be shown");
}

#[test]
fn read_file_limits_lines_and_their_length() {
    let (ws, root) = project("limits");
    let long: String = (1..=500).map(|n| format!("line {n}\n")).collect();
    fs::write(root.join("long.txt"), long).expect("write");
    let out = call(&ws, "read_file", json!({"path": "long.txt"}));
    assert_eq!(out.lines().count(), 201);
    assert!(
        out.ends_with("(lines 1-200 of 500; use offset=201 to continue)"),
        "{out}"
    );

    fs::write(root.join("wide.txt"), "é".repeat(100_000)).expect("write");
    let out = call(&ws, "read_file", json!({"path": "wide.txt"}));
    assert!(
        out.chars().count() < 2100 && out.ends_with("… [line cut]"),
        "{}",
        out.len()
    );

    fs::write(
        root.join("heavy.txt"),
        format!("{}\n", "x".repeat(1500)).repeat(200),
    )
    .expect("write");
    let out = call(
        &ws,
        "read_file",
        json!({"path": "heavy.txt", "limit": 100000}),
    );
    assert!(
        out.len() < 35_000 && out.contains("use offset="),
        "{}",
        out.len()
    );
}

#[test]
fn list_dir_shows_the_tree_without_ignored_files() {
    let (ws, root) = project("list");
    assert_snapshot!(call(&ws, "list_dir", json!({"path": "."})), @r"
    .gitignore
    Cargo.toml
    empty.txt
    nothing/
    src/
    ");
    assert_snapshot!(call(&ws, "list_dir", json!({"path": "src", "depth": 3})), @r"
    src/main.rs
    src/util/
    src/util/greet.rs
    ");
    assert_snapshot!(call(&ws, "list_dir", json!({"path": "nothing"})), @"(empty directory)");
    assert_snapshot!(call(&ws, "list_dir", json!({"path": "Cargo.toml"})), @"ERROR: Cargo.toml is a file; use read_file");
    for n in 0..250 {
        fs::write(root.join(format!("nothing/{n:03}")), "").expect("write");
    }
    let out = call(&ws, "list_dir", json!({"path": "nothing"}));
    assert_eq!(out.lines().count(), 201);
    assert!(
        out.ends_with("(50 more not shown; list a subdirectory or use glob)"),
        "{out}"
    );
}

#[test]
fn glob_finds_by_name_anywhere_or_by_path() {
    let (ws, _) = project("glob");
    assert_snapshot!(call(&ws, "glob", json!({"pattern": "*.rs"})), @r"
    src/main.rs
    src/util/greet.rs
    ");
    assert_snapshot!(call(&ws, "glob", json!({"pattern": "src/*.rs"})), @"src/main.rs");
    assert_snapshot!(call(&ws, "glob", json!({"pattern": "*.py"})), @"No files match `*.py`.");
    assert!(call(&ws, "glob", json!({"pattern": "a{"})).starts_with("ERROR: invalid glob"));
}

#[test]
fn grep_reports_file_line_and_text() {
    let (ws, root) = project("grep");
    assert_snapshot!(call(&ws, "grep", json!({"pattern": "greet\\("})), @r#"
    src/main.rs:2:     greet();
    src/util/greet.rs:1: pub fn greet() {
    "#);
    assert_snapshot!(call(&ws, "grep", json!({"pattern": "greet", "path": "src/util"})), @"src/util/greet.rs:1: pub fn greet() {");
    assert_snapshot!(call(&ws, "grep", json!({"pattern": "a", "glob": "*.toml"})), @r#"
    Cargo.toml:1: [package]
    Cargo.toml:2: name = "demo"
    "#);
    assert_snapshot!(call(&ws, "grep", json!({"pattern": "absent"})), @"No matches for `absent`.");
    assert!(call(&ws, "grep", json!({"pattern": "("})).starts_with("ERROR: invalid pattern"));
    fs::write(root.join("many.txt"), "hit\n".repeat(300)).expect("write");
    let out = call(&ws, "grep", json!({"pattern": "hit"}));
    assert_eq!(out.lines().count(), 101);
    assert!(
        out.ends_with("(first 100 matches; narrow the pattern, path or glob)"),
        "{out}"
    );
}

#[test]
fn every_tool_has_a_strict_schema_and_rejects_surprises() {
    let tools = definitions();
    let names: Vec<_> = tools.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "read_file",
            "list_dir",
            "glob",
            "search",
            "grep",
            "edit_file",
            "write_file",
            "run_command",
        ]
    );
    for tool in &tools {
        assert_eq!(
            tool.input_schema["additionalProperties"], false,
            "{}",
            tool.name
        );
        assert_eq!(tool.input_schema["type"], "object", "{}", tool.name);
    }
    let (ws, _) = project("schema");
    let out = call(&ws, "read_file", json!({"path": "Cargo.toml", "lines": 3}));
    assert!(
        out.starts_with("ERROR: invalid arguments") && out.contains("lines"),
        "{out}"
    );
    assert_snapshot!(call(&ws, "shell", json!({})), @"ERROR: unknown tool `shell`; available: read_file, list_dir, glob, search, grep, edit_file, write_file, run_command");
}

#[test]
fn ignore_files_outside_the_workspace_do_not_count_and_the_root_one_does() {
    let (_, outer) = project("parents");
    fs::write(outer.join(".gitignore"), "*.md\n").expect("write");
    let inner = outer.join("inner");
    for (path, content) in [
        ("README.md", "hi\n"),
        (".gitignore", "*.tmp\n"),
        ("sub/a.tmp", "x\n"),
        ("sub/b.md", "x\n"),
    ] {
        let file = inner.join(path);
        fs::create_dir_all(file.parent().expect("parent")).expect("dir");
        fs::write(file, content).expect("write");
    }
    let ws = Workspace::new(inner);
    assert_snapshot!(call(&ws, "glob", json!({"pattern": "*.md"})), @r"
    README.md
    sub/b.md
    ");
    // Starting below the root still applies the root's ignore file.
    assert_snapshot!(call(&ws, "list_dir", json!({"path": "sub"})), @"sub/b.md");
    assert_snapshot!(call(&ws, "grep", json!({"pattern": "x", "path": "sub"})), @"sub/b.md:1: x");
}

#[test]
fn an_ignored_directory_can_still_be_listed_when_asked_for() {
    let (ws, _) = project("ignored");
    assert_snapshot!(call(&ws, "list_dir", json!({"path": "target"})), @"target/debug/");
}

#[test]
fn glob_accepts_a_leading_dot_slash() {
    let (ws, _) = project("dot");
    assert_snapshot!(call(&ws, "glob", json!({"pattern": "./*.toml"})), @"Cargo.toml");
}

#[test]
fn grep_handles_windows_line_endings_long_lines_and_stays_bounded() {
    let (ws, root) = project("crlf");
    fs::write(root.join("win.txt"), "abc;\r\ndef\r\n").expect("write");
    assert_snapshot!(call(&ws, "grep", json!({"pattern": ";$"})), @"win.txt:1: abc;");

    fs::write(
        root.join("min.js"),
        format!("{}NEEDLE{}", "é".repeat(5000), "z".repeat(5000)),
    )
    .expect("write");
    let out = call(&ws, "grep", json!({"pattern": "NEEDLE"}));
    assert!(
        out.starts_with("min.js:1: …") && out.contains("NEEDLE") && out.ends_with('…'),
        "{out}"
    );
    assert!(out.chars().count() < 260, "{}", out.chars().count());

    fs::write(
        root.join("wide.txt"),
        format!("{}\n", "😀".repeat(200)).repeat(100),
    )
    .expect("write");
    let out = call(&ws, "grep", json!({"pattern": "😀"}));
    assert!(
        out.len() < 35_000 && out.contains("narrow the pattern"),
        "{}",
        out.len()
    );

    fs::write(root.join("dump.txt"), "q".repeat(9 << 20)).expect("write");
    let out = call(&ws, "grep", json!({"pattern": "qqq"}));
    assert_eq!(
        out,
        "No matches for `qqq`.\n(skipped, unreadable or with lines too long: dump.txt)"
    );
}

#[cfg(unix)]
#[test]
fn a_directory_that_cannot_be_read_is_an_error_not_an_empty_one() {
    use std::os::unix::fs::PermissionsExt;
    let (ws, root) = project("perm");
    let locked = root.join("locked");
    fs::create_dir_all(&locked).expect("dir");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).expect("chmod");
    let out = call(&ws, "list_dir", json!({"path": "locked"}));
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).expect("chmod");
    assert!(out.starts_with("ERROR: could not read locked:"), "{out}");
}
