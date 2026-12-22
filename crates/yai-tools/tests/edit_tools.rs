//! `edit_file` and `write_file`: every way an edit goes right or wrong.

use std::fs;
use std::path::PathBuf;

use insta::assert_snapshot;
use serde_json::{Value, json};
use yai_tools::{Workspace, definitions, run};

const MAIN: &str = "fn main() {\n    let x = 1;\n    let y = 1;\n    greet(x + y);\n}\n";

struct Case {
    ws: Workspace,
    root: PathBuf,
}

impl Case {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("yai-edit-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("dir");
        Self {
            ws: Workspace::new(root.clone()).checkpoints_in(root.with_extension("yai")),
            root,
        }
    }

    /// A workspace with `path` already read by the model.
    fn with(name: &str, path: &str, content: &str) -> Self {
        let case = Self::new(name);
        case.put(path, content);
        case.call("read_file", json!({ "path": path }));
        case
    }

    fn put(&self, path: &str, content: &str) {
        fs::write(self.root.join(path), content).expect("write");
    }

    fn get(&self, path: &str) -> String {
        fs::read_to_string(self.root.join(path)).expect("read")
    }

    fn call(&self, tool: &str, args: Value) -> String {
        match run(&self.ws, tool, &args) {
            Ok(output) => output,
            Err(error) => format!("ERROR: {error}"),
        }
    }

    fn edit(&self, path: &str, old: &str, new: &str) -> String {
        self.call(
            "edit_file",
            json!({ "path": path, "old_string": old, "new_string": new }),
        )
    }

    fn write(&self, path: &str, content: &str) -> String {
        self.call("write_file", json!({ "path": path, "content": content }))
    }
}

// Success.

#[test]
fn replaces_a_unique_string() {
    let case = Case::with("unique", "m.rs", MAIN);
    assert_snapshot!(case.edit("m.rs", "let x = 1;", "let x = 2;"), @"Edited m.rs: 1 replacement at line 2.");
    assert_eq!(case.get("m.rs"), MAIN.replace("let x = 1", "let x = 2"));
}

#[test]
fn replace_all_changes_every_occurrence() {
    let case = Case::with("all", "m.rs", MAIN);
    let out = case.call(
        "edit_file",
        json!({"path": "m.rs", "old_string": " = 1;", "new_string": " = 3;", "replace_all": true}),
    );
    assert_snapshot!(out, @"Edited m.rs: 2 replacements, first at line 2.");
    assert_eq!(case.get("m.rs"), MAIN.replace(" = 1;", " = 3;"));
}

#[test]
fn several_edits_in_a_row_need_only_one_read() {
    let case = Case::with("row", "m.rs", MAIN);
    case.edit("m.rs", "let x = 1;", "let x = 2;");
    assert!(
        case.edit("m.rs", "let y = 1;", "let y = 2;")
            .starts_with("Edited")
    );
}

#[test]
fn deletes_text_with_an_empty_replacement() {
    let case = Case::with("delete", "m.rs", MAIN);
    case.edit("m.rs", "    let y = 1;\n", "");
    assert!(!case.get("m.rs").contains("let y"));
}

#[test]
fn keeps_windows_line_endings() {
    let case = Case::with("crlf", "a.txt", "one\r\ntwo\r\nthree\r\n");
    assert!(
        case.edit("a.txt", "one\ntwo", "um\ndois")
            .starts_with("Edited")
    );
    assert_eq!(case.get("a.txt"), "um\r\ndois\r\nthree\r\n");
}

#[test]
fn keeps_a_missing_final_newline_and_accents() {
    let case = Case::with("accent", "a.txt", "ação\nfim");
    case.edit("a.txt", "ação", "reação");
    assert_eq!(case.get("a.txt"), "reação\nfim");
}

#[test]
fn tolerates_wrong_indentation_and_says_so() {
    let case = Case::with("indent", "m.rs", MAIN);
    let out = case.edit(
        "m.rs",
        "let x = 1;\nlet y = 1;",
        "let x = 5;\nif x > 0 {\n    let y = 6;\n}\nlet y = 7;",
    );
    assert_snapshot!(out, @"Edited m.rs: 1 replacement at line 2. old_string differed only in whitespace; the indentation of the file was kept.");
    assert_eq!(
        case.get("m.rs"),
        "fn main() {\n    let x = 5;\n    if x > 0 {\n        let y = 6;\n    }\n    let y = 7;\n    greet(x + y);\n}\n"
    );
}

#[test]
fn tolerates_trailing_spaces() {
    let case = Case::with("trailing", "a.txt", "alpha   \nbeta\n");
    assert!(
        case.edit("a.txt", "alpha\nbeta", "gamma")
            .contains("whitespace")
    );
    assert_eq!(case.get("a.txt"), "gamma\n");
}

#[test]
fn creates_a_file_and_its_folders() {
    let case = Case::new("create");
    assert_snapshot!(case.write("src/a/new.rs", "pub fn a() {}\n"), @"Created src/a/new.rs (1 lines).");
    assert_eq!(case.get("src/a/new.rs"), "pub fn a() {}\n");
    assert!(
        case.edit("src/a/new.rs", "a()", "b()")
            .starts_with("Edited"),
        "what was written counts as read"
    );
}

#[test]
fn overwrites_a_file_that_was_read() {
    let case = Case::with("overwrite", "a.txt", "old\n");
    assert_snapshot!(case.write("a.txt", "new\nlines\n"), @"Overwrote a.txt (2 lines).");
    assert_eq!(case.get("a.txt"), "new\nlines\n");
}

#[cfg(unix)]
#[test]
fn keeps_permissions_and_writes_through_links() {
    use std::os::unix::fs::PermissionsExt;
    let case = Case::new("mode");
    case.put("run.sh", "echo 1\n");
    fs::set_permissions(case.root.join("run.sh"), fs::Permissions::from_mode(0o755))
        .expect("chmod");
    std::os::unix::fs::symlink("run.sh", case.root.join("link.sh")).expect("link");
    case.call("read_file", json!({"path": "link.sh"}));
    assert!(case.edit("link.sh", "1", "2").starts_with("Edited"));
    assert_eq!(case.get("run.sh"), "echo 2\n");
    assert!(case.root.join("link.sh").is_symlink());
    let mode = fs::metadata(case.root.join("run.sh"))
        .expect("meta")
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o755);
}

// Ambiguous or not found.

#[test]
fn an_ambiguous_string_is_rejected_with_its_lines() {
    let case = Case::with("ambiguous", "m.rs", MAIN);
    assert_snapshot!(case.edit("m.rs", " = 1;", " = 2;"), @"ERROR: old_string appears 2 times (lines 2, 3); include more surrounding text or set replace_all");
    assert_eq!(case.get("m.rs"), MAIN);
}

#[test]
fn ambiguity_after_ignoring_whitespace_is_rejected() {
    let case = Case::with("loose", "a.txt", "  a\n  b\n\n    a\n    b\n");
    assert!(
        case.edit("a.txt", "a\nb", "c")
            .starts_with("ERROR: old_string matches 2 places")
    );
}

#[test]
fn a_missing_string_shows_the_closest_regions() {
    let case = Case::with("closest", "m.rs", MAIN);
    let out = case.edit("m.rs", "let z = 1;", "let z = 2;");
    assert!(
        out.starts_with("ERROR: old_string was not found in m.rs. Closest lines:"),
        "{out}"
    );
    assert!(
        out.contains("2:     let x = 1;") && out.contains("3:     let y = 1;"),
        "{out}"
    );
    assert_eq!(case.get("m.rs"), MAIN);
}

#[test]
fn closest_regions_stay_short_in_a_big_file() {
    let big: String = (0..3000).map(|n| format!("line number {n}\n")).collect();
    let case = Case::with("big", "a.txt", &big);
    let old: String = (0..40).map(|n| format!("other {n}\n")).collect();
    let out = case.edit("a.txt", &old, "x");
    assert!(
        out.starts_with("ERROR: old_string was not found") && out.len() < 3000,
        "{}",
        out.len()
    );
}

#[test]
fn empty_and_unchanged_strings_are_rejected() {
    let case = Case::with("noop", "a.txt", "a\n");
    assert_snapshot!(case.edit("a.txt", "", "b"), @"ERROR: old_string is empty; use write_file to create or replace a file");
    assert_snapshot!(case.edit("a.txt", "a", "a"), @"ERROR: old_string and new_string are the same; nothing to change");
}

// The file must have been read and be unchanged.

#[test]
fn editing_an_unread_file_is_rejected() {
    let case = Case::new("unread");
    case.put("a.txt", "a\n");
    assert_snapshot!(case.edit("a.txt", "a", "b"), @"ERROR: read a.txt with read_file before changing it");
    assert_eq!(case.get("a.txt"), "a\n");
}

#[test]
fn overwriting_an_unread_file_is_rejected() {
    let case = Case::new("unread-write");
    case.put("a.txt", "precious\n");
    assert_snapshot!(case.write("a.txt", "x"), @"ERROR: read a.txt with read_file before changing it");
    assert_eq!(case.get("a.txt"), "precious\n");
}

#[test]
fn a_file_changed_outside_is_not_touched() {
    let case = Case::with("outside", "a.txt", "a\n");
    case.put("a.txt", "a changed by the user\n");
    assert_snapshot!(case.edit("a.txt", "a", "b"), @"ERROR: a.txt changed since it was read; read it again before changing it");
    assert!(case.write("a.txt", "b").starts_with("ERROR: a.txt changed"));
    assert_eq!(case.get("a.txt"), "a changed by the user\n");
    case.call("read_file", json!({"path": "a.txt"}));
    assert!(case.edit("a.txt", "user", "model").starts_with("Edited"));
}

#[test]
fn another_path_to_the_same_file_counts_as_read() {
    let case = Case::with("alias", "a.txt", "a\n");
    assert!(case.edit("./a.txt", "a", "b").starts_with("Edited"));
}

#[test]
fn editing_a_missing_file_or_a_folder_says_what_to_do() {
    let case = Case::new("missing");
    assert_snapshot!(case.edit("no.txt", "a", "b"), @"ERROR: no.txt does not exist; use write_file to create it");
    fs::create_dir_all(case.root.join("d")).expect("dir");
    assert_snapshot!(case.write("d", "x"), @"ERROR: d is a directory");
}

#[test]
fn a_binary_file_is_not_edited() {
    let case = Case::new("binary");
    fs::write(case.root.join("b.bin"), [0u8, 1, 2]).expect("write");
    assert!(
        case.edit("b.bin", "a", "b")
            .starts_with("ERROR: b.bin is a binary file")
    );
    assert!(
        case.write("b.bin", "x")
            .starts_with("ERROR: b.bin is a binary file")
    );
}

// Syntax.

#[test]
fn an_edit_that_breaks_the_syntax_is_undone() {
    let case = Case::with("broken", "m.rs", MAIN);
    let out = case.edit("m.rs", "greet(x + y);", "greet(x + y;");
    assert!(
        out.starts_with("ERROR: not saved: the change would break the syntax of m.rs"),
        "{out}"
    );
    assert!(out.contains("4:     greet(x + y;"), "{out}");
    assert_eq!(case.get("m.rs"), MAIN);
}

#[test]
fn a_broken_new_file_is_not_created() {
    let case = Case::new("broken-new");
    for (path, content) in [
        ("a.rs", "fn main( {\n"),
        ("a.py", "def f(:\n    pass\n"),
        ("a.js", "function f( {\n"),
        ("a.ts", "const x: = ;\n"),
        ("a.tsx", "const a = <div>;\n"),
        ("a.json", "{\"a\": }\n"),
    ] {
        assert!(
            case.write(path, content).starts_with("ERROR: not saved"),
            "{path}"
        );
        assert!(!case.root.join(path).exists(), "{path}");
    }
}

#[test]
fn good_code_in_each_language_is_accepted() {
    let case = Case::new("good");
    for (path, content) in [
        ("a.py", "def f():\n    return 1\n"),
        ("a.js", "export const f = () => 1;\n"),
        ("a.jsx", "const a = <div>oi</div>;\n"),
        ("a.ts", "const x: number = 1;\n"),
        ("a.tsx", "const a = (p: { n: number }) => <b>{p.n}</b>;\n"),
        ("a.json", "{\"a\": [1, 2]}\n"),
        ("a.unknown", "( { [\n"),
    ] {
        assert!(case.write(path, content).starts_with("Created"), "{path}");
    }
}

#[test]
fn a_file_that_was_already_broken_can_still_be_fixed_step_by_step() {
    let case = Case::with("already", "m.rs", "fn a( {}\nfn b() { let x = 1; }\n");
    assert!(case.edit("m.rs", "x = 1", "x = 2").starts_with("Edited"));
    assert!(
        case.edit("m.rs", "fn a( {}", "fn a() {}")
            .starts_with("Edited")
    );
}

// Arguments and definitions.

#[test]
fn surprising_arguments_are_rejected() {
    let case = Case::new("args");
    assert!(
        case.call("write_file", json!({"path": "a"}))
            .starts_with("ERROR: invalid arguments")
    );
    assert!(
        case.call("edit_file", json!({"path": "a", "old": "x"}))
            .starts_with("ERROR: invalid arguments")
    );
}

#[test]
fn writing_asks_for_permission_by_default() {
    let tools = definitions();
    let ask: Vec<_> = tools
        .iter()
        .filter(|t| t.default_permission == yai_protocol::PermissionRule::Ask)
        .map(|t| t.name.as_str())
        .collect();
    assert_eq!(ask, ["edit_file", "write_file", "run_command"]);
}

#[test]
fn replaces_several_lines_at_once() {
    let case = Case::with("block", "m.rs", MAIN);
    let out = case.edit(
        "m.rs",
        "    let x = 1;\n    let y = 1;\n",
        "    let (x, y) = (1, 1);\n",
    );
    assert_snapshot!(out, @"Edited m.rs: 1 replacement at line 2.");
    assert_eq!(
        case.get("m.rs"),
        "fn main() {\n    let (x, y) = (1, 1);\n    greet(x + y);\n}\n"
    );
}

#[test]
fn a_failed_change_leaves_no_temporary_file_behind() {
    let case = Case::with("clean", "m.rs", MAIN);
    case.edit("m.rs", "greet(x + y);", "greet(");
    case.edit("m.rs", "let x = 1;", "let x = 2;");
    let names: Vec<_> = fs::read_dir(&case.root)
        .expect("dir")
        .map(|entry| entry.expect("entry").file_name())
        .collect();
    assert_eq!(names, ["m.rs"]);
}

// Cases from review: each one is a way to lose or corrupt the user's work.

#[test]
fn a_loose_match_must_have_the_same_structure() {
    let file = "def f():\n    if a:\n        x()\n        y()\n";
    let case = Case::with("structure", "a.py", file);
    // Here `y()` is outside the `if`; in the file it is inside.
    let out = case.edit("a.py", "if a:\n    x()\ny()", "pass");
    assert!(out.starts_with("ERROR: old_string was not found"), "{out}");
    assert_eq!(case.get("a.py"), file);
}

#[test]
fn a_loose_match_keeps_the_dedent_of_the_new_text() {
    let case = Case::with("dedent", "a.py", "def f():\n    if a:\n        x()\n");
    assert!(
        case.edit("a.py", "    x()", "    x()\nelse:\n    z()")
            .contains("whitespace")
    );
    assert_eq!(
        case.get("a.py"),
        "def f():\n    if a:\n        x()\n    else:\n        z()\n"
    );
}

#[test]
fn a_loose_match_translates_spaces_into_the_tabs_of_the_file() {
    let case = Case::with("tabs", "a.txt", "a\n\tif b:\n\t\tc\n");
    assert!(
        case.edit("a.txt", "if b:\n    c", "if b:\n    d\n    e")
            .contains("whitespace")
    );
    assert_eq!(case.get("a.txt"), "a\n\tif b:\n\t\td\n\t\te\n");
}

#[test]
fn a_read_that_failed_does_not_count_as_read() {
    let case = Case::new("failed-read");
    case.put("a.txt", "precious\n");
    case.call("read_file", json!({"path": "a.txt", "offset": 99}));
    assert!(case.write("a.txt", "x").starts_with("ERROR: read a.txt"));
    assert_eq!(case.get("a.txt"), "precious\n");
}

#[test]
fn overwriting_keeps_windows_line_endings_and_the_bom() {
    let case = Case::with("bom", "a.txt", "\u{feff}one\r\ntwo\r\n");
    assert!(case.write("a.txt", "um\ndois\n").starts_with("Overwrote"));
    assert_eq!(case.get("a.txt"), "\u{feff}um\r\ndois\r\n");
    assert!(case.edit("a.txt", "um", "1").starts_with("Edited"));
    assert_eq!(case.get("a.txt"), "\u{feff}1\r\ndois\r\n");
}

#[test]
fn a_read_only_file_is_left_alone() {
    let case = Case::with("readonly", "a.txt", "a\n");
    let file = case.root.join("a.txt");
    let mut permissions = fs::metadata(&file).expect("meta").permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&file, permissions.clone()).expect("chmod");
    assert_snapshot!(case.edit("a.txt", "a", "b"), @"ERROR: a.txt is read-only; ask the user before changing it");
    assert_eq!(case.get("a.txt"), "a\n");
    #[allow(clippy::permissions_set_readonly_false)]
    permissions.set_readonly(false);
    fs::set_permissions(&file, permissions).expect("chmod");
}

#[cfg(unix)]
#[test]
fn a_dangling_link_is_not_replaced_by_a_file() {
    let case = Case::new("dangling");
    std::os::unix::fs::symlink("nowhere.txt", case.root.join("l.txt")).expect("link");
    assert!(case.write("l.txt", "x").starts_with("ERROR:"));
    assert!(case.root.join("l.txt").is_symlink());
}

#[test]
fn simultaneous_edits_of_one_file_all_survive() {
    let lines: String = (0..40).map(|n| format!("v{n:02} = old\n")).collect();
    let case = Case::with("parallel", "a.txt", &lines);
    std::thread::scope(|scope| {
        for n in 0..40 {
            let ws = case.ws.clone();
            scope.spawn(move || {
                run(&ws, "edit_file", &json!({"path": "a.txt", "old_string": format!("v{n:02} = old"), "new_string": format!("v{n:02} = new")})).expect("edit");
            });
        }
    });
    assert_eq!(case.get("a.txt"), lines.replace("old", "new"));
}

#[test]
fn json_with_two_values_is_broken_but_comments_are_fine() {
    let case = Case::new("json");
    assert!(
        case.write("a.json", "{}{}\n")
            .starts_with("ERROR: not saved")
    );
    assert!(
        case.write("b.json", "// note\n{\"a\": 1}\n")
            .starts_with("Created")
    );
}

#[test]
fn a_new_error_in_a_broken_file_is_reported_where_it_is() {
    let case = Case::with(
        "where",
        "m.rs",
        "fn a( {}\n\n\n\n\n\n\n\nfn b() {\n    c();\n}\n",
    );
    let out = case.edit("m.rs", "c();", "c(;");
    assert!(
        out.starts_with("ERROR: not saved") && out.contains("c(;"),
        "{out}"
    );
}

#[test]
fn a_miss_in_a_very_large_file_answers_quickly() {
    let big: String = (0..200_000).map(|n| format!("line number {n}\n")).collect();
    let case = Case::with("huge", "a.txt", &big);
    let started = std::time::Instant::now();
    let out = case.edit("a.txt", "absent one\nabsent two\n", "x");
    assert!(
        out.starts_with("ERROR: old_string was not found") && started.elapsed().as_secs() < 5,
        "{:?}",
        started.elapsed()
    );
}

#[test]
fn an_edit_leaves_its_diff_for_the_screen_once() {
    let case = Case::with("diff", "m.rs", MAIN);
    assert_eq!(case.ws.take_diff(), None);
    case.edit("m.rs", "let x = 1;", "let x = 2;");
    let diff = case.ws.take_diff().expect("diff");
    assert!(diff.contains("-    let x = 1;\n+    let x = 2;"), "{diff}");
    assert_eq!(case.ws.take_diff(), None);
    case.write("big.txt", &"linha\n".repeat(1_000));
    assert!(case.ws.take_diff().expect("diff").lines().count() <= 201);
}

#[test]
fn a_huge_line_does_not_make_a_huge_diff() {
    let case = Case::with("min", "a.json", &format!("[{}0]\n", "0,".repeat(20_000)));
    case.write("a.json", &format!("[{}1]\n", "1,".repeat(20_000)));
    let diff = case.ws.take_diff().expect("diff");
    assert!(diff.len() <= 20_000 && diff.contains('…'), "{}", diff.len());
}

/// A turn that was stopped may still finish writing.
#[test]
fn each_turn_has_its_own_diff_slot() {
    let case = Case::with("turns", "m.rs", MAIN);
    let turn = |ws: &Workspace| ws.clone().cancelled_by(Default::default());
    let old = turn(&case.ws);
    run(
        &old,
        "edit_file",
        &json!({"path": "m.rs", "old_string": "let x = 1;", "new_string": "let x = 9;"}),
    )
    .expect("edit");
    assert_eq!(turn(&case.ws).take_diff(), None);
}
