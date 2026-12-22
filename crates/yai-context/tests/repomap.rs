//! The repository map (task 03.2).

use std::fs;
use std::path::PathBuf;

use yai_context::RepoMap;

fn repo(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let root = std::env::temp_dir().join(format!("yai-map-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    for (path, text) in files {
        let path = root.join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("folder");
        fs::write(path, text).expect("file");
    }
    root
}

#[test]
fn every_language_gives_definitions() {
    let samples = [
        ("a.rs", "pub fn read_config() {}"),
        ("a.py", "def read_config():\n    pass"),
        ("a.js", "function readConfig() {}"),
        ("a.ts", "export function readConfig(): void {}"),
        ("a.tsx", "export function ReadConfig() { return <p/> }"),
        ("a.go", "package a\nfunc ReadConfig() {}"),
        ("A.java", "class Reader { void readConfig() {} }"),
        ("a.c", "int read_config(void) { return 0; }"),
        ("a.cpp", "int read_config() { return 0; }"),
        ("a.cs", "class Reader { void ReadConfig() {} }"),
        ("a.rb", "def read_config\nend"),
        ("a.php", "<?php function readConfig() {}"),
    ];
    let root = repo("langs", &samples);
    let mut map = RepoMap::default();
    assert_eq!(map.update(&root, &|_| true), samples.len());
    let text = map.render("", &[], 4000);
    for (path, _) in samples {
        let after = text.split(&format!("{path}:\n")).nth(1).unwrap_or_default();
        assert!(after.starts_with("  "), "{path}: {text}");
    }
}

#[test]
fn the_request_and_the_references_decide_the_order() {
    let root = repo(
        "rank",
        &[
            (
                "src/download.rs",
                "pub fn download_package() { connect_timeout(); }",
            ),
            ("src/net.rs", "pub fn connect_timeout() {}"),
            ("src/colors.rs", "pub fn paint_banner() {}"),
            (".gitignore", "secret.rs\n"),
            ("secret.rs", "pub fn download_secret() {}"),
        ],
    );
    let mut map = RepoMap::default();
    map.update(&root, &|_| true);
    let order: Vec<&str> = map
        .rank("corrija o download do pacote", &[])
        .iter()
        .map(|f| f.path)
        .collect();
    // Matching first, then what it depends on; ignored files are not there.
    assert_eq!(order, ["src/download.rs", "src/net.rs", "src/colors.rs"]);
}

#[test]
fn only_what_changed_is_read_again_and_the_budget_holds() {
    let many: Vec<(String, String)> = (0..40)
        .map(|i| {
            (
                format!("m{i}.py"),
                format!("def handler_number_{i}():\n    pass"),
            )
        })
        .collect();
    let many: Vec<(&str, &str)> = many.iter().map(|(a, b)| (&a[..], &b[..])).collect();
    let root = repo("cache", &many);
    let cache = root.join(".cache/map.json");
    let mut map = RepoMap::default();
    assert_eq!(map.update(&root, &|_| true), 40);
    map.save(&cache).expect("save");
    let mut map = RepoMap::load(&cache);
    assert_eq!(map.update(&root, &|_| true), 0);
    fs::write(root.join("m1.py"), "def other_thing_entirely():\n    pass").expect("write");
    fs::remove_file(root.join("m2.py")).expect("remove");
    assert_eq!(map.update(&root, &|_| true), 1);
    let text = map.render("", &[], 100);
    assert!(text.len() <= 400, "{}", text.len());
    assert!(!map.render("", &[], 4000).contains("m2.py"));
}

#[test]
fn what_is_refused_and_the_values_of_constants_stay_out() {
    let root = repo(
        "secret",
        &[
            ("config/keys.py", "def load_keys():\n    pass"),
            ("settings.py", "API_KEY = \"sk-very-secret\"\n"),
        ],
    );
    let mut map = RepoMap::default();
    map.update(&root, &|path| !path.starts_with("config/"));
    let text = map.render("keys", &[], 500);
    assert!(
        text.contains("API_KEY") && !text.contains("sk-very"),
        "{text}"
    );
    assert!(!text.contains("load_keys"), "{text}");
}
