//! `config.toml` of the user and of the project, `YAI_*` and flags
//! (`docs/plano/12-cli.md` §7).

use std::fs;
use std::io::{self, ErrorKind, Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use yai_runtime::profiles::Tiers;

use serde::Deserialize;
use yai_protocol::{Language, PermissionMode};

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("{}: {}", printable(.origin), printable(.reason))]
    Invalid { origin: String, reason: String },
}

/// Errors quote the files, and a project's file is not ours.
fn printable(text: &str) -> String {
    text.replace(char::is_control, "?")
}

const MAX_BYTES: u64 = 64 * 1024;

/// A link could lead to a device that never ends.
fn contents(path: &Path) -> io::Result<String> {
    if !fs::metadata(path)?.is_file() {
        return Err(io::Error::other("not a regular file"));
    }
    let mut text = String::new();
    fs::File::open(path)?
        .take(MAX_BYTES + 1)
        .read_to_string(&mut text)?;
    if text.len() as u64 > MAX_BYTES {
        return Err(io::Error::other("the file is too large"));
    }
    Ok(text)
}

/// What the sources set; `None` leaves the program's default.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Config {
    pub model: Option<String>,
    pub profile: Option<String>,
    pub language: Option<Language>,
    pub permission_mode: Option<PermissionMode>,
    pub suggestions: Suggestions,
    /// `[tiers]`: which model does each kind of work.
    pub tiers: Tiers,
    /// `[app] keep_server`: the app leaves its server running when it closes.
    /// Only the user's file can say so.
    pub keep_server: bool,
    /// `[app] onboarded`: the app's first-run guide was finished or skipped.
    /// Only the user's file can say so.
    pub onboarded: bool,
}

/// `[ui.suggestions]` of `15-interacao-guiada.md` §2.4.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Suggestions {
    pub enabled: Option<bool>,
    /// Enter on an empty box sends the suggestion; only the user's file can.
    pub tab_enter: bool,
    pub max_tokens: Option<u32>,
}

#[derive(Default, Deserialize)]
struct Ui {
    #[serde(default)]
    suggestions: UiSuggestions,
}

#[derive(Default, Deserialize)]
struct UiSuggestions {
    enabled: Option<bool>,
    accept: Option<String>,
    max_tokens: Option<u32>,
}

#[derive(Default, Deserialize)]
struct App {
    #[serde(default)]
    keep_server: bool,
    #[serde(default)]
    onboarded: bool,
}

#[derive(Default, Deserialize)]
struct File {
    #[serde(default)]
    app: App,
    model: Option<String>,
    profile: Option<String>,
    language: Option<String>,
    permission_mode: Option<String>,
    #[serde(default)]
    ui: Ui,
    #[serde(default)]
    tiers: Tiers,
}

pub fn parse_language(text: &str) -> Option<Language> {
    match text {
        "pt-BR" | "pt" => Some(Language::PtBr),
        "en" => Some(Language::En),
        _ => None,
    }
}

/// Accepts the names of `12-cli.md` (`acceptEdits`) and of the protocol.
pub fn parse_mode(text: &str) -> Option<PermissionMode> {
    Some(match text {
        "plan" => PermissionMode::Plan,
        "manual" | "default" => PermissionMode::Manual,
        "acceptEdits" | "accept_edits" => PermissionMode::AcceptEdits,
        "auto" => PermissionMode::Auto,
        "dontAsk" | "dont_ask" => PermissionMode::DontAsk,
        "fullAccess" | "full_access" | "bypassPermissions" => PermissionMode::FullAccess,
        _ => return None,
    })
}

/// Higher lets the agent do less by itself.
fn strictness(mode: PermissionMode) -> u8 {
    match mode {
        PermissionMode::Plan | PermissionMode::DontAsk => 2,
        PermissionMode::Manual => 1,
        _ => 0,
    }
}

fn values(origin: &str, file: File) -> Result<Config, ConfigError> {
    let invalid = |what: &str, value: &str| ConfigError::Invalid {
        origin: origin.to_owned(),
        reason: format!("unknown {what} `{value}`"),
    };
    Ok(Config {
        language: file
            .language
            .map(|v| parse_language(&v).ok_or_else(|| invalid("language", &v)))
            .transpose()?,
        permission_mode: file
            .permission_mode
            .map(|v| parse_mode(&v).ok_or_else(|| invalid("permission mode", &v)))
            .transpose()?,
        model: file.model,
        profile: file.profile,
        tiers: file.tiers,
        keep_server: file.app.keep_server,
        onboarded: file.app.onboarded,
        suggestions: Suggestions {
            enabled: file.ui.suggestions.enabled,
            tab_enter: match file.ui.suggestions.accept.as_deref() {
                None | Some("tab") => false,
                Some("tab_enter") => true,
                Some(other) => return Err(invalid("suggestions.accept", other)),
            },
            max_tokens: file.ui.suggestions.max_tokens,
        },
    })
}

fn read(path: &Path) -> Result<Config, ConfigError> {
    let origin = path.display().to_string();
    let invalid = |reason: String| ConfigError::Invalid {
        origin: origin.clone(),
        reason,
    };
    let text = match contents(path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Config::default()),
        Err(error) => return Err(invalid(error.to_string())),
    };
    // Only the message: the full error quotes the file.
    let file = toml::from_str(&text).map_err(|e| invalid(e.message().to_owned()))?;
    values(&origin, file)
}

/// The model chosen last, for the next start: only the user's file says it.
pub fn remember_model(home: &Path, id: &str) -> Result<(), ConfigError> {
    set(None, &home.join("config.toml"), "model", id, false)
}

/// What [`remember_model`] kept, while that model is still installed.
pub fn remembered_model(home: &Path) -> Option<String> {
    let kept = read(&home.join("config.toml")).ok()?.model?;
    crate::has_model(home, Some(&kept)).then_some(kept)
}

/// Remembers that the app's first-run guide is over, keeping the rest of the file.
pub fn complete_onboarding(home: &Path) -> Result<(), ConfigError> {
    let path = home.join("config.toml");
    let invalid = |reason: String| ConfigError::Invalid {
        origin: path.display().to_string(),
        reason,
    };
    let _writing = writing();
    let target = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
    let text = match contents(&target) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => String::new(),
        Err(error) => return Err(invalid(error.to_string())),
    };
    let mut document: toml_edit::DocumentMut = text
        .parse()
        .map_err(|e: toml_edit::TomlError| invalid(e.message().to_owned()))?;
    document
        .entry("app")
        .or_insert_with(toml_edit::table)
        .as_table_like_mut()
        .ok_or_else(|| invalid("`app` is not a table".into()))?
        .insert("onboarded", toml_edit::value(true));
    replace(&target, &document.to_string()).map_err(|e| invalid(e.to_string()))
}

/// What `config.toml` accepts.
pub const KEYS: [&str; 4] = ["model", "profile", "language", "permission_mode"];

/// Sets one key in the file at `path`, keeping the rest as written. `user` is
/// Yai's folder: the project's file may only make the mode stricter than it.
pub fn set(
    user: Option<&Path>,
    path: &Path,
    key: &str,
    value: &str,
    project: bool,
) -> Result<(), ConfigError> {
    let invalid = |reason: String| ConfigError::Invalid {
        origin: path.display().to_string(),
        reason,
    };
    let mut file = File::default();
    match key {
        "language" => file.language = Some(value.into()),
        "permission_mode" => file.permission_mode = Some(value.into()),
        "model" | "profile" if !value.trim().is_empty() => {}
        _ => return Err(invalid(format!("unknown key or empty value: `{key}`"))),
    }
    let checked = values(&path.display().to_string(), file)?;
    if project && let Some(mode) = checked.permission_mode {
        let inherited = match user {
            Some(home) => read(&home.join("config.toml"))?.permission_mode,
            None => None,
        };
        if strictness(mode) <= strictness(inherited.unwrap_or_default()) {
            return Err(invalid(
                "a project file can only make the permission mode stricter".into(),
            ));
        }
    }
    // A link in a repository, as the file or as its folder, could point at any
    // file of the user. Their own links, to dotfiles say, are followed.
    let link = |p: &Path| fs::symlink_metadata(p).is_ok_and(|found| found.is_symlink());
    if project && (link(path) || path.parent().is_some_and(link)) {
        return Err(invalid("not written through a link".into()));
    }
    let _writing = writing();
    let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let text = match contents(&target) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => String::new(),
        Err(error) => return Err(invalid(error.to_string())),
    };
    let mut document: toml_edit::DocumentMut = text
        .parse()
        .map_err(|e: toml_edit::TomlError| invalid(e.message().to_owned()))?;
    let mut new = toml_edit::value(value);
    // A comment on the same line belongs to the key, not to the old value.
    if let (Some(old), Some(new)) = (
        document.get(key).and_then(|item| item.as_value()),
        new.as_value_mut(),
    ) {
        *new.decor_mut() = old.decor().clone();
    }
    document[key] = new;
    replace(&target, &document.to_string()).map_err(|e| invalid(e.to_string()))
}

/// One change to a settings file at a time in this program, or one writer would
/// drop what another just wrote.
fn writing() -> MutexGuard<'static, ()> {
    static FILES: Mutex<()> = Mutex::new(());
    FILES.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whole or not at all: written beside the file, then put in its place.
fn replace(path: &Path, text: &str) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let next = NEXT.fetch_add(1, Ordering::Relaxed);
    let temporary = path.with_extension(format!("toml.{}.{next}", std::process::id()));
    // Failing here leaves alone a file that is not ours.
    let created = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)?;
    let written = Ok(created)
        .and_then(|mut file: fs::File| {
            file.write_all(text.as_bytes())?;
            if let Ok(old) = fs::metadata(path) {
                file.set_permissions(old.permissions())?;
            }
            file.sync_all()
        })
        .and_then(|()| fs::rename(&temporary, path));
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    written
}

impl Config {
    /// `self` where it says something, `below` elsewhere.
    fn over(self, below: Self) -> Self {
        Self {
            model: self.model.or(below.model),
            profile: self.profile.or(below.profile),
            tiers: self.tiers.over(below.tiers),
            keep_server: self.keep_server || below.keep_server,
            onboarded: self.onboarded || below.onboarded,
            language: self.language.or(below.language),
            permission_mode: self.permission_mode.or(below.permission_mode),
            suggestions: Suggestions {
                enabled: self.suggestions.enabled.or(below.suggestions.enabled),
                tab_enter: self.suggestions.tab_enter || below.suggestions.tab_enter,
                max_tokens: self.suggestions.max_tokens.or(below.suggestions.max_tokens),
            },
        }
    }

    /// Flags over `YAI_*` over the project's file over the user's. The project
    /// comes from a repository, so it can only make the mode stricter.
    pub fn load(
        home: Option<&Path>,
        project: &Path,
        env: impl Fn(&str) -> Option<String>,
        flags: Self,
    ) -> Result<Self, ConfigError> {
        let user = match home {
            Some(home) => read(&home.join("config.toml"))?,
            None => Self::default(),
        };
        let mut shared = read(&project.join(".yai").join("config.toml"))?;
        let inherited = user.permission_mode.unwrap_or_default();
        shared.permission_mode = shared
            .permission_mode
            .filter(|&mode| strictness(mode) > strictness(inherited));
        // Nor leave processes behind.
        shared.keep_server = false;
        shared.onboarded = false;
        // Nor may it change what a key press sends, or spend what was not asked.
        shared.suggestions.tab_enter = false;
        shared.suggestions.enabled = shared.suggestions.enabled.filter(|on| !on);
        shared.suggestions.max_tokens = None;

        let set = |name: &str| env(name).filter(|value| !value.is_empty());
        let mut environment = Self {
            model: set("YAI_MODEL"),
            profile: set("YAI_PROFILE"),
            ..Self::default()
        };
        environment.suggestions.enabled = set("YAI_SUGGESTIONS").map(|value| value != "0");
        for (name, value) in [
            ("YAI_LANG", set("YAI_LANG")),
            ("YAI_PERMISSION_MODE", set("YAI_PERMISSION_MODE")),
        ] {
            let Some(value) = value else { continue };
            let file = if name == "YAI_LANG" {
                File {
                    language: Some(value),
                    ..File::default()
                }
            } else {
                File {
                    permission_mode: Some(value),
                    ..File::default()
                }
            };
            environment = values(name, file)?.over(environment);
        }
        Ok(flags.over(environment).over(shared).over(user))
    }
}
