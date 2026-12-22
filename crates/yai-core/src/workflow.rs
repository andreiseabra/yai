//! The four ways of working (`docs/plano/04-agente.md` §5): each is a request
//! worded for the stage and, for some, a permission mode.

use yai_protocol::{Language, PermissionMode};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Explore,
    Plan,
    Implement,
    Review,
}

macro_rules! texts {
    ($name:literal) => {
        (
            include_str!(concat!("../../../resources/prompts/", $name, ".pt-BR.md")),
            include_str!(concat!("../../../resources/prompts/", $name, ".en.md")),
        )
    };
}

/// The message to send and the mode to change to first, from the one in use.
pub fn start(
    stage: Stage,
    request: &str,
    language: Language,
    mode: PermissionMode,
) -> (Option<PermissionMode>, String) {
    let (portuguese, english) = match stage {
        Stage::Explore => texts!("explore"),
        Stage::Plan => texts!("plan"),
        Stage::Implement => texts!("implement"),
        Stage::Review => texts!("review"),
    };
    let pt = language == Language::PtBr;
    let text = if pt { portuguese } else { english }.trim();
    let request = request.trim();
    let unnamed = match (stage, pt) {
        (Stage::Implement, true) => {
            "o plano escrito nesta conversa (se não houver um, pergunte qual)"
        }
        (Stage::Implement, false) => {
            "the plan written in this conversation (if there is none, ask which)"
        }
        (_, true) => "o que mudou nesta conversa",
        (_, false) => "what changed in this conversation",
    };
    let request = if request.is_empty() { unnamed } else { request };
    let next = match stage {
        // It never asks: leaving it would be loosening.
        _ if mode == PermissionMode::DontAsk => None,
        Stage::Explore | Stage::Plan => Some(PermissionMode::Plan),
        // Approving a plan never loosens more than leaving Plan.
        Stage::Implement if mode == PermissionMode::Plan => Some(PermissionMode::Manual),
        Stage::Implement | Stage::Review => None,
    };
    let text = text
        .replace("{plan}", request)
        .replace("{request}", request);
    (next, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_stage_words_the_request_and_picks_the_mode() {
        let manual = PermissionMode::Manual;
        let (mode, text) = start(Stage::Plan, "login", Language::PtBr, manual);
        assert_eq!(mode, Some(PermissionMode::Plan));
        assert!(text.contains("Tarefa: login") && text.contains("docs/plans/"));
        let plan = PermissionMode::Plan;
        let (mode, text) = start(Stage::Implement, "", Language::En, plan);
        assert_eq!(mode, Some(manual));
        assert!(text.contains("Read the plan written in this conversation"));
        let quiet = PermissionMode::DontAsk;
        assert_eq!(start(Stage::Plan, "x", Language::En, quiet).0, None);
        let edits = PermissionMode::AcceptEdits;
        assert_eq!(start(Stage::Implement, "", Language::En, edits).0, None);
        let (mode, text) = start(Stage::Review, "", Language::PtBr, edits);
        assert_eq!(mode, None);
        assert!(text.contains("`revisor`") && !text.contains('{'));
    }
}
