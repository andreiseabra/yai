//! The terminal side of the TUI: raw mode, keys and the agent's events.

use crate::signals::terminated;
use std::io::{self, stdout};
use std::time::Duration;

use crossterm::event::{
    DisableBracketedPaste, EnableBracketedPaste, Event as TermEvent, EventStream, KeyCode,
    KeyEventKind, KeyboardEnhancementFlags, PopKeyboardEnhancementFlags,
    PushKeyboardEnhancementFlags,
};
use crossterm::{execute, terminal};
use futures_util::{FutureExt, StreamExt};
use ratatui::backend::CrosstermBackend;
use ratatui::{Terminal, TerminalOptions, Viewport};
use terminal_colorsaurus::{QueryOptions, ThemeMode, theme_mode};
use yai_core::config::Suggestions;
use yai_core::{CoreClient, CoreError};
use yai_protocol::{Language, SessionOpts, UserInput};

use super::app::{Action, App};
use super::commands::Command;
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

/// What the status bar says about the model, asked again now and then.
#[derive(Default)]
pub struct Status {
    pub name: String,
    pub window: Option<u32>,
    pub ready: bool,
    pub loading: bool,
    /// Why the model could not be loaded.
    pub failed: Option<String>,
}

fn show(app: &mut App, status: Status, told: &mut bool) {
    app.set_model(&status.name, status.window);
    app.server_ready = status.ready;
    app.loading = status.loading;
    app.broken = status.failed.is_some();
    if let Some(error) = status.failed
        && !std::mem::replace(told, true)
    {
        app.note(&format!("✗ {error}"));
    }
}

pub async fn run(
    client: &dyn CoreClient,
    language: Language,
    first: Option<String>,
    opts: SessionOpts,
    model: &dyn Fn() -> Status,
    suggestions: Suggestions,
) -> io::Result<()> {
    let other = |e: CoreError| io::Error::other(e.to_string());
    let mode = opts.mode;
    // Kept to start a new conversation.
    let again = opts.clone();
    let mut id = client.start_session(opts).await.map_err(other)?;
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
    // The command the user is running, stopped by dropping it.
    let mut shell = None;
    // The summary being written by `/compactar`, cancelled by dropping it.
    let mut compacting = None;
    // The guess of the next prompt, cancelled by dropping it.
    let mut guessing = None;
    let max_tokens = suggestions.max_tokens.unwrap_or(24);
    let forced = suggestions.enabled == Some(true);
    let mut app = App::new(language);
    app.set_mode(mode);
    app.suggesting = suggestions.enabled != Some(false);
    app.tab_enter = suggestions.tab_enter;
    let mut told = false;
    show(&mut app, model(), &mut told);
    // The server may restart on its own: look now and then.
    let mut ticks = tokio::time::interval(Duration::from_millis(250));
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
                Action::Stage { mode, text } => {
                    if let Some(mode) = mode {
                        client.set_mode(id.clone(), mode).await.map_err(other)?;
                    }
                    client
                        .send(id.clone(), UserInput { text })
                        .await
                        .map_err(other)?;
                }
                Action::Interrupt => match shell.take() {
                    Some(_) => app.shell_done(
                        match language {
                            Language::PtBr => "Comando interrompido.",
                            Language::En => "Command interrupted.",
                        },
                        true,
                    ),
                    None => client.interrupt(id.clone()).await.map_err(other)?,
                },
                Action::Shell(command) => shell = Some(client.shell(id.clone(), command)),
                Action::Files => match client.files(id.clone()).await {
                    Ok(files) => app.set_files(files),
                    Err(error) => app.note(&error.to_string()),
                },
                Action::Remember(text) => match client.remember(id.clone(), text).await {
                    Ok(()) => app.note(match language {
                        Language::PtBr => "Guardado em YAI.md.",
                        Language::En => "Saved to YAI.md.",
                    }),
                    Err(error) => app.note(&error.to_string()),
                },
                Action::Command(Command::Memory) => match client.memory(id.clone()).await {
                    Ok(memory) if memory.trim().is_empty() => app.note(match language {
                        Language::PtBr => "Sem memória: escreva #texto para guardar algo.",
                        Language::En => "No memory yet: type #text to add one.",
                    }),
                    Ok(memory) => app.note(&memory),
                    Err(error) => app.note(&error.to_string()),
                },
                Action::Command(Command::Agents) => match client.agents(id.clone()).await {
                    Ok(list) if list.is_empty() => app.note(match language {
                        Language::PtBr => "Nenhum agente. Crie um com `yai agents new <nome>`.",
                        Language::En => "No agents. Make one with `yai agents new <name>`.",
                    }),
                    Ok(list) => app.note(&list),
                    Err(error) => app.note(&error.to_string()),
                },
                Action::Command(Command::Mcp) => match client.mcp(id.clone()).await {
                    Ok(list) if list.is_empty() => app.note(match language {
                        Language::PtBr => "Nenhum servidor MCP. Adicione com `yai mcp add`.",
                        Language::En => "No MCP servers. Add one with `yai mcp add`.",
                    }),
                    Ok(list) => app.note(&list),
                    Err(error) => app.note(&error.to_string()),
                },
                Action::Command(Command::Clear) => {
                    let mut opts = again.clone();
                    opts.mode = app.mode;
                    id = client.start_session(opts).await.map_err(other)?;
                    events = client.events(id.clone());
                    app.cleared();
                }
                Action::Command(Command::Context) => match client.context_use(id.clone()).await {
                    Ok(used) => app.context_report(used),
                    Err(error) => app.note(&error.to_string()),
                },
                Action::Command(Command::Compact) => {
                    app.note(match language {
                        Language::PtBr => "Resumindo a conversa…",
                        Language::En => "Summarising the conversation…",
                    });
                    flush(&mut terminal, &mut app)?;
                    compacting = Some(client.compact(id.clone()));
                }
                Action::Command(_) => match client.turns(id.clone()).await {
                    Ok(turns) if !turns.is_empty() => {
                        action = Action::Rewind {
                            index: turns.len() - 1,
                            restore: true,
                        };
                        continue;
                    }
                    Ok(_) => app.note(match language {
                        Language::PtBr => "Não há o que desfazer.",
                        Language::En => "Nothing to undo.",
                    }),
                    Err(error) => app.note(&error.to_string()),
                },
                Action::Turns => match client.turns(id.clone()).await {
                    Ok(turns) => app.set_turns(turns),
                    Err(error) => app.note(&error.to_string()),
                },
                Action::Rewind { index, restore } => {
                    match client.rewind(id.clone(), index, restore).await {
                        Ok(text) => app.went_back(&text),
                        Err(error) => app.note(&error.to_string()),
                    }
                }
                Action::Decide(approval, decision) => {
                    // Gone if an interrupt got there first.
                    match client
                        .respond_approval(id.clone(), approval, decision)
                        .await
                    {
                        Ok(()) | Err(CoreError::NoSuchApproval) => {}
                        Err(error) => return Err(other(error)),
                    }
                }
                Action::Answer(question, answers) => {
                    // Gone if an interrupt got there first.
                    match client.respond_question(id.clone(), question, answers).await {
                        Ok(()) | Err(CoreError::NoSuchQuestion) => {}
                        Err(error) => app.note(&error.to_string()),
                    }
                }
                Action::Suggest => {
                    guessing = Some(client.suggest(id.clone(), max_tokens, forced));
                }
                Action::Mode(mode) => client.set_mode(id.clone(), mode).await.map_err(other)?,
                Action::None => {}
            }
            flush(&mut terminal, &mut app)?;
            terminal.draw(|frame| draw(frame, &app))?;
            app.drawn();
            tokio::select! {
                key = keys.next() => match key {
                    Some(Ok(TermEvent::Key(key))) if key.kind != KeyEventKind::Release => {
                        // Esc gives up on the summary; nothing is changed.
                        if key.code == KeyCode::Esc && compacting.take().is_some() {
                            app.note(match language {
                                Language::PtBr => "Resumo cancelado.",
                                Language::En => "Summary cancelled.",
                            });
                            continue;
                        }
                        // Typing comes first: the guess would only be in the way.
                        guessing = None;
                        let mut next = Some(key);
                        let mut burst = false;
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
                                        burst = true;
                                        next = Some(after);
                                    }
                                }
                                // The last key of a paste is part of it, except
                                // the plain Enter that would send what it left.
                                _ => {
                                    action = match burst && key.code != KeyCode::Enter {
                                        true => app.pasted_key(key),
                                        false => app.key(key),
                                    };
                                }
                            }
                        }
                    }
                    Some(Ok(TermEvent::Paste(text))) => {
                        guessing = None;
                        app.paste(&text);
                    }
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
                sizes = async {
                    match &mut compacting {
                        Some(running) => running.await,
                        None => std::future::pending().await,
                    }
                } => {
                    compacting = None;
                    match sizes {
                        Ok(sizes) => app.compacted(sizes),
                        Err(error) => app.note(&error.to_string()),
                    }
                },
                result = async {
                    match &mut shell {
                        Some(running) => running.await,
                        None => std::future::pending().await,
                    }
                } => {
                    shell = None;
                    match result {
                        Ok(result) => app.shell_done(&result.content, result.is_error),
                        Err(error) => app.shell_done(&error.to_string(), true),
                    }
                }
                guess = async {
                    match &mut guessing {
                        Some(running) => running.await,
                        None => std::future::pending().await,
                    }
                } => {
                    guessing = None;
                    // A guess that failed is just none.
                    app.suggestion(guess.ok().flatten());
                }
                () = &mut ended => break,
                _ = ticks.tick() => show(&mut app, model(), &mut told),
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
