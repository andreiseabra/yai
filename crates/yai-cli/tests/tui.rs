//! The inline TUI, driven by events and keys, drawn on ratatui's test backend.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::{Terminal, TerminalOptions, Viewport};
use serde_json::json;
use yai_cli::tui::app::{Action, App};
use yai_cli::tui::markdown::render;
use yai_cli::tui::view::{HEIGHT, draw, flush};
use yai_protocol::{
    ApprovalId, ApprovalRequest, Event, Language, PermissionMode, ToolCall, ToolCallId, ToolResult,
    Usage,
};

fn key(app: &mut App, code: KeyCode) -> Action {
    app.key(KeyEvent::new(code, KeyModifiers::NONE))
}

fn press(app: &mut App, code: KeyCode, modifiers: KeyModifiers) -> Action {
    app.key(KeyEvent::new(code, modifiers))
}

fn write(app: &mut App, text: &str) {
    for c in text.chars() {
        key(app, KeyCode::Char(c));
    }
}

fn app() -> App {
    App::new(Language::PtBr)
}

fn token(app: &mut App, text: &str) {
    app.event(Event::Token { text: text.into() });
}

fn done(app: &mut App) {
    app.event(Event::Result {
        text: String::new(),
        usage: Usage::default(),
        truncated: false,
    });
}

fn plain(buffer: &Buffer) -> String {
    let width = usize::from(buffer.area.width);
    buffer
        .content
        .chunks(width.max(1))
        .map(|row| {
            let line: String = row.iter().map(|cell| cell.symbol()).collect();
            line.trim_end().to_owned()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn terminal(width: u16) -> Terminal<TestBackend> {
    Terminal::with_options(
        TestBackend::new(width, 24),
        TerminalOptions {
            viewport: Viewport::Inline(HEIGHT),
        },
    )
    .expect("terminal")
}

/// Scrollback and screen together, as the user would scroll through them.
fn screen(terminal: &mut Terminal<TestBackend>, app: &mut App) -> String {
    flush(terminal, app).expect("flush");
    terminal.draw(|frame| draw(frame, app)).expect("draw");
    let backend = terminal.backend();
    let text = format!(
        "{}\n{}",
        plain(backend.scrollback()),
        plain(backend.buffer())
    );
    text.trim().to_owned()
}

#[test]
fn enter_sends_and_the_other_ways_break_the_line() {
    let mut app = app();
    assert_eq!(key(&mut app, KeyCode::Enter), Action::None);
    write(&mut app, "um");
    assert_eq!(
        press(&mut app, KeyCode::Enter, KeyModifiers::SHIFT),
        Action::None
    );
    write(&mut app, "dois\\");
    assert_eq!(key(&mut app, KeyCode::Enter), Action::None);
    write(&mut app, "três");
    assert_eq!(
        press(&mut app, KeyCode::Enter, KeyModifiers::ALT),
        Action::None
    );
    write(&mut app, "fim");
    assert_eq!(
        key(&mut app, KeyCode::Enter),
        Action::Send("um\ndois\ntrês\nfim".into())
    );
    assert_eq!(key(&mut app, KeyCode::Enter), Action::None);
}

#[test]
fn the_cursor_edits_in_the_middle_across_lines() {
    let mut app = app();
    app.paste("ac\r\néf");
    key(&mut app, KeyCode::Up);
    key(&mut app, KeyCode::Home);
    key(&mut app, KeyCode::Right);
    write(&mut app, "b");
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::End);
    key(&mut app, KeyCode::Backspace);
    key(&mut app, KeyCode::Left);
    key(&mut app, KeyCode::Delete);
    assert_eq!(key(&mut app, KeyCode::Enter), Action::Send("abc\n".into()));
}

#[test]
fn ctrl_c_twice_quits_and_escape_interrupts_only_a_turn() {
    let mut app = app();
    assert_eq!(key(&mut app, KeyCode::Esc), Action::None);
    write(&mut app, "oi");
    let ctrl_c = |app: &mut App| press(app, KeyCode::Char('c'), KeyModifiers::CONTROL);
    assert_eq!(ctrl_c(&mut app), Action::None);
    assert_eq!(
        key(&mut app, KeyCode::Enter),
        Action::None,
        "the input was cleared"
    );
    assert_eq!(ctrl_c(&mut app), Action::None);
    assert_eq!(ctrl_c(&mut app), Action::Quit);

    write(&mut app, "oi");
    key(&mut app, KeyCode::Enter);
    assert_eq!(key(&mut app, KeyCode::Esc), Action::Interrupt);
    write(&mut app, "outro");
    assert_eq!(
        key(&mut app, KeyCode::Enter),
        Action::None,
        "one turn at a time"
    );
    app.event(Event::Interrupted);
    assert_eq!(key(&mut app, KeyCode::Enter), Action::Send("outro".into()));
}

#[test]
fn markdown_keeps_its_shape_without_literal_colors() {
    let lines = render(
        "# Título\n\nUm **forte** e `x`.\n\n- a\n- b\n\n```rust\nfn main() {} // oi\n```\n",
        40,
    );
    let text: Vec<String> = lines.iter().map(ToString::to_string).collect();
    insta::assert_snapshot!(text.join("\n"));
    assert!(
        lines
            .iter()
            .flat_map(|l| &l.spans)
            .all(|s| s.style.fg.is_none() && s.style.bg.is_none())
    );
    let bold = lines
        .iter()
        .flat_map(|l| &l.spans)
        .find(|s| s.content == "forte")
        .expect("bold");
    assert!(
        bold.style
            .add_modifier
            .contains(ratatui::style::Modifier::BOLD)
    );
    let comment = lines
        .iter()
        .flat_map(|l| &l.spans)
        .find(|s| s.content.contains("// oi"))
        .expect("comment");
    assert!(
        comment
            .style
            .add_modifier
            .contains(ratatui::style::Modifier::DIM)
    );
}

#[test]
fn long_lines_wrap_to_the_width() {
    let lines = render(
        &format!("{} 漢字漢字漢字漢字漢字漢字\n", "palavra ".repeat(12)),
        20,
    );
    assert!(lines.len() > 3);
    assert!(lines.iter().all(|line| line.width() <= 20), "{lines:?}");
}

#[test]
fn control_characters_from_the_model_are_not_drawn() {
    let lines = render("a\u{1b}[2J\u{9b}b\tc", 40);
    let text: String = lines.iter().map(ToString::to_string).collect();
    assert!(!text.chars().any(char::is_control), "{text:?}");
}

#[test]
fn an_answer_streams_into_the_scrollback() {
    let mut app = app();
    let mut terminal = terminal(40);
    app.paste("oi");
    key(&mut app, KeyCode::Enter);
    token(&mut app, "Primeiro parágrafo.\n\nSegundo");
    insta::assert_snapshot!("streaming", screen(&mut terminal, &mut app));
    token(&mut app, " parágrafo.");
    done(&mut app);
    insta::assert_snapshot!("finished", screen(&mut terminal, &mut app));
}

#[test]
fn long_answers_stay_whole_and_the_app_holds_only_the_open_block() {
    let mut app = app();
    let mut terminal = terminal(40);
    for i in 0..20_000 {
        token(&mut app, &format!("linha {i}\n\n"));
        if i % 500 == 0 {
            flush(&mut terminal, &mut app).expect("flush");
        }
        assert!(app.pending().len() < 100);
    }
    let mut code = App::new(Language::PtBr);
    token(&mut code, "```\n");
    for i in 0..5_000 {
        token(&mut code, &format!("x{i}\n"));
        assert!(code.pending().len() < 8_000, "{}", code.pending().len());
    }
}

#[test]
fn a_narrower_terminal_still_draws() {
    let mut app = app();
    app.paste(&"texto longo ".repeat(30));
    for width in [80, 30, 8, 1] {
        screen(&mut terminal(width), &mut app);
    }
}

#[test]
fn errors_show_and_free_the_input() {
    let mut app = app();
    let mut terminal = terminal(60);
    app.paste("oi");
    key(&mut app, KeyCode::Enter);
    app.event(Event::Error {
        message: "o modelo \u{1b}caiu".into(),
    });
    let shown = screen(&mut terminal, &mut app);
    assert!(shown.contains("✗ o modelo ?caiu"), "{shown}");
    app.paste("de novo");
    assert_eq!(
        key(&mut app, KeyCode::Enter),
        Action::Send("de novo".into())
    );
}

#[tokio::test]
async fn plain_mode_prints_linear_text_and_cleans_it() {
    use std::sync::Arc;
    use yai_core::{Core, InProcess};
    use yai_inference::{ChatChunk, FakeBackend, FinishReason};

    let says = |text: &str| {
        vec![
            ChatChunk::Token(text.into()),
            ChatChunk::Done {
                finish: FinishReason::Stop,
                usage: Usage::default(),
            },
        ]
    };
    let backend = Arc::new(FakeBackend::new([says("um\u{1b}[2J"), says("dois")]));
    let client = InProcess(Core::new(backend.clone()));
    let mut out = Vec::new();
    let input = std::io::Cursor::new("\n  \nsegunda\n/sair\nignorada\n");
    yai_cli::tui::plain::run(
        &client,
        Language::PtBr,
        Some("primeira".into()),
        Default::default(),
        input,
        &mut out,
    )
    .await
    .expect("run");
    assert_eq!(String::from_utf8(out).expect("utf-8"), "um?[2J\ndois\n");
    assert_eq!(backend.requests().len(), 2);
}

/// The answer as it reaches the scrollback, fed one character at a time.
fn streamed(source: &str) -> Vec<String> {
    let mut app = app();
    let mut blocks = Vec::new();
    for c in source.chars() {
        token(&mut app, &c.to_string());
        blocks.extend(app.take_finished());
    }
    done(&mut app);
    blocks.extend(app.take_finished());
    blocks
        .into_iter()
        .map(|block| match block {
            yai_cli::tui::app::Block::Answer(text) => text,
            other => panic!("{other:?}"),
        })
        .collect()
}

fn shown(source: &str) -> String {
    render(source, 60)
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn only_a_matching_fence_closes_a_code_block() {
    let source = "````\n```\n\na\n```rust\n````\n\nfim\n";
    let blocks = streamed(source);
    assert_eq!(blocks, ["````\n```\n\na\n```rust\n````\n", "fim\n"]);
}

#[test]
fn inline_backticks_do_not_open_a_block_and_nothing_is_repeated() {
    let source = format!("```ls``` lista arquivos\n{}", "x\n".repeat(150));
    assert_eq!(
        streamed(&format!("{source}\n\nfim")).concat(),
        format!("{source}\n\nfim")
    );
}

#[test]
fn a_loose_list_keeps_its_numbers_and_its_continuations() {
    let blocks = streamed("1. a\n\n1. b\n\n   mais b\n\n1. c\n\nfim");
    assert_eq!(blocks.len(), 2, "{blocks:?}");
    assert!(shown(&blocks[0]).contains("3. c"), "{}", shown(&blocks[0]));
}

#[test]
fn links_and_tables_stay_readable() {
    assert_eq!(shown("[docs](https://x.dev/a)"), "docs (https://x.dev/a)");
    assert_eq!(shown("<https://x.dev>"), "https://x.dev");
    assert_eq!(shown("| a | b |\n|---|---|\n| 1 | 2 |\n"), "a │ b\n1 │ 2");
}

#[test]
fn alt_gr_types_and_a_pasted_enter_breaks_the_line() {
    let mut app = app();
    press(
        &mut app,
        KeyCode::Char('@'),
        KeyModifiers::CONTROL | KeyModifiers::ALT,
    );
    app.pasted_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    write(&mut app, "b");
    assert_eq!(key(&mut app, KeyCode::Enter), Action::Send("@\nb".into()));
}

#[test]
fn leaving_keeps_the_unfinished_answer() {
    let mut app = app();
    token(&mut app, "pela metade");
    app.close();
    assert_eq!(app.take_finished().len(), 1);
}

#[test]
fn colours_follow_the_terminal_and_come_from_the_tokens() {
    use ratatui::style::Color;
    use yai_cli::tui::palette::DARK;
    use yai_cli::tui::theme::{Level, color};

    let level = |vars: &[(&str, &str)]| {
        Level::detect(|name| {
            vars.iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| (*v).to_owned())
        })
    };
    assert_eq!(level(&[("COLORTERM", "truecolor")]), Level::TrueColor);
    assert_eq!(level(&[("TERM", "xterm-256color")]), Level::Indexed);
    assert_eq!(level(&[("TERM", "xterm")]), Level::Ansi);
    assert_eq!(
        level(&[("NO_COLOR", "1"), ("COLORTERM", "truecolor")]),
        Level::None
    );
    assert_eq!(level(&[("NO_COLOR", ""), ("TERM", "xterm")]), Level::Ansi);
    assert_eq!(level(&[("TERM", "dumb")]), Level::None);

    let shade = DARK.accent_text;
    let (r, g, b) = shade.rgb;
    assert_eq!(color(Level::TrueColor, shade), Some(Color::Rgb(r, g, b)));
    assert_eq!(
        color(Level::Indexed, shade),
        Some(Color::Indexed(shade.x256))
    );
    assert_eq!(color(Level::Ansi, shade), Some(Color::Indexed(shade.ansi)));
    assert_eq!(color(Level::None, shade), None);
}

fn call(app: &mut App, id: &str, name: &str, arguments: serde_json::Value) -> Action {
    app.event(Event::ToolCall {
        call: ToolCall {
            id: ToolCallId(id.into()),
            name: name.into(),
            arguments,
        },
    })
}

fn result(app: &mut App, id: &str, content: &str, is_error: bool, diff: Option<&str>) {
    app.event(Event::ToolResult {
        result: ToolResult {
            call_id: ToolCallId(id.into()),
            content: content.into(),
            is_error,
            diff: diff.map(Into::into),
        },
    });
}

#[test]
fn tool_calls_are_one_line_and_edits_show_the_diff() {
    let mut app = app();
    let mut terminal = terminal(60);
    token(&mut app, "Vou ler.");
    call(
        &mut app,
        "1",
        "read_file",
        json!({"path": "src/main.rs", "offset": 1, "limit": 120}),
    );
    result(&mut app, "1", "1: segredo do arquivo", false, None);
    call(
        &mut app,
        "2",
        "edit_file",
        json!({"path": "a.rs", "old_string": "x", "new_string": "y"}),
    );
    result(
        &mut app,
        "2",
        "Edited a.rs",
        false,
        Some("@@ -1 +1 @@\n-x\u{1b}\n+y\n"),
    );
    call(
        &mut app,
        "3",
        "run_command",
        json!({"cmd": "cargo test\nrm -rf /"}),
    );
    result(&mut app, "3", "boom\ndetalhe", true, None);
    done(&mut app);
    let shown = screen(&mut terminal, &mut app);
    insta::assert_snapshot!("tools", shown);
    assert!(!shown.contains("segredo"));
}

#[test]
fn ctrl_r_writes_the_history_with_everything_open() {
    let mut app = app();
    let mut terminal = terminal(60);
    app.paste("leia");
    key(&mut app, KeyCode::Enter);
    app.event(Event::Reasoning {
        text: "preciso ler".into(),
    });
    call(&mut app, "1", "read_file", json!({"path": "a"}));
    result(&mut app, "1", "1: conteúdo", false, None);
    token(&mut app, "pronto");
    done(&mut app);
    let before = screen(&mut terminal, &mut app);
    assert!(before.contains("pensou por 0 s"), "{before}");
    assert!(!before.contains("preciso ler") && !before.contains("conteúdo"));
    press(&mut app, KeyCode::Char('r'), KeyModifiers::CONTROL);
    let after = screen(&mut terminal, &mut app);
    assert!(
        after.contains("preciso ler") && after.contains("1: conteúdo"),
        "{after}"
    );
    assert!(after.matches("pronto").count() == 2, "{after}");
}

#[test]
fn the_task_list_stays_above_the_input_while_work_remains() {
    let mut app = app();
    let mut terminal = terminal(60);
    let todo = |status: &str| {
        json!({"items": [
            {"content": "Ler", "status": "completed"},
            {"content": "Mudar", "status": status},
        ]})
    };
    call(&mut app, "1", "todo_write", todo("in_progress"));
    result(&mut app, "1", "ok", false, None);
    let shown = screen(&mut terminal, &mut app);
    insta::assert_snapshot!("tasks", shown);
    call(&mut app, "2", "todo_write", todo("completed"));
    result(&mut app, "2", "ok", false, None);
    terminal.draw(|frame| draw(frame, &app)).expect("draw");
    assert!(!plain(terminal.backend().buffer()).contains("Mudar"));
}

#[test]
fn an_approval_is_refused_until_the_card_exists() {
    let mut app = app();
    let id = ApprovalId("7".into());
    let action = app.event(Event::ApprovalNeeded {
        request: ApprovalRequest {
            id: id.clone(),
            call: ToolCall {
                id: ToolCallId("1".into()),
                name: "write_file".into(),
                arguments: json!({"path": "a"}),
            },
            summary: "Escrever a".into(),
            allow_always_pattern: None,
        },
    });
    assert_eq!(action, Action::Refuse(id));
}

#[test]
fn a_mode_that_skips_approvals_is_always_on_screen() {
    let mut app = app();
    let mut terminal = terminal(60);
    app.set_mode(PermissionMode::FullAccess);
    assert!(screen(&mut terminal, &mut app).contains("ACESSO TOTAL"));
    app.paste("oi");
    key(&mut app, KeyCode::Enter);
    assert!(screen(&mut terminal, &mut app).contains("ACESSO TOTAL"));
}

#[test]
fn a_refused_command_is_shown_as_written() {
    let mut app = app();
    let mut terminal = terminal(60);
    app.event(Event::PermissionDenied {
        call: ToolCall {
            id: ToolCallId("1".into()),
            name: "run_command".into(),
            arguments: json!({"cmd": "rm *a* _b_"}),
        },
    });
    let shown = screen(&mut terminal, &mut app);
    assert!(shown.contains("rm *a* _b_"), "{shown}");
}
