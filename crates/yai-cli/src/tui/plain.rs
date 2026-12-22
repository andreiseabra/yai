//! `--plain`: linear text, for screen readers, logs and dumb terminals.

use std::io::{self, BufRead, Write};

use futures_util::StreamExt;
use yai_core::{CoreClient, CoreError};
use yai_protocol::{Event, Language, SessionOpts, UserInput};

use super::markdown::printable;

/// One turn per input line, until `/sair`, `/exit` or the end of the input.
pub async fn run(
    client: &dyn CoreClient,
    language: Language,
    first: Option<String>,
    input: impl BufRead,
    out: &mut dyn Write,
) -> io::Result<()> {
    let other = |e: CoreError| io::Error::other(e.to_string());
    let id = client
        .start_session(SessionOpts {
            language,
            ..SessionOpts::default()
        })
        .await
        .map_err(other)?;
    let mut events = client.events(id.clone());
    let mut failed = false;
    for line in first.map(Ok).into_iter().chain(input.lines()) {
        let text = line?;
        match text.trim() {
            "" => continue,
            "/sair" | "/exit" => break,
            _ => {}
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
                Event::Error { message } => {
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
