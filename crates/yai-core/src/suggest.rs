//! The next prompt, guessed after a turn (`docs/plano/15-interacao-guiada.md`
//! §2). It is only text for the input box: nothing here runs or is sent.

use std::time::Duration;

use futures_util::StreamExt;
use yai_inference::{ChatChunk, ChatRequest};
use yai_protocol::{Language, Message, Role, SessionId};

use crate::agent::Snapshot;
use crate::{Core, CoreError, message};

const MAX_CHARS: usize = 120;
/// ⚠ To be calibrated: a slow machine shows nothing rather than a late guess.
const TIMEOUT: Duration = Duration::from_millis(1500);

const PT: &str = include_str!("../../../resources/prompts/suggest.pt-BR.md");
const EN: &str = include_str!("../../../resources/prompts/suggest.en.md");

/// Commands nobody should be one key away from asking for.
const DESTRUCTIVE: [&str; 11] = [
    "--force",
    "push -f",
    "drop ",
    "reset --hard",
    "checkout -- ",
    "checkout .",
    "git clean",
    "mkfs",
    "sudo ",
    "del /",
    "format c:",
];
/// Matched as whole words: `confirm` is not `rm`.
const DESTRUCTIVE_WORDS: [&str; 3] = ["rm", "rmdir", "remove-item"];

/// What of the model's answer can be offered, if anything.
fn usable(answer: &str, last_prompt: &str) -> Option<String> {
    let line = answer.trim().lines().next()?.trim();
    let line = line.trim_matches(|c| matches!(c, '"' | '\'' | '`' | '“' | '”'));
    let line = line.trim();
    let lower = line.to_lowercase();
    // What cannot be seen, or would turn the box into a command of its own.
    let hidden = |c: char| {
        c.is_control()
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
    };
    let refused = line.is_empty()
        || line.chars().count() > MAX_CHARS
        || line.chars().any(hidden)
        || line.starts_with(['!', '/', '#'])
        || lower.starts_with("nenhuma")
        || lower.starts_with("none")
        || lower == last_prompt.trim().to_lowercase()
        || DESTRUCTIVE
            .iter()
            .any(|bad| format!("{lower} ").contains(bad))
        || lower
            .split(|c: char| c.is_whitespace() || matches!(c, '`' | ';' | '&' | '|'))
            .any(|word| DESTRUCTIVE_WORDS.contains(&word));
    (!refused).then(|| line.to_owned())
}

/// Whether the turn ended in a way that invites a next request.
fn finished(history: &[Message]) -> bool {
    let Some(last) = history.last() else {
        return false;
    };
    let asks = last.content.trim_end().ends_with('?');
    last.role == Role::Assistant && last.tool_calls.is_empty() && !asks
}

impl Core {
    /// Asks the model for the next prompt. Dropping the future cancels it.
    /// Unless `forced`, a machine too small for it gets none.
    pub(crate) async fn suggest(
        &self,
        id: &SessionId,
        max_tokens: u32,
        forced: bool,
    ) -> Result<Option<String>, CoreError> {
        if !forced && self.model().is_some_and(|model| !model.suggestions) {
            return Ok(None);
        }
        let Some(Snapshot {
            mut messages,
            tools,
            language,
            typed,
        }) = self.snapshot(id)?
        else {
            return Ok(None);
        };
        if !finished(&messages) {
            return Ok(None);
        }
        let instruction = match language {
            Language::PtBr => PT,
            Language::En => EN,
        };
        // Same beginning as the turns, so the server's cache is reused.
        messages.push(message(Role::User, instruction.trim().to_owned()));
        let request = ChatRequest {
            messages,
            tools,
            max_tokens: Some(max_tokens),
            temperature: Some(0.2),
            no_thinking: true,
            ..ChatRequest::default()
        };
        let answer = async {
            let mut stream = self.inner.backend.chat(request).await.ok()?;
            let mut text = String::new();
            while let Some(chunk) = stream.next().await {
                match chunk.ok()? {
                    ChatChunk::Token(token) => text.push_str(&token),
                    ChatChunk::ToolCall(_) => return None,
                    _ => {}
                }
            }
            Some(text)
        };
        let answer = tokio::time::timeout(TIMEOUT, answer).await;
        Ok(answer.ok().flatten().and_then(|text| usable(&text, &typed)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_short_new_and_harmless_line_is_offered() {
        let offered = |answer| usable(answer, "crie a função");
        assert_eq!(
            offered("\"Adicione testes\"\nporque sim").as_deref(),
            Some("Adicione testes")
        );
        for refused in [
            "",
            "NENHUMA",
            "None.",
            "Crie a função",
            "rode rm -rf target",
            "git push --force",
            "git push -f",
            "git checkout -- .",
            "Remove-Item tudo",
            "!ls",
            "/clear",
            "rode \u{202e}isso",
            &"a".repeat(121),
        ] {
            assert_eq!(offered(refused), None, "{refused}");
        }
    }

    #[test]
    fn a_turn_that_ends_asking_or_without_an_answer_gets_none() {
        let user = message(Role::User, "oi".into());
        let answer = |text: &str| message(Role::Assistant, text.into());
        assert!(finished(&[user.clone(), answer("Feito.")]));
        assert!(!finished(&[user.clone(), answer("Qual deles?")]));
        assert!(!finished(&[user]));
        assert!(usable("confirme o formulário", "").is_some());
    }
}

#[cfg(test)]
mod session_tests {
    use std::sync::Arc;

    use yai_inference::{FakeBackend, FinishReason};
    use yai_protocol::{Event, SessionOpts, Usage, UserInput};

    use super::*;
    use crate::{CoreClient, InProcess};

    fn says(text: &str) -> Vec<ChatChunk> {
        vec![
            ChatChunk::Token(text.into()),
            ChatChunk::Done {
                finish: FinishReason::Stop,
                usage: Usage::default(),
            },
        ]
    }

    #[tokio::test]
    async fn the_guess_reuses_the_turn_and_leaves_the_session_alone() {
        let backend = Arc::new(FakeBackend::new(vec![
            says("Feito."),
            says("Adicione testes"),
            says("ok"),
        ]));
        let core = Core::new(backend.clone());
        let root = std::env::temp_dir().join(format!("yai-suggest-{}", std::process::id()));
        std::fs::create_dir_all(&root).expect("dir");
        let core = core.with_home(root.join("home"));
        let client = InProcess(core.clone());
        let opts: SessionOpts = serde_json::from_value(serde_json::json!({
            "workspace": root, "mode": "manual", "language": "pt-BR",
            "on_question": "skip", "allow": [], "deny": []
        }))
        .expect("opts");
        let id = client.start_session(opts).await.expect("session");
        let mut events = client.events(id.clone());
        let input = UserInput {
            text: "crie a função".into(),
        };
        client.send(id.clone(), input).await.expect("send");
        while let Some(event) = events.next().await {
            if matches!(event, Event::Result { .. }) {
                break;
            }
        }
        let guess = core.suggest(&id, 24, false).await.expect("guess");
        assert_eq!(guess.as_deref(), Some("Adicione testes"));
        let requests = backend.requests();
        let (turn, asked) = (&requests[0], &requests[1]);
        assert_eq!(asked.tools, turn.tools);
        assert_eq!(asked.messages[..turn.messages.len()], turn.messages[..]);
        assert_eq!((asked.max_tokens, asked.no_thinking), (Some(24), true));
        let kept = core.inner.sessions().open[&id].history.len();
        assert_eq!(kept, turn.messages.len() + 1);
        let _ = std::fs::remove_dir_all(root);
    }
}
