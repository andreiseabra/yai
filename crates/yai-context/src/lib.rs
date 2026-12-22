//! What the model is told before the conversation (`docs/plano/04-agente.md` §13).
//! Built once per session, so the prompt prefix stays the same.

mod repomap;
mod tags;

pub use repomap::{Ranked, RepoMap, terms, words};
pub use tags::{Definition, FileTags};

use std::fs;
use std::path::Path;

use yai_protocol::Language;

const PT_BR: &str = include_str!("../../../resources/prompts/system.pt-BR.md");
const EN: &str = include_str!("../../../resources/prompts/system.en.md");

/// Words that only one of the two languages uses.
const PORTUGUESE: &[&str] = &[
    "o", "os", "um", "uma", "de", "da", "em", "na", "que", "para", "com", "não", "esse", "esta",
    "isso", "crie", "faça", "rode", "corrija", "adicione", "mude", "arquivo", "erro", "teste",
    "você", "por", "favor", "olá", "corrige", "funciona", "de", "novo",
];
const ENGLISH: &[&str] = &[
    "the", "an", "to", "in", "of", "and", "is", "this", "that", "please", "fix", "add", "create",
    "run", "make", "change", "file", "error", "why", "how", "with", "you", "hello",
];

/// The language of `text`, or `fallback` when it does not tell. Only the first
/// line of prose counts: what follows is often a pasted log or code.
pub fn detect_language(text: &str, fallback: Language) -> Language {
    let mut fenced = false;
    let line = text
        .lines()
        .find(|line| {
            let fence = line.trim_start().starts_with("```");
            fenced ^= fence;
            !fence && !fenced && !line.trim().is_empty()
        })
        .unwrap_or_default()
        .to_lowercase();
    let (mut portuguese, mut english) = (0, 0);
    for word in line.split(|c: char| !c.is_alphabetic()) {
        portuguese += usize::from(PORTUGUESE.contains(&word));
        english += usize::from(ENGLISH.contains(&word));
        // English does not use these, though a name in it may.
        portuguese +=
            usize::from(word.contains(['ã', 'õ', 'ç', 'á', 'é', 'í', 'ó', 'ú', 'â', 'ê', 'ô']));
    }
    match portuguese.cmp(&english) {
        std::cmp::Ordering::Greater => Language::PtBr,
        std::cmp::Ordering::Less => Language::En,
        std::cmp::Ordering::Equal => fallback,
    }
}

/// How the project is built and tested, told by its files. Only fixed command
/// names are produced: nothing written in the project reaches the prompt.
pub fn verify_commands(root: &Path) -> Vec<String> {
    let has = |name: &str| root.join(name).is_file();
    let mut commands = Vec::new();
    if has("Cargo.toml") {
        commands.extend(["cargo build", "cargo test"].map(String::from));
    }
    if has("package.json") {
        let manager = if has("bun.lock") || has("bun.lockb") {
            "bun"
        } else if has("pnpm-lock.yaml") {
            "pnpm"
        } else if has("yarn.lock") {
            "yarn"
        } else {
            "npm"
        };
        let package: serde_json::Value = fs::read_to_string(root.join("package.json"))
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        for script in ["build", "test", "lint", "check"] {
            let real = |command: &str| !command.contains("no test specified");
            if package["scripts"][script].as_str().is_some_and(real) {
                commands.push(format!("{manager} run {script}"));
            }
        }
    }
    let uses_pytest =
        |name: &str| fs::read_to_string(root.join(name)).is_ok_and(|text| text.contains("pytest"));
    if has("pytest.ini") || uses_pytest("pyproject.toml") || uses_pytest("setup.py") {
        commands.push("pytest".into());
    }
    if has("go.mod") {
        commands.extend(["go build ./...", "go test ./..."].map(String::from));
    }
    commands
}

/// The system prompt for the project at `root`.
pub fn system_prompt(root: &Path, language: Language) -> String {
    let (template, none) = match language {
        Language::PtBr => (PT_BR, "nenhum detectado"),
        Language::En => (EN, "none detected"),
    };
    let os = match std::env::consts::OS {
        "macos" => "macOS",
        "windows" => "Windows",
        "linux" => "Linux",
        other => other,
    };
    // The same choice `run_command` makes.
    let shell = if cfg!(windows) { "PowerShell" } else { "sh" };
    // A folder's name is not ours: keep it on its line and out of the template.
    let name: String = root
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .chars()
        .map(|c| {
            if c.is_control() || c == '{' || c == '}' {
                ' '
            } else {
                c
            }
        })
        .take(80)
        .collect();
    let commands = verify_commands(root);
    let verify = if commands.is_empty() {
        none.to_owned()
    } else {
        commands.join(" / ")
    };
    template
        .trim_end()
        .replace("{os}", os)
        .replace("{shell}", shell)
        .replace("{verify}", &verify)
        .replace("{name}", &name)
}
