//! `--plain`: linear text, for screen readers, logs and dumb terminals.

use std::io::{self, BufRead, Write};

use futures_util::StreamExt;
use yai_core::{CoreClient, CoreError};
use yai_protocol::{Decision, Event, Language, SessionOpts, UserInput};

use super::app::warning;
use super::commands::{self, Command};
use super::markdown::printable;
use super::tools;

/// Told to the model: linear text has no card to answer.
const NO_CARD: &str = "the user cannot approve calls here; do not try this call again";

/// One turn per input line, until `/sair`, `/exit` or the end of the input.
pub async fn run(
    client: &dyn CoreClient,
    language: Language,
    first: Option<String>,
    opts: SessionOpts,
    input: impl BufRead,
    // Whether a person is typing the lines: only then are `!`, `#` and `/`
    // more than text. Piped text must not run commands.
    typed_by_hand: bool,
    out: &mut dyn Write,
) -> io::Result<()> {
    let other = |e: CoreError| io::Error::other(e.to_string());
    if let Some(warning) = warning(opts.mode, language) {
        writeln!(out, "{warning}")?;
    }
    let id = client.start_session(opts).await.map_err(other)?;
    let mut events = client.events(id.clone());
    let mut failed = false;
    for line in first.map(Ok).into_iter().chain(input.lines()) {
        let text = line?;
        let typed = text.trim();
        if typed.is_empty() {
            continue;
        }
        if matches!(typed, "/sair" | "/exit") {
            break;
        }
        if let Some((command, _)) = commands::parse(typed).filter(|_| typed_by_hand) {
            match command {
                Some(Command::Exit) => break,
                Some(Command::Help) => writeln!(out, "{}", commands::help(language))?,
                _ => writeln!(
                    out,
                    "{}",
                    match language {
                        Language::PtBr => "Comando indisponível no modo --plain.",
                        Language::En => "Command not available with --plain.",
                    }
                )?,
            }
            continue;
        }
        if let Some(command) = typed.strip_prefix('!').filter(|_| typed_by_hand) {
            match client.shell(id.clone(), command.trim().to_owned()).await {
                Ok(result) => writeln!(out, "{}", printable(&result.content))?,
                Err(error) => writeln!(out, "✗ {error}")?,
            }
            continue;
        }
        if let Some(memory) = typed.strip_prefix('#').filter(|_| typed_by_hand) {
            if let Err(error) = client.remember(id.clone(), memory.trim().to_owned()).await {
                writeln!(out, "✗ {error}")?;
            }
            continue;
        }
        client
            .send(id.clone(), UserInput { text })
            .await
            .map_err(other)?;
        while let Some(event) = events.next().await {
            match event {
                Event::Token { text } => {
                    write!(out, "{}", printable(&text))?;
                    out.flush()?;
                }
                Event::ToolCall { call } => {
                    writeln!(out, "\n● {}", tools::summary(&call, language))?;
                }
                Event::ToolResult { result } => {
                    if let Some(diff) = result.diff {
                        writeln!(out, "{}", printable(&diff))?;
                    }
                    if result.is_error {
                        writeln!(out, "✗ {}", printable(&result.content))?;
                    }
                }
                Event::ApprovalNeeded { request } => {
                    let decision = Decision::Deny {
                        instruction: Some(NO_CARD.into()),
                    };
                    match client
                        .respond_approval(id.clone(), request.id, decision)
                        .await
                    {
                        Ok(()) | Err(CoreError::NoSuchApproval) => {}
                        Err(error) => return Err(other(error)),
                    }
                }
                Event::Error { message, .. } => {
                    writeln!(out, "✗ {}", printable(&message))?;
                    failed = true;
                    break;
                }
                Event::Result {
                    truncated: true, ..
                } => {
                    let note = match language {
                        Language::PtBr => "(resposta cortada no limite de tokens)",
                        Language::En => "(answer cut at the token limit)",
                    };
                    writeln!(out, "\n{note}")?;
                    break;
                }
                Event::Result { .. } | Event::Interrupted => {
                    writeln!(out)?;
                    break;
                }
                _ => {}
            }
        }
    }
    match failed {
        true => Err(io::Error::other("a turn failed")),
        false => Ok(()),
    }
}
