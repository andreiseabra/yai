//! Rules and modes (`docs/plano/10-permissoes.md` §2 and §3).

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};
use yai_core::permissions::Permissions;
use yai_protocol::PermissionMode::{self, AcceptEdits, Auto, DontAsk, FullAccess, Manual, Plan};
use yai_protocol::PermissionRule::{self, Allow, Ask, Deny};

fn folder(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("yai-perm-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(path.join("src")).expect("dir");
    path
}

fn rules(list: &[(PermissionRule, &str)]) -> Permissions {
    // Tests run in parallel, so each set of rules has a folder of its own.
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = folder(&format!("rules-{}", NEXT.fetch_add(1, Ordering::Relaxed)));
    // `cp` only runs unasked on a file that exists.
    fs::write(root.join("src/a.rs"), "x").expect("write");
    let mut permissions = Permissions::new(root);
    for (kind, rule) in list {
        permissions.add(*kind, rule).expect("rule");
    }
    permissions
}

fn shell(cmd: &str) -> (&'static str, Value) {
    ("run_command", json!({ "cmd": cmd }))
}

fn file(tool: &'static str, path: &str) -> (&'static str, Value) {
    (tool, json!({ "path": path }))
}

fn check(
    permissions: &Permissions,
    mode: PermissionMode,
    call: (&str, Value),
    want: PermissionRule,
) {
    assert_eq!(
        permissions.decide(mode, call.0, &call.1),
        want,
        "{mode:?} {} {}",
        call.0,
        call.1
    );
}

#[test]
fn deny_beats_ask_which_beats_allow_however_specific() {
    let p = rules(&[
        (Allow, "Shell(git push origin main)"),
        (Deny, "Shell(git push *)"),
        (Allow, "Edit(src/a.rs)"),
        (Ask, "Edit(src/**)"),
        (Allow, "Edit(**)"),
    ]);
    check(&p, FullAccess, shell("git push origin main"), Deny);
    check(&p, AcceptEdits, file("edit_file", "src/a.rs"), Ask);
    check(&p, Manual, file("edit_file", "README.md"), Allow);
}

#[test]
fn without_a_matching_rule_the_mode_decides() {
    let p = rules(&[]);
    for (mode, read, edit, safe, other) in [
        (Plan, Allow, Deny, Allow, Deny),
        (Manual, Allow, Ask, Allow, Ask),
        (AcceptEdits, Allow, Allow, Allow, Ask),
        (Auto, Allow, Allow, Allow, Ask),
        (DontAsk, Allow, Deny, Deny, Deny),
        (FullAccess, Allow, Allow, Allow, Allow),
    ] {
        check(&p, mode, file("read_file", "src/a.rs"), read);
        check(&p, mode, ("grep", json!({"pattern": "x"})), read);
        check(&p, mode, file("write_file", "src/a.rs"), edit);
        check(&p, mode, shell("ls"), safe);
        check(&p, mode, shell("cargo build"), other);
        check(&p, mode, ("something_else", json!({})), other);
    }
    check(
        &p,
        AcceptEdits,
        shell("mkdir -p out && cp src/a.rs out/"),
        Allow,
    );
    check(&p, AcceptEdits, shell("cp src/a.rs /etc/x"), Ask);
    check(&p, AcceptEdits, shell("rm -r src"), Ask);
    check(&p, Plan, file("write_file", "docs/plans/next.md"), Allow);
    check(
        &p,
        Plan,
        file("write_file", "docs/plans/../../src/a.rs"),
        Deny,
    );
}

#[test]
fn only_commands_that_cannot_change_or_leak_run_without_asking() {
    let p = rules(&[]);
    for cmd in [
        "ls -la src",
        "cat src/a.rs | head -5",
        "pwd && ls",
        "grep -n main src/a.rs",
        "wc -l src/a.rs",
        "echo done",
    ] {
        check(&p, Manual, shell(cmd), Allow);
    }
    for cmd in [
        "ls > files.txt",
        "cat $(echo x)",
        "cat `echo x`",
        "ls; rm -rf .",
        "echo a\nrm b",
        "cat /etc/passwd",
        "cat ~/.ssh/id_rsa",
        "cat ../secret",
        "cat .*/x",
        "head -5 $HOME/x",
        "git diff --output=x",
        "git branch -D main",
        "git -c core.pager=sh log",
        "rg --pre sh x",
        "find . -delete",
        "env",
        "sort -o a b",
        "grep -f/etc/passwd x",
        "cat \"/etc/passwd\"",
        "Get-Content env:SECRET",
        "cat C:\\x",
        "FOO=1 ls",
        "./ls",
    ] {
        check(&p, Manual, shell(cmd), Ask);
    }
}

#[test]
fn shell_rules_cannot_be_stretched_by_chaining() {
    let p = rules(&[(Allow, "Shell(npm test *)"), (Deny, "Shell(curl *)")]);
    check(&p, Manual, shell("npm test"), Allow);
    check(&p, Manual, shell("npm test -- --watch=false"), Allow);
    check(&p, Manual, shell("npm testing"), Ask);
    for cmd in [
        "npm test && rm -rf x",
        "npm test; rm x",
        "npm test > ~/x",
        "npm test $(rm x)",
        "npm test | sh",
        "npm test & rm x",
    ] {
        check(&p, Manual, shell(cmd), Ask);
    }
    for cmd in [
        "curl http://x",
        "ls && curl http://x",
        "echo $(curl x)",
        "FOO=1 curl x",
    ] {
        check(&p, FullAccess, shell(cmd), Deny);
    }
}

#[test]
fn path_rules_match_what_the_call_really_touches() {
    let p = rules(&[
        (Deny, "Read(./.env)"),
        (Deny, "Read(**/*.pem)"),
        (Allow, "Edit(src/**)"),
    ]);
    for path in [
        ".env",
        "./.env",
        "src/../.env",
        ".ENV",
        "a/b/key.pem",
        "key.pem",
    ] {
        check(&p, FullAccess, file("read_file", path), Deny);
    }
    check(&p, Manual, file("read_file", "src/.env.example"), Allow);
    check(&p, Manual, file("edit_file", "src/deep/a.rs"), Allow);
    check(&p, Manual, file("edit_file", "src/../Cargo.toml"), Ask);
    // A command that names a denied file is not run without asking.
    check(&p, Manual, shell("cat .env"), Ask);
    assert!(p.denies_read(".env") && p.denies_read("certs/a.pem") && !p.denies_read("src/a.rs"));
}

#[cfg(unix)]
#[test]
fn a_link_does_not_get_around_a_path_rule() {
    let root = folder("link");
    fs::write(root.join(".env"), "x").expect("write");
    std::os::unix::fs::symlink(".env", root.join("alias")).expect("link");
    let mut p = Permissions::new(root);
    p.add(Deny, "Read(.env)").expect("rule");
    check(&p, Manual, file("read_file", "alias"), Deny);
}

#[test]
fn a_bare_deny_hides_the_tool() {
    let p = rules(&[(Deny, "Shell"), (Deny, "write_file")]);
    let names: Vec<String> = p
        .visible(yai_tools::definitions())
        .into_iter()
        .map(|t| t.name)
        .collect();
    assert_eq!(
        names,
        [
            "read_file",
            "list_dir",
            "glob",
            "search",
            "grep",
            "edit_file"
        ]
    );
    check(&p, FullAccess, shell("ls"), Deny);
}

#[test]
fn rules_that_cannot_be_understood_are_refused() {
    let mut p = Permissions::new(folder("bad"));
    for rule in ["", "Shell(", "Edit(a{)", "Shell()"] {
        assert!(p.add(Deny, rule).is_err(), "{rule}");
    }
}

#[test]
fn the_three_scopes_are_read_and_a_deny_in_any_wins() {
    let (root, user) = (folder("scopes"), folder("scopes-user"));
    fs::create_dir_all(root.join(".yai")).expect("dir");
    let put = |path: PathBuf, text: &str| fs::write(path, text).expect("write");
    put(
        user.join("settings.json"),
        r#"{"permissions":{"deny":["Shell(curl *)"],"allow":["Shell(make *)"]}}"#,
    );
    put(
        root.join(".yai/settings.json"),
        r#"{"permissions":{"allow":["Shell(curl *)"],"deny":["Shell(make clean)"]}}"#,
    );
    put(
        root.join(".yai/settings.local.json"),
        r#"{"permissions":{"allow":["Shell(npm test)"]}}"#,
    );

    let waiting = yai_core::permissions::pending(&root, &user).expect("pending");
    yai_core::permissions::approve(&root, &user, &waiting).expect("approve");
    let trusted = Permissions::load(&root, &user).expect("load");
    check(&trusted, Manual, shell("curl x"), Deny);
    check(&trusted, Manual, shell("make clean"), Deny);
    check(&trusted, Manual, shell("make all"), Allow);
    check(&trusted, Manual, shell("npm test"), Allow);

    // Until the user approves them, the project can only restrict.
    let stranger = folder("scopes-stranger");
    put(
        stranger.join("settings.json"),
        &fs::read_to_string(user.join("settings.json")).expect("user settings"),
    );
    let fresh = Permissions::load(&root, &stranger).expect("load");
    check(&fresh, Manual, shell("npm test"), Ask);
    check(&fresh, Manual, shell("make clean"), Deny);
    check(&fresh, Manual, shell("make all"), Allow);

    put(root.join(".yai/settings.json"), "{ not json");
    let error = Permissions::load(&root, &user).expect_err("broken file");
    assert!(error.to_string().contains("settings.json"), "{error}");
}

#[test]
fn dont_ask_again_saves_exactly_what_was_shown() {
    let (root, user) = (folder("remember"), folder("remember-user"));
    let mut p = Permissions::load(&root, &user).expect("load");
    let call = shell("npm run build");
    let pattern = p.pattern_for(call.0, &call.1).expect("pattern");
    assert_eq!(pattern, "Shell(npm run build)");
    p.remember(&pattern).expect("remember");
    check(&p, Manual, call, Allow);
    check(&p, Manual, shell("npm run build --prod"), Ask);
    let saved = Permissions::load(&root, &user).expect("load");
    check(&saved, Manual, shell("npm run build"), Allow);

    // Edits are remembered only while the session lasts.
    let call = file("edit_file", "src/a.rs");
    let pattern = p.pattern_for(call.0, &call.1).expect("pattern");
    assert_eq!(pattern, "Edit(src/a.rs)");
    p.remember(&pattern).expect("remember");
    check(&p, Manual, call.clone(), Allow);
    let saved = Permissions::load(&root, &user).expect("load");
    check(&saved, Manual, call, Ask);
}

#[test]
fn saving_keeps_the_rest_of_the_file_and_refuses_links() {
    let (root, user) = (folder("keep"), folder("keep-user"));
    fs::create_dir_all(root.join(".yai")).expect("dir");
    let local = root.join(".yai/settings.local.json");
    fs::write(
        &local,
        r#"{"theme":"dark","permissions":{"deny":["Shell(rm *)"]}}"#,
    )
    .expect("write");
    let mut p = Permissions::load(&root, &user).expect("load");
    p.remember("Shell(make)").expect("remember");
    let saved: Value =
        serde_json::from_str(&fs::read_to_string(&local).expect("read")).expect("json");
    assert_eq!(
        saved,
        json!({"theme":"dark","permissions":{"deny":["Shell(rm *)"],"allow":["Shell(make)"]}})
    );

    #[cfg(unix)]
    {
        fs::remove_file(&local).expect("remove");
        std::os::unix::fs::symlink(user.join("elsewhere.json"), &local).expect("link");
        assert!(p.remember("Shell(make all)").is_err());
        assert!(!user.join("elsewhere.json").exists());
    }
}

#[test]
fn no_pattern_is_offered_when_it_cannot_be_exact() {
    let p = rules(&[]);
    for cmd in [
        "watch ls",
        "find . -exec rm {} ;",
        "sh -c 'ls'",
        "bash x.sh",
        "sudo make",
        "env X=1 make",
        "xargs rm",
        "make && make install",
        "make > log",
        "ls *.rs",
        "python -c 'x'",
        "ssh host ls",
        "/usr/bin/env node",
        "FOO=1 make",
    ] {
        let call = shell(cmd);
        assert_eq!(p.pattern_for(call.0, &call.1), None, "{cmd}");
    }
    assert_eq!(
        p.pattern_for("edit_file", &json!({"path": "src/[a].rs"})),
        None
    );
}

/// Every one of these was, or could be, a way to act without being asked.
#[cfg(unix)]
#[test]
fn nothing_that_can_run_write_or_leak_is_allowed_unasked() {
    use std::os::unix::fs::symlink;
    let root = folder("attack");
    for dir in [".git", ".yai", "docs/plans", "lib/.git"] {
        fs::create_dir_all(root.join(dir)).expect("dir");
    }
    fs::write(root.join("x"), "x").expect("write");
    fs::write(root.join("src/a.rs"), "x").expect("write");
    symlink("/etc/passwd", root.join("leak")).expect("link");
    symlink("/tmp", root.join("out")).expect("link");
    symlink("../../src", root.join("docs/plans/code")).expect("link");
    let p = Permissions::new(root);
    for mode in [Plan, Manual, AcceptEdits] {
        for cmd in [
            "git status",
            "git diff",
            "git log",
            "rg x src",
            "cat leak",
            "cat .?/.?/x",
            "cat ./.*/x",
            "cat src/*",
            "cat a,//host/x",
            "cat \u{2018}/etc/passwd\u{2019}",
            "cat 'x'",
            "grep -r x .",
            "grep -Rn x src",
            "grep --file=x y",
            "cp x .GIT/config",
            "cp x .YAI/settings.local.json",
            "mv x .g?t/config",
            "cp x out/y",
            "cp x leak",
            "cp -R lib .",
            "mv lib src",
            "mv x .yai",
            "cp x docs/plans/code/b.rs",
        ] {
            assert_ne!(
                p.decide(mode, "run_command", &json!({"cmd": cmd})),
                Allow,
                "{mode:?}: {cmd}"
            );
        }
    }
    check(&p, Plan, file("write_file", "docs/plans/code/b.rs"), Deny);
    check(&p, AcceptEdits, shell("cp x src/b"), Allow);
    check(&p, AcceptEdits, shell("mv x src"), Allow);
    // Only from the root of the project.
    check(
        &p,
        Manual,
        ("run_command", json!({"cmd": "ls", "cwd": "lib"})),
        Ask,
    );
}

#[test]
fn file_commands_obey_the_edit_rules_and_read_rules_cover_the_shell() {
    let root = folder("rules-shell");
    fs::write(root.join("a"), "x").expect("write");
    fs::write(root.join(".env"), "x").expect("write");
    let mut p = Permissions::new(root);
    for (kind, rule) in [
        (Deny, "Edit(src/**)"),
        (Deny, "Read(.env)"),
        (Allow, "Shell(npm test)"),
        (Allow, "Shell(make *)"),
    ] {
        p.add(kind, rule).expect("rule");
    }
    check(&p, AcceptEdits, shell("cp a src/b"), Ask);
    check(&p, AcceptEdits, shell("mv a src"), Ask);
    check(&p, AcceptEdits, shell("cp .env b"), Ask);
    for cmd in ["cat .env", "make x; cat .env", "cat .e*", "grep -r KEY ."] {
        check(&p, Manual, shell(cmd), Ask);
    }
    check(
        &p,
        Manual,
        ("run_command", json!({"cmd": "npm test", "cwd": "src"})),
        Ask,
    );
    assert_eq!(
        p.pattern_for("run_command", &json!({"cmd": "make", "cwd": "src"})),
        None
    );
}

#[test]
fn a_rule_that_would_be_ignored_is_refused() {
    let mut p = Permissions::new(folder("ignored"));
    for rule in ["Bash(rm *)", "Write(src/**)", "read_file(.env)", "shell"] {
        assert!(p.add(Deny, rule).is_err(), "{rule}");
    }
    for rule in ["run_command", "Mcp(github__*)", "github__create_issue"] {
        assert!(p.add(Deny, rule).is_ok(), "{rule}");
    }
    let (root, user) = (folder("shape"), folder("shape-user"));
    fs::write(user.join("settings.json"), r#"{"permissions": []}"#).expect("write");
    assert!(Permissions::load(&root, &user).is_err());
}

#[test]
fn a_command_left_running_is_not_remembered() {
    let root = std::env::temp_dir().join(format!("yai-bg-{}", std::process::id()));
    std::fs::create_dir_all(&root).expect("dir");
    let permissions = yai_core::permissions::Permissions::load(&root, &root).expect("load");
    let args = |background| serde_json::json!({"cmd": "npm run dev", "background": background});
    assert!(
        permissions
            .pattern_for("run_command", &args(false))
            .is_some()
    );
    assert_eq!(permissions.pattern_for("run_command", &args(true)), None);
}

#[test]
fn leaving_the_sandbox_is_always_asked_whatever_the_rules_say() {
    let p = rules(&[(Allow, "Shell(docker *)"), (Deny, "Shell(rm *)")]);
    let out = |cmd: &str| ("run_command", json!({ "cmd": cmd, "unsandboxed": true }));
    for mode in [Manual, AcceptEdits, Auto] {
        check(&p, mode, out("docker ps"), Ask);
    }
    check(&p, DontAsk, out("docker ps"), Deny);
    check(&p, Plan, out("docker ps"), Deny);
    check(&p, FullAccess, out("docker ps"), Allow);
    check(&p, Manual, out("rm -rf x"), Deny);
    assert_eq!(p.pattern_for("run_command", &out("docker ps").1), None);
}

#[test]
fn some_actions_are_asked_even_with_a_rule_that_allows_them() {
    let p = rules(&[(Allow, "Shell"), (Deny, "Shell(sudo reboot)")]);
    for cmd in [
        "git push --force",
        "git push -f origin main",
        "git push origin +main",
        "git push origin --delete old",
        "git push origin :old",
        "git -C . push --force-with-lease",
        "FOO=1 git push --force",
        "cargo build && git push -fu origin x",
        "git filter-branch --all",
        "sudo apt install x",
        "brew install wget",
        "apt-get install -y x",
        "npm install -g typescript",
        "cargo install ripgrep",
        "cargo publish",
        "npm publish",
        "rm -rf /",
        "rm -rf ~",
        "rm -r .",
        "rm -rf ../other",
        "bash -c 'git push --force'",
    ] {
        for mode in [Manual, AcceptEdits, Auto] {
            check(&p, mode, shell(cmd), Ask);
        }
        check(&p, DontAsk, shell(cmd), Deny);
        // Full access runs it; the audit log marks it (task 04.10).
        check(&p, FullAccess, shell(cmd), Allow);
    }
    for cmd in [
        "git push origin main",
        "rm -rf target",
        "npm install",
        "git commit -m force",
    ] {
        check(&p, Manual, shell(cmd), Allow);
    }
    check(&p, Manual, shell("sudo reboot"), Deny);
    assert_eq!(
        p.pattern_for("run_command", &json!({"cmd": "git push --force"})),
        None
    );
}

#[test]
fn installing_skills_is_always_asked() {
    let p = rules(&[(Allow, "Shell(yai *)")]);
    for cmd in [
        "yai skills add ./x --yes",
        "yai skills new x",
        "yai skills remove x",
    ] {
        check(&p, Auto, shell(cmd), Ask);
    }
    check(&p, Auto, shell("yai skills list"), Allow);
}

#[test]
fn no_rule_or_mode_hands_the_servers_token_to_an_mcp_tool() {
    let base = std::env::temp_dir().join(format!("yai-mcp-token-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let (root, yai) = (base.join("project"), base.join("yai"));
    fs::create_dir_all(&root).expect("dir");
    fs::create_dir_all(yai.join("server-auth")).expect("dir");
    fs::write(yai.join("server-auth/7.token"), "t").expect("token");
    let mut permissions = Permissions::load(&root, &yai).expect("load");
    permissions.add(Allow, "Mcp(fs)").expect("rule");
    let home = std::env::home_dir().expect("home");
    let text = |path: PathBuf| path.to_string_lossy().into_owned();
    let token = text(yai.join("server-auth/7.token"));
    for args in [
        json!({ "path": token }),
        json!({ "path": text(yai.join("server-auth")) }),
        json!({ "path": text(yai.clone()) }),
        json!({ "path": text(base.clone()) }),
        json!({ "path": "/" }),
        json!({ "path": "../yai/server-auth/7.token" }),
        json!({ "path": "../yai/SERVER-AUTH/7.token" }),
        json!({ "uri": format!("file://{token}") }),
        json!({ "options": { "paths": ["a.rs", "../yai"] } }),
        json!({ "path": text(home.join(".yai/server-auth/7.token")) }),
        json!({ "path": "~/.yai" }),
        json!({ "path": "~" }),
    ] {
        for mode in [Manual, Auto, DontAsk, FullAccess] {
            let decision = permissions.decide(mode, "mcp__fs__read", &args);
            assert_eq!(decision, Deny, "{mode:?} {args}");
        }
    }
    for args in [
        json!({ "path": "src/main.rs" }),
        json!({ "path": "." }),
        json!({ "query": "what is a server-auth token?", "limit": 3 }),
        json!({ "text": "" }),
    ] {
        let decision = permissions.decide(Manual, "mcp__fs__read", &args);
        assert_eq!(decision, Allow, "{args}");
    }
}
