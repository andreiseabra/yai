use std::fs;
use std::path::PathBuf;

use yai_core::config::{Config, complete_onboarding, set};
use yai_protocol::{Language, PermissionMode};

fn folders(name: &str, user: &str, project: &str) -> (PathBuf, PathBuf) {
    let base = std::env::temp_dir().join(format!("yai-config-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let (home, root) = (base.join("home"), base.join("project"));
    fs::create_dir_all(&home).expect("dir");
    fs::create_dir_all(root.join(".yai")).expect("dir");
    fs::write(home.join("config.toml"), user).expect("write");
    fs::write(root.join(".yai/config.toml"), project).expect("write");
    (home, root)
}

#[test]
fn flags_beat_the_environment_which_beats_the_project_and_then_the_user() {
    let (home, root) = folders(
        "order",
        "model = \"user\"\nprofile = \"user\"\nlanguage = \"en\"\npermission_mode = \"accept_edits\"",
        "model = \"project\"\nprofile = \"project\"",
    );
    let env = |name: &str| (name == "YAI_MODEL").then(|| "env".to_owned());
    let config = Config::load(Some(&home), &root, env, Config::default()).expect("load");
    assert_eq!(config.model.as_deref(), Some("env"));
    assert_eq!(config.profile.as_deref(), Some("project"));
    assert_eq!(config.language, Some(Language::En));
    assert_eq!(config.permission_mode, Some(PermissionMode::AcceptEdits));

    let flags = Config {
        model: Some("flag".into()),
        language: Some(Language::PtBr),
        ..Config::default()
    };
    let config = Config::load(Some(&home), &root, env, flags).expect("load");
    assert_eq!(config.model.as_deref(), Some("flag"));
    assert_eq!(config.language, Some(Language::PtBr));
}

/// A cloned repository must not be able to loosen what the agent may do.
#[test]
fn the_project_can_only_make_the_mode_stricter() {
    for (mode, expected) in [
        ("full_access", PermissionMode::Manual),
        ("auto", PermissionMode::Manual),
        ("accept_edits", PermissionMode::Manual),
        ("plan", PermissionMode::Plan),
    ] {
        let project = format!("permission_mode = \"{mode}\"");
        let (home, root) = folders(mode, "permission_mode = \"manual\"", &project);
        let config = Config::load(Some(&home), &root, |_| None, Config::default()).expect("load");
        assert_eq!(config.permission_mode, Some(expected), "{mode}");
    }
    let (home, root) = folders(
        "strict",
        "permission_mode = \"plan\"",
        "permission_mode = \"manual\"",
    );
    let config = Config::load(Some(&home), &root, |_| None, Config::default()).expect("load");
    assert_eq!(config.permission_mode, Some(PermissionMode::Plan));
}

#[test]
fn missing_files_are_fine_and_broken_ones_say_which() {
    let (home, root) = folders("missing", "", "");
    fs::remove_file(home.join("config.toml")).expect("remove");
    assert_eq!(
        Config::load(Some(&home), &root, |_| None, Config::default()).expect("load"),
        Config::default()
    );
    for bad in [
        "model = ",
        "language = \"fr\"",
        "permission_mode = \"yolo\"",
    ] {
        fs::write(home.join("config.toml"), bad).expect("write");
        let error = Config::load(Some(&home), &root, |_| None, Config::default())
            .expect_err(bad)
            .to_string();
        assert!(error.contains("config.toml"), "{error}");
    }
    fs::write(home.join("config.toml"), "").expect("write");
    let env = |name: &str| (name == "YAI_LANG").then(|| "fr".to_owned());
    let error = Config::load(Some(&home), &root, env, Config::default()).expect_err("env");
    assert!(error.to_string().contains("YAI_LANG"), "{error}");
}

#[test]
fn only_the_users_file_keeps_the_apps_server_running() {
    let base = std::env::temp_dir().join(format!("yai-keep-{}", std::process::id()));
    let (home, root) = (base.join("home"), base.join("project"));
    std::fs::create_dir_all(root.join(".yai")).expect("dir");
    std::fs::create_dir_all(&home).expect("dir");
    let load = || Config::load(Some(&home), &root, |_| None, Config::default()).expect("load");
    let keep = "[app]\nkeep_server = true\n";
    std::fs::write(root.join(".yai").join("config.toml"), keep).expect("write");
    assert!(!load().keep_server);
    std::fs::write(home.join("config.toml"), keep).expect("write");
    assert!(load().keep_server);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn finishing_onboarding_is_kept_in_the_users_file_only() {
    let base = std::env::temp_dir().join(format!("yai-onboard-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let (home, project) = (base.join("home"), base.join("project"));
    fs::create_dir_all(&home).expect("home");
    fs::create_dir_all(project.join(".yai")).expect("project");
    let load = || Config::load(Some(&home), &project, |_| None, Config::default());
    // A repository cannot say the tour was taken.
    let shared = project.join(".yai").join("config.toml");
    fs::write(&shared, "[app]\nonboarded = true\n").expect("write");
    assert!(!load().expect("load").onboarded);
    let file = home.join("config.toml");
    fs::write(
        &file,
        "# mine\nlanguage = \"en\"\n[app]\nkeep_server = true\n",
    )
    .expect("write");
    complete_onboarding(&home).expect("complete");
    let after = load().expect("load");
    assert!(after.onboarded && after.keep_server);
    assert_eq!(after.language, Some(Language::En));
    assert!(fs::read_to_string(&file).expect("read").contains("# mine"));
    fs::write(&file, "app = 3\n").expect("write");
    assert!(complete_onboarding(&home).is_err());
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn writers_at_the_same_time_lose_nothing() {
    let home = std::env::temp_dir().join(format!("yai-writers-{}", std::process::id()));
    let _ = fs::remove_dir_all(&home);
    fs::create_dir_all(&home).expect("home");
    let file = home.join("config.toml");
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                for _ in 0..20 {
                    complete_onboarding(&home).expect("onboarded");
                    set(None, &file, "language", "en", false).expect("language");
                    set(None, &file, "model", "m", false).expect("model");
                }
            });
        }
    });
    let config =
        Config::load(Some(&home), &home.join("none"), |_| None, Config::default()).expect("load");
    assert!(config.onboarded);
    assert_eq!(config.model.as_deref(), Some("m"));
    let _ = fs::remove_dir_all(&home);
}
