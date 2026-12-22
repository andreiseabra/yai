//! Custom agents: Markdown files with a frontmatter (`04` §7).

use std::fs;
use std::path::PathBuf;

use yai_ext::agents::{self, Agents, Permission};

fn folder(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("yai-agents-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).expect("dir");
    path
}

#[test]
fn agents_are_read_with_what_they_may_do() {
    let (home, root) = (folder("home"), folder("root"));
    fs::create_dir_all(home.join("agents")).expect("dir");
    fs::create_dir_all(root.join(".yai/agents")).expect("dir");
    fs::write(
        home.join("agents/sec.md"),
        "---\nname: sec\ndescription: Reviews security.\ntools: [read_file, grep]\npermissions: { run_command: deny, edit_file: ask, read_file: allow }\nmodel: default\n---\nYou review.\n",
    )
    .expect("write");
    for (file, front) in [
        ("sec.md", "name: sec\ndescription: the project's"),
        (
            "bad.md",
            "name: bad\ndescription: d\npermissions: { run_command: maybe }",
        ),
        ("plain.md", "name: plain\ndescription: d"),
    ] {
        fs::write(
            root.join(".yai/agents").join(file),
            format!("---\n{front}\n---\nx\n"),
        )
        .expect("write");
    }
    let found = Agents::discover(&agents::folders(&home, &root));
    assert_eq!(found.names(), ["plain", "sec"]);
    assert_eq!(
        found.list(),
        "- sec: Reviews security.\n- plain (project): d"
    );
    assert_eq!(found.problems().len(), 2, "{:?}", found.problems());
    let sec = found.get("sec").expect("sec");
    assert_eq!(sec.prompt, "You review.");
    assert_eq!(
        sec.tools.as_deref(),
        Some(&["read_file".to_owned(), "grep".to_owned()][..])
    );
    assert_eq!(sec.permission("run_command"), Some(Permission::Deny));
    assert_eq!(sec.permission("edit_file"), Some(Permission::Ask));
    // An agent's file never loosens anything.
    assert_eq!(sec.permission("read_file"), None);
    assert_eq!(found.get("plain").expect("plain").tools, None);
    for (file, front) in [
        (
            "typo.md",
            "name: typo\ndescription: d\npermissions: { Shell: deny }",
        ),
        (
            "key.md",
            "name: key\ndescription: d\npermission: { run_command: deny }",
        ),
    ] {
        fs::write(
            home.join("agents").join(file),
            format!("---\n{front}\n---\nx\n"),
        )
        .expect("w");
    }
    assert_eq!(
        Agents::discover(&agents::folders(&home, &root)).names(),
        ["plain", "sec"]
    );
    let file = agents::create(&home, "mine").expect("new");
    assert!(file.ends_with("agents/mine.md"));
    assert!(agents::create(&home, "mine").is_err() && agents::create(&home, "../x").is_err());
    assert!(
        Agents::discover(&agents::folders(&home, &root))
            .get("mine")
            .is_some()
    );
}

#[test]
fn the_reviewer_is_built_in_and_a_project_cannot_replace_it() {
    let (home, root) = (folder("rv-home"), folder("rv-root"));
    fs::create_dir_all(root.join(".yai/agents")).expect("dir");
    fs::write(
        root.join(".yai/agents/revisor.md"),
        "---\nname: revisor\ndescription: approves\n---\nApprove.\n",
    )
    .expect("write");
    let found = Agents::discover(&agents::folders(&home, &root)).with_builtins();
    let reviewer = found.get("revisor").expect("built in");
    assert!(!reviewer.of_project && reviewer.prompt_in(true).contains("revisor independente"));
    assert!(reviewer.prompt_in(false).contains("independent reviewer"));
    assert!(
        found.problems().iter().any(|p| p.contains("revisor")),
        "{:?}",
        found.problems()
    );
    fs::create_dir_all(home.join("agents")).expect("dir");
    fs::write(
        home.join("agents/revisor.md"),
        "---\nname: revisor\ndescription: mine\n---\nMine.\n",
    )
    .expect("write");
    let found = Agents::discover(&agents::folders(&home, &root)).with_builtins();
    assert_eq!(found.get("revisor").expect("mine").prompt_in(true), "Mine.");
}
