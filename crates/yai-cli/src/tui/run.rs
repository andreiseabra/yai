//! The terminal side of the TUI: raw mode, keys and the agent's events.

use std::io::{self, stdout};

use crossterm::event::{
    DisableBracketedPaste, EnableBracketedPaste, Event as TermEvent, EventStream, KeyEventKind,
    KeyboardEnhancementFlags, PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
};
use crossterm::{execute, terminal};
use futures_util::{FutureExt, StreamExt};
use ratatui::backend::CrosstermBackend;
use ratatui::{Terminal, TerminalOptions, Viewport};
use terminal_colorsaurus::{QueryOptions, ThemeMode, theme_mode};
use yai_core::{CoreClient, CoreError};
use yai_protocol::{Decision, Language, SessionOpts, UserInput};

use super::app::{Action, App};
use super::theme::{self, Level};
use super::view::{HEIGHT, draw, flush};

/// Gives the terminal back however the program leaves, a panic included.
struct Raw {
    enhanced: bool,
}

impl Raw {
    fn enter() -> io::Result<Self> {
        terminal::enable_raw_mode()?;
        let mut raw = Self { enhanced: false };
        execute!(stdout(), EnableBracketedPaste)?;
        // Without it most terminals send Shift+Enter as Enter.
        if matches!(terminal::supports_keyboard_enhancement(), Ok(true)) {
            execute!(
                stdout(),
                PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES)
            )?;
            raw.enhanced = true;
        }
        Ok(raw)
    }
}

impl Drop for Raw {
    fn drop(&mut self) {
        // Nothing left to do if the terminal is already gone.
        // Apart: popping always fails on the Windows console.
        if self.enhanced {
            let _ = execute!(stdout(), PopKeyboardEnhancementFlags);
        }
        let _ = execute!(stdout(), DisableBracketedPaste);
        let _ = terminal::disable_raw_mode();
    }
}

/// Told to the model when a call would need the card of task 02.5.
pub(crate) const NO_CARD: &str = "the user cannot approve calls yet; do not try this call again";

async fn terminated() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        if let Ok(mut terminate) = signal(SignalKind::terminate()) {
            terminate.recv().await;
            return;
        }
    }
    std::future::pending().await
}

pub async fn run(
    client: &dyn CoreClient,
    language: Language,
    first: Option<String>,
    opts: SessionOpts,
) -> io::Result<()> {
    let other = |e: CoreError| io::Error::other(e.to_string());
    let mode = opts.mode;
    let id = client.start_session(opts).await.map_err(other)?;
    let mut events = client.events(id.clone());
    // Asked before raw mode and the key reader, which would eat the answer.
    let level = Level::detect(|name| std::env::var(name).ok());
    // The library's own deadline: a late answer would be typed into the input.
    // Unanswered means dark, the usual terminal.
    let light =
        level != Level::None && matches!(theme_mode(QueryOptions::default()), Ok(ThemeMode::Light));
    theme::choose(level, light);
    let _raw = Raw::enter()?;
    let mut terminal = Terminal::with_options(
        CrosstermBackend::new(stdout()),
        TerminalOptions {
            viewport: Viewport::Inline(HEIGHT),
        },
    )?;
    let mut keys = EventStream::new();
    let mut app = App::new(language);
    app.set_mode(mode);
    let mut action = first.map_or(Action::None, |text| app.submit(text));
    // Killing the program must not leave the terminal in raw mode.
    let mut ended = std::pin::pin!(terminated());
    let outcome: io::Result<()> = async {
        loop {
            match std::mem::replace(&mut action, Action::None) {
                Action::Quit => break,
                Action::Send(text) => client
                    .send(id.clone(), UserInput { text })
                    .await
                    .map_err(other)?,
                Action::Interrupt => client.interrupt(id.clone()).await.map_err(other)?,
                Action::Refuse(approval) => {
                    let decision = Decision::Deny {
                        instruction: Some(NO_CARD.into()),
                    };
                    // Gone if an interrupt got there first.
                    match client
                        .respond_approval(id.clone(), approval, decision)
                        .await
                    {
                        Ok(()) | Err(CoreError::NoSuchApproval) => {}
                        Err(error) => return Err(other(error)),
                    }
                }
                Action::None => {}
            }
            flush(&mut terminal, &mut app)?;
            terminal.draw(|frame| draw(frame, &app))?;
            tokio::select! {
                key = keys.next() => match key {
                    Some(Ok(TermEvent::Key(key))) if key.kind != KeyEventKind::Release => {
                        let mut next = Some(key);
                        while let Some(key) = next.take() {
                            // The Windows console does not mark pastes: an Enter with
                            // more input already waiting is one of them.
                            let waiting = if cfg!(windows) {
                                keys.next().now_or_never().flatten()
                            } else {
                                None
                            };
                            match waiting {
                                Some(Ok(TermEvent::Key(after))) => {
                                    if after.kind == KeyEventKind::Release {
                                        next = Some(key);
                                    } else {
                                        action = app.pasted_key(key);
                                        next = Some(after);
                                    }
                                }
                                _ => action = app.key(key),
                            }
                        }
                    }
                    Some(Ok(TermEvent::Paste(text))) => app.paste(&text),
                    Some(Ok(_)) => {}
                    Some(Err(error)) => return Err(error),
                    None => break,
                },
                event = events.next() => {
                    let Some(event) = event else { break };
                    action = app.event(event);
                    // Many tokens arrive between two frames: draw once for all.
                    while action == Action::None
                        && let Some(Some(event)) = events.next().now_or_never()
                    {
                        action = app.event(event);
                    }
                },
                () = &mut ended => break,
            }
        }
        Ok(())
    }
    .await;
    app.close();
    flush(&mut terminal, &mut app)?;
    terminal.clear()?;
    outcome
}
