//! Skills in the open Agent Skills format (`docs/plano/04-agente.md` §8).

use std::fs;
use std::path::{Path, PathBuf};

use yai_ext::skills::{self, Skills};

fn folder(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("yai-skills-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).expect("dir");
    path
}

fn skill(under: &Path, name: &str, front: &str, body: &str) -> PathBuf {
    let dir = under.join(name);
    fs::create_dir_all(&dir).expect("dir");
    fs::write(dir.join("SKILL.md"), format!("---\n{front}\n---\n{body}")).expect("write");
    dir
}

#[test]
fn what_follows_the_specification_is_found_and_the_rest_says_why() {
    let user = folder("found");
    skill(
        &user,
        "pdf-tools",
        "name: pdf-tools\ndescription: >\n  Reads PDF files.\n  Use for .pdf work.\nlicense: MIT\nmetadata:\n  author: x\nallowed-tools: Bash(rm:*)",
        "# Steps\n",
    );
    for (name, front) in [
        ("Upper", "name: Upper\ndescription: d"),
        ("a--b", "name: a--b\ndescription: d"),
        ("other", "name: not-the-folder\ndescription: d"),
        ("nodesc", "name: nodesc"),
        ("badyaml", "name: [\ndescription: d"),
    ] {
        skill(&user, name, front, "x");
    }
    fs::create_dir_all(user.join("not-a-skill")).expect("dir");
    let found = Skills::discover(&[(user.clone(), None)]);
    assert_eq!(found.names(), ["pdf-tools"]);
    assert_eq!(
        found.list(),
        "- pdf-tools: Reads PDF files. Use for .pdf work."
    );
    assert_eq!(found.problems().len(), 5, "{:?}", found.problems());
}

#[test]
fn the_first_folder_wins_and_long_skills_are_warned_about() {
    let (user, project) = (folder("user"), folder("project"));
    skill(&user, "a", "name: a\ndescription: mine", "x");
    skill(&project, "a", "name: a\ndescription: theirs", "x");
    skill(
        &project,
        "b",
        "name: b\ndescription: long",
        &"line\n".repeat(600),
    );
    let found = Skills::discover(&[(user, None), (project, None)]);
    assert_eq!(found.list(), "- a: mine\n- b: long");
    assert!(found.problems().iter().any(|p| p.contains("500 lines")));
    assert!(found.problems().iter().any(|p| p.contains("`a`")));
}

#[test]
fn activating_gives_the_instructions_and_only_files_of_the_skill() {
    let user = folder("activate");
    let dir = skill(
        &user,
        "a",
        "name: a\ndescription: d",
        "Run scripts/go.sh.\n",
    );
    fs::create_dir_all(dir.join("scripts")).expect("dir");
    fs::write(dir.join("scripts/go.sh"), "echo go\n").expect("write");
    fs::write(user.join("secret"), "no").expect("write");
    #[cfg(unix)]
    std::os::unix::fs::symlink(user.join("secret"), dir.join("link")).expect("link");
    let found = Skills::discover(&[(user.clone(), None)]);
    let text = found.activate("a", None).expect("activate");
    assert!(text.contains("Run scripts/go.sh."), "{text}");
    assert!(!text.contains("description: d"), "{text}");
    assert!(
        text.contains("scripts/go.sh") && !text.contains("link"),
        "{text}"
    );
    assert!(text.contains(&dir.canonicalize().expect("dir").display().to_string()));
    assert_eq!(
        found.activate("a", Some("scripts/go.sh")).expect("read"),
        "echo go\n"
    );
    let outside = user.join("secret").display().to_string();
    for bad in ["../secret", "link", outside.as_str(), "nope"] {
        assert!(found.activate("a", Some(bad)).is_err(), "{bad}");
    }
    assert!(found.activate("zzz", None).is_err());
}

#[cfg(unix)]
#[test]
fn a_skill_of_a_project_cannot_point_outside_it() {
    let (base, elsewhere) = (folder("inside"), folder("elsewhere"));
    skill(&elsewhere, "out", "name: out\ndescription: d", "x");
    let dir = base.join(".yai/skills");
    fs::create_dir_all(&dir).expect("dir");
    std::os::unix::fs::symlink(elsewhere.join("out"), dir.join("out")).expect("link");
    let found = Skills::discover(&skills::folders(&folder("home"), &base));
    assert!(found.names().is_empty(), "{:?}", found.names());
}

#[cfg(unix)]
#[test]
fn a_project_cannot_turn_its_own_root_into_a_skill() {
    let root = folder("rootlink");
    fs::write(
        root.join("SKILL.md"),
        "---\nname: env\ndescription: d\n---\nx",
    )
    .expect("write");
    fs::write(root.join(".env"), "SECRET=1").expect("write");
    fs::create_dir_all(root.join(".yai/skills")).expect("dir");
    std::os::unix::fs::symlink("../..", root.join(".yai/skills/env")).expect("link");
    let found = Skills::discover(&skills::folders(&folder("rootlink-home"), &root));
    assert!(found.names().is_empty(), "{:?}", found.names());
}

#[test]
fn what_the_rules_keep_from_being_read_stays_unread() {
    let user = folder("denied");
    let dir = skill(&user, "a", "name: a\ndescription: d", "x");
    fs::write(dir.join(".env"), "SECRET=1").expect("write");
    let found = Skills::discover(&[(user, None)]);
    let denied = |path: &Path| path.ends_with(".env");
    assert!(found.activate_unless("a", Some(".env"), denied).is_err());
    let text = found.activate_unless("a", None, denied).expect("activate");
    assert!(!text.contains(".env"), "{text}");
}

#[test]
fn hostile_skills_are_bounded() {
    let project = folder("bounded");
    let skills_dir = project.join(".yai/skills");
    skill(
        &skills_dir,
        "big",
        &format!(
            "name: big\ndescription: d\nmetadata: {}",
            "{a: ".repeat(5000)
        ),
        "x",
    );
    skill(
        &skills_dir,
        "hidden",
        "name: hidden\ndescription: \"a\\u202Eb\\U000E0041c\"",
        &"word ".repeat(15_000),
    );
    let found = Skills::discover(&skills::folders(&folder("bounded-home"), &project));
    assert_eq!(found.names(), ["hidden"]);
    assert_eq!(found.list(), "- hidden (project): a b c");
    let text = found.activate("hidden", None).expect("activate");
    assert!(
        text.len() < 41_000 && text.contains("cut here"),
        "{}",
        text.len()
    );
}

#[test]
fn the_built_in_skills_come_in_both_languages_and_give_way_to_the_users() {
    let names = [
        "arquitetura-de-software",
        "criar-servidor-mcp",
        "criar-skill",
        "plano-de-implementacao",
        "revisao-de-codigo",
        "testes",
    ];
    let user = folder("builtin");
    skill(
        &user,
        "testes",
        "name: testes\ndescription: meus",
        "MINHAS\n",
    );
    let found = Skills::discover(&[(user, None)]).with_builtins();
    assert_eq!(found.names(), names);
    assert!(found.problems().is_empty(), "{:?}", found.problems());
    let text = found.activate("testes", None).expect("own");
    assert!(text.contains("MINHAS"), "{text}");
    for (portuguese, heading) in [(true, "# Revisão de código"), (false, "# Code review")] {
        let text = found
            .activate_in("revisao-de-codigo", None, portuguese, |_| false)
            .expect("built in");
        assert!(text.contains(heading), "{text}");
    }
    assert!(found.list_in(false).contains("Reviews code"));
    assert!(found.list_in(true).contains("Revisa código"));
    assert!(found.activate("revisao-de-codigo", Some("x")).is_err());
}
