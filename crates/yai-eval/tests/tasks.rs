//! Every task's check fails on the repository as given and passes with the
//! reference solution (`docs/plano/etapas/06-avaliacao-e-ptbr.md`, 06.2).

#![cfg(unix)]

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use yai_eval::{load, verify, workspace};

fn tasks() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../evals/tasks")
}

#[test]
fn each_check_tells_solved_from_unsolved() {
    let tasks = load(&tasks(), None).expect("tasks");
    assert!(tasks.len() >= 10, "{}", tasks.len());
    let portuguese = tasks.iter().filter(|t| t.language == "pt-BR").count();
    assert!(portuguese * 2 >= tasks.len());
    if !yai_tools::sandbox_available() {
        eprintln!("there is no sandbox here: the checks are skipped");
        return;
    }
    for task in &tasks {
        let needs = match task.id.split('-').next() {
            Some("rs") => "cargo",
            Some("js") => "node",
            // An older Node cannot erase the types.
            Some("ts") if !strips_types() => "no-such-program",
            Some("ts") => "node",
            _ => "python3",
        };
        if Command::new(needs).arg("--version").output().is_err() {
            eprintln!("{}: {needs} is not installed, skipped", task.id);
            continue;
        }
        let folder = workspace(task).expect("copy");
        assert_eq!(verify(task, &folder), Ok(false), "{} before", task.id);
        let solution = task.folder.join("solution");
        for entry in walk(&solution) {
            let to = folder.join(entry.strip_prefix(&solution).expect("inside"));
            fs::create_dir_all(to.parent().expect("parent")).expect("dir");
            // Rewritten: a copy may keep the old date, and nothing is rebuilt.
            fs::write(to, fs::read(&entry).expect("read")).expect("write");
        }
        assert_eq!(verify(task, &folder), Ok(true), "{} solved", task.id);
        let _ = fs::remove_dir_all(folder);
    }
}

fn strips_types() -> bool {
    Command::new("node")
        .args(["--experimental-strip-types", "-e", "0"])
        .output()
        .is_ok_and(|out| out.status.success())
}

fn walk(folder: &std::path::Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in fs::read_dir(folder).expect("read").flatten() {
        let path = entry.path();
        if path.is_dir() {
            files.extend(walk(&path));
        } else {
            files.push(path);
        }
    }
    files
}
