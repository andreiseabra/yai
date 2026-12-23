//! What the app decides without its window: what the webview is told about the
//! server (a state and a reason, never its address or token) and which pages it
//! may show. Kept here so it is tested without linking the window libraries.

use serde::Serialize;
use yai_core::{CoreError, SessionError};
use yai_protocol::{ApiError, Health, Language};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Starting,
    Loading,
    Ready,
    ModelUnavailable,
    Failed,
    Lost,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ServerStatus {
    pub state: State,
    pub lang: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// The model's name for the user, and its window in tokens.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context: Option<u32>,
}

impl ServerStatus {
    pub fn new(state: State, language: Language, detail: Option<String>) -> Self {
        let lang = match language {
            Language::PtBr => "pt-BR",
            Language::En => "en",
        };
        Self {
            state,
            lang,
            detail,
            model: None,
            context: None,
        }
    }
}

/// Why the core refused, as the webview is told: a stable code and a message.
pub fn refusal(error: CoreError) -> ApiError {
    let code = match &error {
        CoreError::UnknownSession => "unknown_session",
        CoreError::Busy => "busy",
        CoreError::Session(SessionError::InUse) => "in_use",
        CoreError::NoSuchApproval => "no_such_approval",
        CoreError::NoSuchQuestion => "no_such_question",
        CoreError::FullAccessDisabled => "full_access_disabled",
        _ => "failed",
    };
    ApiError {
        code: code.into(),
        message: error.to_string(),
    }
}

/// What a running server's answer about itself means.
pub fn of_health(health: Health) -> (State, Option<String>) {
    match health.model {
        Some(model) if model.ready => (State::Ready, None),
        _ if health.error.is_some() => (State::ModelUnavailable, health.error),
        Some(_) => (State::Loading, None),
        None if health.loading => (State::Loading, None),
        None => (State::ModelUnavailable, None),
    }
}

/// What the app's native dialogs and menu say.
pub struct Words {
    pub open_folder: &'static str,
    pub choose_skill: &'static str,
    pub unsaved: &'static str,
    pub discard: &'static str,
    pub cancel: &'static str,
    pub quit: &'static str,
}

pub fn words(language: Language) -> Words {
    match language {
        Language::PtBr => Words {
            open_folder: "Abrir pasta",
            choose_skill: "Escolher a skill para revisar",
            unsaved: "Há alterações não salvas no editor. Sair e descartá-las?",
            discard: "Descartar e sair",
            cancel: "Cancelar",
            quit: "Sair do Yai",
        },
        Language::En => Words {
            open_folder: "Open folder",
            choose_skill: "Choose the skill to review",
            unsaved: "The editor has unsaved changes. Quit and discard them?",
            discard: "Discard and quit",
            cancel: "Cancel",
            quit: "Quit Yai",
        },
    }
}

/// Whether the app's window may go to this address: its own pages only. `dev`
/// adds the development server; `windows` says the system is Windows. `port` is
/// absent when it is the scheme's own.
pub fn own_page(
    scheme: &str,
    host: Option<&str>,
    port: Option<u16>,
    dev: bool,
    windows: bool,
) -> bool {
    match (scheme, host) {
        // Windows serves the app's files over http on this name.
        ("tauri", _) => true,
        ("http" | "https", Some("tauri.localhost")) => windows && port.is_none(),
        ("http", Some("127.0.0.1")) => dev && port == Some(1420),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use yai_protocol::ModelStatus;

    fn health(model: Option<bool>, loading: bool, error: Option<&str>) -> Health {
        Health {
            version: "0".into(),
            loading,
            model: model.map(|ready| ModelStatus {
                id: "m".into(),
                name: "M".into(),
                context: 0,
                ready,
            }),
            error: error.map(str::to_owned),
        }
    }

    #[test]
    fn health_becomes_a_state() {
        assert_eq!(of_health(health(Some(true), false, None)).0, State::Ready);
        assert_eq!(of_health(health(None, true, None)).0, State::Loading);
        assert_eq!(
            of_health(health(Some(false), false, None)).0,
            State::Loading
        );
        let (state, detail) = of_health(health(None, false, Some("no model")));
        assert_eq!(state, State::ModelUnavailable);
        assert_eq!(detail.as_deref(), Some("no model"));
    }

    #[test]
    fn the_webview_gets_no_more_than_state_language_and_reason() {
        let status = ServerStatus::new(State::Starting, Language::PtBr, None);
        assert_eq!(
            serde_json::to_string(&status).expect("json"),
            r#"{"state":"starting","lang":"pt-BR"}"#
        );
    }

    #[test]
    fn the_window_goes_nowhere_else() {
        let local = Some("127.0.0.1");
        let own = Some("tauri.localhost");
        assert!(own_page("tauri", Some("localhost"), None, false, false));
        assert!(own_page("http", own, None, false, true));
        assert!(own_page("https", own, None, false, true));
        // Only Windows serves the app there, and never on another port.
        assert!(!own_page("http", own, None, false, false));
        assert!(!own_page("http", own, Some(8080), false, true));
        assert!(own_page("http", local, Some(1420), true, false));
        assert!(!own_page("http", local, Some(1420), false, false));
        assert!(!own_page("http", local, Some(8080), true, false));
        assert!(!own_page("https", Some("example.com"), None, true, true));
        assert!(!own_page("data", None, None, true, true));
        assert!(!own_page("file", None, None, true, true));
    }
}
