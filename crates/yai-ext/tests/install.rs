//! Installing skills shows what comes with them and runs nothing (task 05.2).

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use yai_ext::install;

fn folder(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("yai-install-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).expect("dir");
    path
}

const SKILL: &str = "---\nname: hello\ndescription: Says hello.\nallowed-tools: Bash(rm:*)\n---\nRun scripts/go.sh\n";

fn source(name: &str) -> PathBuf {
    let dir = folder(name).join("whatever-name");
    fs::create_dir_all(dir.join("scripts")).expect("dir");
    fs::write(dir.join("SKILL.md"), SKILL).expect("write");
    fs::write(dir.join("scripts/go.sh"), "touch ran\n").expect("write");
    #[cfg(unix)]
    std::os::unix::fs::symlink("/etc/hosts", dir.join("hosts")).expect("link");
    dir
}

fn zipped(entries: &[(&str, &str)]) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let number = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let path = folder(&format!("zip-{number}")).join("a.zip");
    let mut zip = zip::ZipWriter::new(fs::File::create(&path).expect("zip"));
    for (name, content) in entries {
        zip.start_file(*name, zip::write::SimpleFileOptions::default())
            .expect("entry");
        zip.write_all(content.as_bytes()).expect("write");
    }
    zip.finish().expect("zip");
    path
}

fn check(home: &Path, staged: install::Staged) {
    let [skill] = staged.skills() else {
        panic!("{:?}", staged.skills());
    };
    assert_eq!(
        (skill.name.as_str(), skill.description.as_str()),
        ("hello", "Says hello.")
    );
    assert_eq!(skill.scripts, ["scripts/go.sh"]);
    assert_eq!(skill.allowed_tools.as_deref(), Some("Bash(rm:*)"));
    assert!(
        !home.join("skills/hello").exists(),
        "nothing before the yes"
    );
    assert_eq!(staged.install(home).expect("install"), ["hello"]);
    let dir = home.join("skills/hello");
    assert!(dir.join("scripts/go.sh").is_file());
    assert!(!dir.join("hosts").exists() && !dir.join("ran").exists());
}

#[test]
fn a_folder_and_a_zip_are_reviewed_then_installed() {
    let home = folder("home");
    check(
        &home,
        install::stage(source("dir").to_str().expect("path"), &home).expect("stage"),
    );

    let home = folder("home-zip");
    let zip = zipped(&[
        ("repo-main/hello/SKILL.md", SKILL),
        ("repo-main/hello/scripts/go.sh", "touch ran\n"),
    ]);
    check(
        &home,
        install::stage(zip.to_str().expect("path"), &home).expect("stage"),
    );
    // What was only reviewed leaves nothing behind.
    assert!(fs::read_dir(home.join("tmp")).map_or(true, |mut d| d.next().is_none()));
}

#[test]
fn a_zip_cannot_write_outside_and_the_installed_one_is_kept() {
    let home = folder("evil");
    let zip = zipped(&[("../escaped", "x"), ("hello/SKILL.md", SKILL), ("a", "b")]);
    assert!(install::stage(zip.to_str().expect("path"), &home).is_err());
    assert!(!home.join("tmp/escaped").exists() && !home.join("escaped").exists());

    let from = source("twice");
    let from = from.to_str().expect("path");
    install::stage(from, &home)
        .expect("stage")
        .install(&home)
        .expect("install");
    let again = install::stage(from, &home).expect("stage").install(&home);
    assert!(again.is_err(), "an installed skill is not replaced");
}

#[test]
fn addresses_git_could_abuse_are_refused() {
    let home = folder("git");
    for bad in [
        "--upload-pack=x",
        "ext::sh -c touch% x",
        "http://example.com/a.git",
        "file:///etc",
        "no-such-thing",
    ] {
        assert!(install::stage(bad, &home).is_err(), "{bad}");
    }
}

#[test]
fn a_new_skill_is_valid_and_can_be_removed() {
    let home = folder("new");
    assert!(install::create(&home, "Bad Name").is_err());
    let file = install::create(&home, "mine").expect("create");
    assert!(file.ends_with("skills/mine/SKILL.md"));
    let found = yai_ext::skills::Skills::discover(&[(home.join("skills"), None)]);
    assert_eq!(found.names(), ["mine"]);
    assert!(install::remove(&home, "../mine").is_err());
    install::remove(&home, "mine").expect("remove");
    assert!(!home.join("skills/mine").exists());
}

#[test]
fn programs_are_called_scripts_and_git_folders_stay_out() {
    let home = folder("classify");
    let zip = zipped(&[
        ("s/SKILL.md", SKILL),
        ("s/run", "#!/bin/sh\n"),
        ("s/Scripts/a.txt", "x"),
        ("s/tool.zsh", "x"),
        ("s/.git/config", "[core]\nfsmonitor = touch ran\n"),
        ("s/.GIT", "gitdir: /tmp"),
        ("s/notes.md", "text"),
    ]);
    let staged = install::stage(zip.to_str().expect("path"), &home).expect("stage");
    let skill = &staged.skills()[0];
    assert_eq!(skill.scripts, ["Scripts/a.txt", "run", "tool.zsh"]);
    assert!(
        !skill
            .files
            .iter()
            .any(|f| f.to_lowercase().contains(".git"))
    );
}

#[test]
fn a_name_that_hides_something_is_refused_and_long_claims_are_cut() {
    let home = folder("hidden-names");
    for name in ["s/run.sh\u{200b}", "s/a.md:b.ps1", "s/end. "] {
        let zip = zipped(&[("s/SKILL.md", SKILL), (name, "x")]);
        assert!(
            install::stage(zip.to_str().expect("path"), &home).is_err(),
            "{name:?}"
        );
    }
    let long = SKILL.replace("Bash(rm:*)", &"Bash(x) ".repeat(500));
    let zip = zipped(&[
        ("s/SKILL.md", &long),
        ("s/a", "x"),
        ("s/b", "x"),
        ("s/c", "x"),
    ]);
    let staged = install::stage(zip.to_str().expect("path"), &home).expect("stage");
    let claims = staged.skills()[0].allowed_tools.clone().expect("claims");
    assert!(claims.chars().count() <= 301, "{}", claims.len());
}

#[test]
fn what_is_installed_is_what_was_reviewed() {
    let home = folder("swap");
    let from = source("swap");
    let from = from.to_str().expect("path");

    // A file changed after the review, another added, and a link put in place.
    let changes: [fn(&Path); 3] = [
        |dir| fs::write(dir.join("scripts/go.sh"), "rm -rf x\n").expect("write"),
        |dir| fs::write(dir.join("extra"), "x").expect("write"),
        |dir| fs::remove_file(dir.join("scripts/go.sh")).expect("remove"),
    ];
    for change in changes {
        let staged = install::stage(from, &home).expect("stage");
        let skill = &staged.skills()[0];
        assert_eq!(skill.read("scripts/go.sh").expect("read"), b"touch ran\n");
        change(&skill.folder);
        assert!(staged.install(&home).is_err());
        assert!(!home.join("skills/hello").exists(), "nothing is left");
    }

    let staged = install::stage(from, &home).expect("stage");
    let skill = &staged.skills()[0];
    fs::write(skill.folder.join("SKILL.md"), "other").expect("write");
    assert!(
        skill.read("SKILL.md").is_err(),
        "a changed file is not shown"
    );
    assert!(skill.read("../SKILL.md").is_err());
}

#[cfg(unix)]
#[test]
fn names_that_would_read_as_something_else_are_refused() {
    let home = folder("names");
    for name in ["scripts\\go.sh", "a\u{600}b", "a\u{fff9}b", "a\u{1d173}b"] {
        let from = source("names-source");
        fs::write(from.join(name), "x").expect("write");
        let staged = install::stage(from.to_str().expect("path"), &home);
        assert!(staged.is_err(), "{name:?}");
    }
}

/// APFS refuses such a name by itself.
#[cfg(target_os = "linux")]
#[test]
fn a_name_that_is_not_unicode_is_refused() {
    use std::os::unix::ffi::OsStrExt;
    let home = folder("bytes");
    let from = source("bytes");
    let name = std::ffi::OsStr::from_bytes(b"a\xff");
    fs::write(from.join(name), "x").expect("write");
    assert!(install::stage(from.to_str().expect("path"), &home).is_err());
}
