//! Every change the agent makes to a file can be undone, byte for byte.

use std::fs;
use std::path::PathBuf;

use serde_json::{Value, json};
use yai_tools::{Workspace, run};

struct Case {
    ws: Workspace,
    root: PathBuf,
    /// Yai's own folder, where the copies go.
    home: PathBuf,
}

impl Case {
    fn new(name: &str) -> Self {
        let base = std::env::temp_dir().join(format!("yai-undo-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let (root, home) = (base.join("project"), base.join("yai"));
        fs::create_dir_all(&root).expect("dir");
        Self {
            ws: Workspace::new(root.clone()).checkpoints_in(home.clone()),
            root,
            home,
        }
    }

    /// Where this project's copies are.
    fn copies(&self) -> PathBuf {
        let mut projects = fs::read_dir(self.home.join("checkpoints")).expect("dir");
        projects.next().expect("project").expect("entry").path()
    }

    fn call(&self, tool: &str, args: Value) -> String {
        match run(&self.ws, tool, &args) {
            Ok(output) => output,
            Err(error) => format!("ERROR: {error}"),
        }
    }

    fn write(&self, path: &str, content: &str) {
        let out = self.call("write_file", json!({"path": path, "content": content}));
        assert!(!out.starts_with("ERROR"), "{out}");
    }

    fn bytes(&self, path: &str) -> Option<Vec<u8>> {
        fs::read(self.root.join(path)).ok()
    }

    fn ids(&self) -> Vec<u64> {
        self.ws
            .checkpoints()
            .expect("list")
            .iter()
            .map(|c| c.id)
            .collect()
    }
}

#[test]
fn undoing_five_edits_restores_every_byte_and_removes_new_files() {
    let case = Case::new("five");
    // A BOM, Windows line endings and no final newline.
    let original: &[u8] = b"\xef\xbb\xbfum\r\ndois";
    fs::write(case.root.join("a.txt"), original).expect("write");
    fs::write(case.root.join("b.rs"), "fn b() {}\n").expect("write");
    case.call("read_file", json!({"path": "a.txt"}));
    case.call("read_file", json!({"path": "b.rs"}));

    case.call(
        "edit_file",
        json!({"path": "a.txt", "old_string": "um", "new_string": "1"}),
    );
    case.write("new/deep/c.txt", "c\n");
    case.call(
        "edit_file",
        json!({"path": "b.rs", "old_string": "b()", "new_string": "bb()"}),
    );
    case.write("a.txt", "outro\n");
    case.call(
        "edit_file",
        json!({"path": "new/deep/c.txt", "old_string": "c", "new_string": "d"}),
    );
    let ids = case.ids();
    assert_eq!(ids.len(), 5);

    let restored = case.ws.undo_to(ids[0], false).expect("undo");
    assert_eq!(restored, ["a.txt", "b.rs", "new/deep/c.txt"]);
    assert_eq!(case.bytes("a.txt").as_deref(), Some(original));
    assert_eq!(case.bytes("b.rs").as_deref(), Some(&b"fn b() {}\n"[..]));
    assert!(
        !case.root.join("new").exists(),
        "created folders go away too"
    );
    assert!(case.ids().is_empty());
    // What was undone has to be read again before it is changed.
    let out = case.call(
        "edit_file",
        json!({"path": "a.txt", "old_string": "um", "new_string": "1"}),
    );
    assert!(out.starts_with("ERROR: read a.txt"), "{out}");
}

#[test]
fn undo_goes_back_only_as_far_as_asked() {
    let case = Case::new("partial");
    case.write("a.txt", "1\n");
    case.write("a.txt", "2\n");
    case.write("a.txt", "3\n");
    let ids = case.ids();
    case.ws.undo_to(ids[1], false).expect("undo");
    assert_eq!(case.bytes("a.txt").as_deref(), Some(&b"1\n"[..]));
    assert_eq!(case.ids(), [ids[0]]);
    assert!(case.ws.undo_to(ids[2], false).is_err(), "already undone");
}

#[test]
fn work_done_by_others_is_not_thrown_away_unless_asked() {
    let case = Case::new("outside");
    case.write("a.txt", "agent 1\n");
    case.write("b.txt", "agent\n");
    let ids = case.ids();
    fs::write(case.root.join("a.txt"), "typed by the user\n").expect("write");
    let error = case
        .ws
        .undo_to(ids[0], false)
        .expect_err("conflict")
        .to_string();
    assert!(error.contains("a.txt"), "{error}");
    assert!(
        case.root.join("b.txt").exists(),
        "nothing is undone halfway"
    );

    // Also between two edits of the agent.
    case.call("read_file", json!({"path": "a.txt"}));
    case.write("a.txt", "agent 2\n");
    assert!(case.ws.undo_to(ids[0], false).is_err());
    case.ws.undo_to(ids[0], true).expect("forced");
    assert!(!case.root.join("a.txt").exists() && !case.root.join("b.txt").exists());
}

#[test]
fn the_copies_are_kept_outside_the_project_and_private() {
    let case = Case::new("outside-copies");
    case.write("a.txt", "secret-word\n");
    case.write("a.txt", "other\n");
    let names: Vec<_> = fs::read_dir(&case.root)
        .expect("dir")
        .map(|e| e.expect("entry").file_name())
        .collect();
    assert_eq!(names, ["a.txt"]);
    assert!(case.copies().join("2.bak").is_file());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: PathBuf| fs::metadata(p).expect("meta").permissions().mode() & 0o777;
        assert_eq!(mode(case.copies()), 0o700);
        assert_eq!(mode(case.copies().join("2.bak")), 0o600);
    }
}

#[test]
fn a_tampered_checkpoint_cannot_write_outside_or_follow_a_link() {
    let case = Case::new("tampered");
    case.write("a.txt", "a\n");
    case.write("a.txt", "b\n");
    let folder = case.copies();
    fs::write(folder.join("99.bak"), "evil").expect("write");
    let entry = json!({"session": "x", "path": "../escape.txt", "existed": true, "after": null, "mode": null, "folders": []});
    fs::write(folder.join("99.json"), entry.to_string()).expect("write");
    assert!(case.ws.undo_to(99, true).is_err());
    assert!(!case.root.with_file_name("escape.txt").exists());
    #[cfg(unix)]
    {
        fs::remove_file(folder.join("2.bak")).expect("remove");
        std::os::unix::fs::symlink("/etc/passwd", folder.join("2.bak")).expect("link");
        assert!(case.ws.undo_to(2, true).is_err());
        assert_eq!(case.bytes("a.txt").as_deref(), Some(&b"b\n"[..]));
    }
}

#[test]
fn another_session_is_not_undone_along_with_this_one() {
    let case = Case::new("sessions");
    case.write("a.txt", "mine\n");
    let other = Workspace::new(case.root.clone()).checkpoints_in(case.home.clone());
    run(
        &other,
        "write_file",
        &json!({"path": "b.txt", "content": "theirs\n"}),
    )
    .expect("write");
    case.ws.undo_to(case.ids()[0], false).expect("undo");
    assert!(!case.root.join("a.txt").exists() && case.root.join("b.txt").exists());
    // And their later work on the same file is not silently thrown away.
    case.write("c.txt", "mine\n");
    run(&other, "read_file", &json!({"path": "c.txt"})).expect("read");
    run(
        &other,
        "write_file",
        &json!({"path": "c.txt", "content": "theirs\n"}),
    )
    .expect("write");
    let first = case
        .ws
        .checkpoints()
        .expect("list")
        .into_iter()
        .find(|c| c.path == "c.txt")
        .expect("c");
    assert!(case.ws.undo_to(first.id, false).is_err());
    assert_eq!(case.bytes("c.txt").as_deref(), Some(&b"theirs\n"[..]));
}

#[cfg(unix)]
#[test]
fn a_file_that_cannot_be_read_is_not_taken_for_missing_and_modes_come_back() {
    use std::os::unix::fs::PermissionsExt;
    let case = Case::new("modes");
    let env = case.root.join("run.sh");
    fs::write(&env, "1\n").expect("write");
    fs::set_permissions(&env, fs::Permissions::from_mode(0o700)).expect("chmod");
    case.call("read_file", json!({"path": "run.sh"}));
    case.write("run.sh", "2\n");
    fs::remove_file(&env).expect("remove");
    case.ws.undo_to(case.ids()[0], true).expect("undo");
    assert_eq!(
        fs::metadata(&env).expect("meta").permissions().mode() & 0o777,
        0o700
    );

    case.write("new.txt", "agent\n");
    let file = case.root.join("new.txt");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o000)).expect("chmod");
    assert!(case.ws.undo_to(case.ids()[0], false).is_err());
    assert!(file.exists());
}

#[test]
fn a_resumed_session_can_still_undo_its_changes() {
    let case = Case::new("resumed");
    let open = || {
        Workspace::new(case.root.clone())
            .checkpoints_in(case.home.clone())
            .as_session("kept")
    };
    run(
        &open(),
        "write_file",
        &json!({"path": "a.txt", "content": "1\n"}),
    )
    .expect("write");
    let later = open();
    run(
        &later,
        "write_file",
        &json!({"path": "b.txt", "content": "2\n"}),
    )
    .expect("write");
    later.undo_to(1, false).expect("undo");
    assert!(!case.root.join("a.txt").exists() && !case.root.join("b.txt").exists());
}
