//! The inline TUI, driven by events and keys, drawn on ratatui's test backend.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::{Terminal, TerminalOptions, Viewport};
use serde_json::json;
use yai_cli::tui::app::{Action, App};
use yai_cli::tui::commands::Command;
use yai_cli::tui::markdown::render;
use yai_cli::tui::view::{HEIGHT, draw, flush};
use yai_core::PastTurn;
use yai_protocol::{
    Answer, ApprovalId, ApprovalRequest, Decision, Event, Language, PermissionMode, Question,
    QuestionId, QuestionKind, QuestionOption, QuestionRequest, ToolCall, ToolCallId, ToolResult,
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
        code: "x".into(),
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
        false,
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
    assert_eq!(
        after.lines().filter(|l| *l == "pronto").count(),
        2,
        "{after}"
    );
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

fn approval(app: &mut App, id: &str, name: &str, args: serde_json::Value, pattern: Option<&str>) {
    app.event(Event::ApprovalNeeded {
        request: ApprovalRequest {
            id: ApprovalId(id.into()),
            call: ToolCall {
                id: ToolCallId(id.into()),
                name: name.into(),
                arguments: args,
            },
            summary: String::new(),
            allow_always_pattern: pattern.map(Into::into),
        },
    });
}

fn decide(id: &str, decision: Decision) -> Action {
    Action::Decide(ApprovalId(id.into()), decision)
}

/// An app whose card can be answered at once.
fn eager() -> App {
    let mut app = app();
    app.guard = std::time::Duration::ZERO;
    app
}

#[test]
fn the_card_shows_the_whole_command_and_the_exact_rule() {
    let mut app = eager();
    let mut terminal = terminal(60);
    approval(
        &mut app,
        "1",
        "run_command",
        json!({"cmd": "cargo test\nrm -rf build"}),
        Some("Shell(cargo test *)"),
    );
    let shown = screen(&mut terminal, &mut app);
    insta::assert_snapshot!("card", shown);
    assert_eq!(key(&mut app, KeyCode::Enter), Action::None);
    assert_eq!(key(&mut app, KeyCode::Char('x')), Action::None);
    assert_eq!(
        key(&mut app, KeyCode::Char('1')),
        decide("1", Decision::AllowOnce)
    );
    assert_eq!(key(&mut app, KeyCode::Char('1')), Action::None);
    assert_eq!(app.input().0, "1", "with no card, keys are text again");
}

#[test]
fn remember_exists_only_when_a_rule_can_be_shown() {
    let mut app = eager();
    approval(
        &mut app,
        "1",
        "run_command",
        json!({"cmd": "find . -exec rm {} ;"}),
        None,
    );
    assert_eq!(key(&mut app, KeyCode::Char('2')), Action::None);
    approval(
        &mut app,
        "2",
        "run_command",
        json!({"cmd": "npm test"}),
        Some("Shell(npm test *)"),
    );
    key(&mut app, KeyCode::Char('1'));
    let always = Decision::AllowAlways {
        pattern: "Shell(npm test *)".into(),
    };
    assert_eq!(key(&mut app, KeyCode::Char('2')), decide("2", always));
}

#[test]
fn refusing_takes_an_instruction() {
    let mut app = eager();
    approval(
        &mut app,
        "1",
        "write_file",
        json!({"path": "a", "content": "novo\n"}),
        None,
    );
    assert_eq!(key(&mut app, KeyCode::Char('3')), Action::None);
    write(&mut app, "use b");
    let expected = Decision::Deny {
        instruction: Some("use b".into()),
    };
    assert_eq!(key(&mut app, KeyCode::Enter), decide("1", expected));
    approval(&mut app, "2", "run_command", json!({"cmd": "ls"}), None);
    key(&mut app, KeyCode::Char('3'));
    assert_eq!(
        key(&mut app, KeyCode::Enter),
        decide("2", Decision::Deny { instruction: None })
    );
}

#[test]
fn a_card_that_just_appeared_ignores_keys_typed_ahead() {
    let mut app = app();
    approval(&mut app, "1", "run_command", json!({"cmd": "ls"}), None);
    assert_eq!(key(&mut app, KeyCode::Char('1')), Action::None);
}

#[test]
fn an_interrupt_drops_the_card() {
    let mut app = eager();
    app.paste("oi");
    key(&mut app, KeyCode::Enter);
    approval(&mut app, "1", "run_command", json!({"cmd": "ls"}), None);
    assert_eq!(key(&mut app, KeyCode::Esc), Action::Interrupt);
    app.event(Event::Interrupted);
    assert_eq!(key(&mut app, KeyCode::Char('1')), Action::None);
    assert_eq!(app.input().0, "1");
}

#[test]
fn shift_tab_changes_the_mode_shown_in_the_status_bar() {
    let mut app = app();
    let mut terminal = terminal(80);
    app.set_model("Tucano", Some(8_000));
    app.set_mode(PermissionMode::Manual);
    app.event(Event::Progress {
        context_tokens: 2_000,
        tokens_per_second: Some(23),
    });
    let shown = screen(&mut terminal, &mut app);
    assert!(
        shown.contains("Tucano · Manual · contexto 25% · 23 tok/s · pronto"),
        "{shown}"
    );
    for (mode, name) in [
        (PermissionMode::AcceptEdits, "Aceitar edições"),
        (PermissionMode::Plan, "Planejar"),
        (PermissionMode::Auto, "Automático"),
        (PermissionMode::Manual, "Manual"),
    ] {
        assert_eq!(
            press(&mut app, KeyCode::BackTab, KeyModifiers::SHIFT),
            Action::Mode(mode)
        );
        assert!(screen(&mut terminal, &mut app).contains(name));
    }
    app.set_mode(PermissionMode::FullAccess);
    assert!(screen(&mut terminal, &mut app).contains("ACESSO TOTAL"));
    assert_eq!(
        press(&mut app, KeyCode::BackTab, KeyModifiers::SHIFT),
        Action::Mode(PermissionMode::Manual)
    );
    app.server_ready = false;
    assert!(screen(&mut terminal, &mut app).contains("reiniciando"));
}

#[test]
fn the_card_hides_nothing_of_what_will_run() {
    let mut app = eager();
    let mut terminal = terminal(60);
    approval(
        &mut app,
        "1",
        "run_command",
        json!({"cmd": "echo a\u{202e}b\u{200b}c", "background": true, "timeout": 600}),
        Some("Shell(echo a\u{202e}b)"),
    );
    let shown = screen(&mut terminal, &mut app);
    assert!(shown.contains("echo a\\u{202e}b\\u{200b}c"), "{shown}");
    assert!(
        shown.contains("background") && shown.contains("600"),
        "{shown}"
    );
    assert_eq!(
        key(&mut app, KeyCode::Char('2')),
        Action::None,
        "what cannot be shown is not remembered"
    );

    let mut app = eager();
    let path = format!("docs/{}/../../segredo", "a".repeat(120));
    let content = format!("{}fim-do-arquivo\n", "linha\n".repeat(100));
    approval(
        &mut app,
        "1",
        "write_file",
        json!({"path": path, "content": content}),
        None,
    );
    let all = screen(&mut terminal, &mut app).replace(['\n', ' '], "");
    assert!(all.contains("/../../segredo") && all.contains("fim-do-arquivo"));
}

#[test]
fn wide_emoji_do_not_push_text_off_the_line() {
    let mut app = eager();
    let mut terminal = terminal(20);
    app.paste(&format!("{}fim", "\u{2764}\u{fe0f}".repeat(30)));
    assert!(screen(&mut terminal, &mut app).contains("fim"));
}

#[test]
fn typing_ahead_or_pasting_never_answers() {
    let mut app = app();
    app.guard = std::time::Duration::from_millis(1_000);
    approval(&mut app, "1", "run_command", json!({"cmd": "ls"}), None);
    let wait = || std::thread::sleep(std::time::Duration::from_millis(50));
    for _ in 0..3 {
        wait();
        assert_eq!(
            key(&mut app, KeyCode::Char('1')),
            Action::None,
            "still typing"
        );
    }
    std::thread::sleep(std::time::Duration::from_millis(1_200));
    let one = KeyEvent::new(KeyCode::Char('1'), KeyModifiers::NONE);
    assert_eq!(app.pasted_key(one), Action::None);
    std::thread::sleep(std::time::Duration::from_millis(1_200));
    assert_eq!(
        key(&mut app, KeyCode::Char('1')),
        decide("1", Decision::AllowOnce)
    );
}

#[test]
fn a_queued_request_is_shown_when_its_turn_comes() {
    let mut app = eager();
    let mut terminal = terminal(60);
    approval(&mut app, "1", "run_command", json!({"cmd": "um"}), None);
    approval(&mut app, "2", "run_command", json!({"cmd": "dois"}), None);
    assert!(!screen(&mut terminal, &mut app).contains("dois"));
    key(&mut app, KeyCode::Char('1'));
    assert!(screen(&mut terminal, &mut app).contains("dois"));
}

fn enter(app: &mut App, text: &str) -> Action {
    write(app, text);
    key(app, KeyCode::Enter)
}

#[test]
fn an_at_sign_searches_the_files_and_tab_picks_one() {
    let mut app = app();
    let mut terminal = terminal(60);
    write(&mut app, "veja ");
    assert_eq!(key(&mut app, KeyCode::Char('@')), Action::Files);
    app.set_files(vec![
        "src/main.rs".into(),
        "docs/manual.md".into(),
        "com espaço.txt".into(),
    ]);
    write(&mut app, "mai");
    assert!(screen(&mut terminal, &mut app).contains("› src/main.rs"));
    assert_eq!(key(&mut app, KeyCode::Tab), Action::None);
    assert_eq!(app.input().0, "veja @src/main.rs ");
    assert_eq!(
        key(&mut app, KeyCode::Enter),
        Action::Send("veja @src/main.rs ".into())
    );
}

#[test]
fn esc_closes_the_file_list_and_an_address_does_not_open_it() {
    let mut app = app();
    write(&mut app, "a@b");
    assert_eq!(app.input().0, "a@b");
    let mut app = self::app();
    key(&mut app, KeyCode::Char('@'));
    app.set_files(vec!["a.rs".into()]);
    key(&mut app, KeyCode::Esc);
    assert_eq!(key(&mut app, KeyCode::Enter), Action::Send("@".into()));
}

#[test]
fn a_bang_runs_in_the_shell_and_a_hash_remembers() {
    let mut app = app();
    assert_eq!(enter(&mut app, "!ls -la"), Action::Shell("ls -la".into()));
    assert_eq!(enter(&mut app, "!pwd"), Action::None, "one at a time");
    assert_eq!(key(&mut app, KeyCode::Esc), Action::Interrupt);
    app.shell_done("saida", false);
    let mut app = self::app();
    assert_eq!(
        enter(&mut app, "#use pnpm"),
        Action::Remember("use pnpm".into())
    );
    // A heading in a longer message is just text.
    app.paste("# titulo\ncorpo");
    assert!(matches!(key(&mut app, KeyCode::Enter), Action::Send(_)));
}

#[test]
fn commands_answer_here_and_unknown_or_later_ones_say_so() {
    let mut app = app();
    let mut terminal = terminal(80);
    app.set_model("Tucano", Some(8_000));
    for (typed, shown) in [
        ("/ajuda", "/limpar"),
        ("/help", "Em breve: /perfil"),
        ("/modelo", "Tucano"),
        ("/uso", "tokens"),
        ("/skills", "em breve"),
        ("/nada", "desconhecido"),
        ("/permissoes", "Manual"),
    ] {
        assert_eq!(enter(&mut app, typed), Action::None, "{typed}");
        let all = screen(&mut terminal, &mut app);
        assert!(all.contains(shown), "{typed}: {all}");
    }
    // The window and the summary are the core's to tell.
    assert_eq!(
        enter(&mut app, "/contexto"),
        Action::Command(Command::Context)
    );
    assert_eq!(
        enter(&mut app, "/compactar"),
        Action::Command(Command::Compact)
    );
    app.context_report(yai_core::ContextUse {
        conversation: 900,
        window: 8_000,
        limit: 4_800,
        ..yai_core::ContextUse::default()
    });
    let all = screen(&mut terminal, &mut app);
    assert!(
        all.contains("de 8000 tokens") && all.contains("4800"),
        "{all}"
    );
    assert_eq!(
        enter(&mut app, "/plano"),
        Action::Mode(PermissionMode::Plan)
    );
    assert_eq!(
        enter(&mut app, "/modo edicoes"),
        Action::Mode(PermissionMode::AcceptEdits)
    );
    assert_eq!(enter(&mut app, "/limpar"), Action::Command(Command::Clear));
    assert_eq!(
        enter(&mut app, "/memoria"),
        Action::Command(Command::Memory)
    );
    assert_eq!(enter(&mut app, "/desfazer"), Action::Command(Command::Undo));
    assert_eq!(enter(&mut app, "/sair"), Action::Quit);
    assert!(matches!(enter(&mut app, "/tmp/a sumiu"), Action::Send(_)));
}

#[test]
fn esc_twice_goes_back_to_a_message() {
    let turns = || {
        vec![
            PastTurn {
                text: "um".into(),
                files: vec![],
            },
            PastTurn {
                text: "dois".into(),
                files: vec!["a.rs".into()],
            },
        ]
    };
    let mut app = app();
    let mut terminal = terminal(60);
    assert_eq!(key(&mut app, KeyCode::Esc), Action::None);
    assert_eq!(key(&mut app, KeyCode::Esc), Action::Turns);
    app.set_turns(turns());
    assert!(screen(&mut terminal, &mut app).contains("› dois"));
    assert_eq!(
        key(&mut app, KeyCode::Enter),
        Action::None,
        "asks about the files"
    );
    assert!(screen(&mut terminal, &mut app).contains("a.rs"));
    let restore = Action::Rewind {
        index: 1,
        restore: true,
    };
    assert_eq!(key(&mut app, KeyCode::Char('1')), restore);
    app.went_back("dois");
    assert_eq!(app.input().0, "dois");

    let mut app = self::app();
    app.set_turns(turns());
    key(&mut app, KeyCode::Up);
    let plain = Action::Rewind {
        index: 0,
        restore: false,
    };
    assert_eq!(
        key(&mut app, KeyCode::Enter),
        plain,
        "no files, nothing to ask"
    );
    app.set_turns(turns());
    assert_eq!(key(&mut app, KeyCode::Esc), Action::None);
    assert_eq!(key(&mut app, KeyCode::Char('1')), Action::None);
    assert_eq!(app.input().0, "1", "the list is closed");
}

#[test]
fn clearing_or_pasting_closes_the_file_list() {
    let mut app = app();
    write(&mut app, "veja @a");
    app.set_files(vec!["a.rs".into()]);
    press(&mut app, KeyCode::Char('c'), KeyModifiers::CONTROL);
    assert_eq!(key(&mut app, KeyCode::Enter), Action::None);

    let mut app = self::app();
    write(&mut app, "@a");
    app.set_files(vec!["a.rs".into()]);
    app.paste("bc def");
    assert_eq!(
        key(&mut app, KeyCode::Enter),
        Action::Send("@abc def".into())
    );
}

fn options(labels: &[&str]) -> Vec<QuestionOption> {
    labels
        .iter()
        .map(|label| QuestionOption {
            label: (*label).into(),
            description: None,
        })
        .collect()
}

fn question(id: &str, header: &str, text: &str, labels: &[&str]) -> Question {
    Question {
        id: id.into(),
        header: header.into(),
        question: text.into(),
        kind: QuestionKind::Choice,
        multi_select: false,
        options: options(labels),
        allow_other: true,
        suggested: None,
    }
}

/// An app showing `questions`, past the guard against typed-ahead keys.
fn asked(questions: Vec<Question>) -> App {
    let mut app = app();
    app.guard = std::time::Duration::ZERO;
    app.event(Event::QuestionRequested {
        request: QuestionRequest {
            question_id: QuestionId("p1".into()),
            questions,
        },
    });
    app.drawn();
    app.take_finished();
    app
}

fn card(app: &App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(60, HEIGHT)).expect("terminal");
    terminal.draw(|frame| draw(frame, app)).expect("draw");
    plain(terminal.backend().buffer())
        .trim_start_matches('\n')
        .to_owned()
}

fn answers(action: Action) -> std::collections::BTreeMap<String, Answer> {
    match action {
        Action::Answer(_, answers) => answers,
        other => panic!("{other:?}"),
    }
}

fn dinner() -> Question {
    question(
        "q1",
        "Jantar",
        "Clima do jantar?",
        &["Sopa", "Bowl", "Algo novo"],
    )
}

fn extras() -> Question {
    Question {
        multi_select: true,
        ..question("q2", "Extras", "O que incluir?", &["Pão", "Salada"])
    }
}

#[test]
fn a_number_answers_a_single_question_at_once() {
    let mut app = asked(vec![dinner()]);
    insta::assert_snapshot!("question", card(&app));
    let said = answers(key(&mut app, KeyCode::Char('2')));
    assert_eq!(said["q1"].selected, ["Bowl"]);
}

#[test]
fn arrows_reach_the_free_line_and_digits_are_text_there() {
    let mut app = asked(vec![dinner()]);
    for _ in 0..3 {
        key(&mut app, KeyCode::Down);
    }
    write(&mut app, "2 ovos");
    insta::assert_snapshot!("question_other", card(&app));
    let said = answers(key(&mut app, KeyCode::Enter));
    assert_eq!(said["q1"].other_text.as_deref(), Some("2 ovos"));
    assert!(said["q1"].selected.is_empty());
}

#[test]
fn esc_and_the_skip_row_answer_that_nothing_was_said() {
    let mut app = asked(vec![dinner()]);
    assert!(answers(key(&mut app, KeyCode::Esc))["q1"].skipped);
    let mut app = asked(vec![dinner()]);
    for _ in 0..9 {
        key(&mut app, KeyCode::Down);
    }
    assert!(answers(key(&mut app, KeyCode::Enter))["q1"].skipped);
}

#[test]
fn several_questions_end_in_a_review_that_can_be_changed() {
    let mut app = asked(vec![dinner(), extras()]);
    key(&mut app, KeyCode::Char('1'));
    key(&mut app, KeyCode::Char(' '));
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::Char('2'));
    insta::assert_snapshot!("question_marks", card(&app));
    assert_eq!(key(&mut app, KeyCode::Enter), Action::None);
    insta::assert_snapshot!("question_review", card(&app));
    // Change the first one and come back.
    key(&mut app, KeyCode::Up);
    key(&mut app, KeyCode::Up);
    key(&mut app, KeyCode::Enter);
    assert_eq!(key(&mut app, KeyCode::Char('3')), Action::None);
    let said = answers(key(&mut app, KeyCode::Enter));
    assert_eq!(said["q1"].selected, ["Algo novo"]);
    assert_eq!(said["q2"].selected, ["Pão", "Salada"]);
}

#[test]
fn keys_typed_before_the_card_could_be_read_do_not_answer() {
    let mut app = asked(vec![dinner()]);
    app.guard = std::time::Duration::from_secs(60);
    assert_eq!(key(&mut app, KeyCode::Char('1')), Action::None);
    app.paste("1\n");
    assert!(app.question().is_some());
}

#[test]
fn the_question_goes_to_the_history_and_leaves_with_its_answer() {
    let mut app = app();
    let request = QuestionRequest {
        question_id: QuestionId("p1".into()),
        questions: vec![dinner()],
    };
    app.event(Event::QuestionRequested { request });
    let said = format!("{:?}", app.take_finished());
    assert!(
        said.contains("Pergunta 1 de 1") && said.contains("3. Algo novo"),
        "{said}"
    );
    app.event(Event::QuestionAnswered {
        question_id: QuestionId("p1".into()),
        answers: [(
            "q1".to_owned(),
            Answer {
                selected: vec!["Sopa".into()],
                ..Answer::default()
            },
        )]
        .into(),
    });
    assert!(app.question().is_none());
    assert!(format!("{:?}", app.take_finished()).contains("Jantar: Sopa"));
}

#[test]
fn ctrl_c_interrupts_an_open_question_before_it_quits() {
    let mut app = app();
    write(&mut app, "oi");
    key(&mut app, KeyCode::Enter);
    app.event(Event::QuestionRequested {
        request: QuestionRequest {
            question_id: QuestionId("p1".into()),
            questions: vec![dinner()],
        },
    });
    let ctrl_c = |app: &mut App| press(app, KeyCode::Char('c'), KeyModifiers::CONTROL);
    assert_eq!(ctrl_c(&mut app), Action::Interrupt);
    assert_eq!(ctrl_c(&mut app), Action::Quit);
}

#[test]
fn what_is_marked_or_typed_is_kept_when_moving_between_questions() {
    let mut app = asked(vec![extras(), dinner()]);
    key(&mut app, KeyCode::Char('1'));
    key(&mut app, KeyCode::Right);
    for _ in 0..3 {
        key(&mut app, KeyCode::Down);
    }
    write(&mut app, "pizza");
    key(&mut app, KeyCode::Right);
    let said = answers(key(&mut app, KeyCode::Enter));
    assert_eq!(said["q2"].selected, ["Pão"]);
    assert_eq!(said["q1"].other_text.as_deref(), Some("pizza"));
}

#[test]
fn typed_words_do_not_drag_along_the_option_in_focus() {
    let mut app = asked(vec![extras()]);
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::Down);
    write(&mut app, "queijo");
    key(&mut app, KeyCode::Up);
    let said = answers(key(&mut app, KeyCode::Enter));
    assert!(said["q2"].selected.is_empty(), "{said:?}");
}

#[test]
fn a_chosen_option_stays_marked() {
    let mut app = asked(vec![dinner(), extras()]);
    key(&mut app, KeyCode::Char('2'));
    key(&mut app, KeyCode::Left);
    assert!(card(&app).contains("2. Bowl ✓"), "{}", card(&app));
}

#[test]
fn a_short_screen_says_that_there_is_more_and_keeps_the_hint() {
    let long = "uma descrição comprida ".repeat(8);
    let mut asking = dinner();
    for option in &mut asking.options {
        option.description = Some(long.clone());
    }
    let shown = card(&asked(vec![asking]));
    assert!(
        shown.contains("↓ mais") && shown.contains("Esc pular"),
        "{shown}"
    );
}

/// A finished turn with a guess in the empty box.
fn guessed(guess: &str) -> App {
    let mut app = app();
    app.suggesting = true;
    write(&mut app, "oi");
    key(&mut app, KeyCode::Enter);
    token(&mut app, "Feito.");
    let asked = app.event(Event::Result {
        text: String::new(),
        usage: Usage::default(),
        truncated: false,
    });
    assert_eq!(asked, Action::Suggest);
    app.suggestion(Some(guess.into()));
    app.take_finished();
    app
}

#[test]
fn enter_on_an_empty_box_never_sends_the_suggestion() {
    let mut app = guessed("Adicione testes");
    insta::assert_snapshot!("suggestion", card(&app));
    assert_eq!(key(&mut app, KeyCode::Enter), Action::None);
    assert_eq!(app.input().0, "");
}

#[test]
fn tab_or_the_right_arrow_takes_it_into_the_box_to_be_edited() {
    for accept in [KeyCode::Tab, KeyCode::Right] {
        let mut app = guessed("Adicione testes");
        assert_eq!(key(&mut app, accept), Action::None);
        assert_eq!(app.input().0, "Adicione testes");
        write(&mut app, " agora");
        let sent = key(&mut app, KeyCode::Enter);
        assert_eq!(sent, Action::Send("Adicione testes agora".into()));
        let counts = app.counts;
        assert_eq!((counts.shown, counts.accepted, counts.edited), (1, 1, 1));
    }
}

#[test]
fn typing_or_pasting_drops_it_and_tab_then_does_nothing() {
    let mut app = guessed("Adicione testes");
    write(&mut app, "a");
    key(&mut app, KeyCode::Backspace);
    assert_eq!(app.ghost(), None);
    key(&mut app, KeyCode::Tab);
    assert_eq!(app.input().0, "");
    assert_eq!(app.counts.dismissed, 1);
    let mut app = guessed("Adicione testes");
    app.paste("x");
    assert_eq!(app.ghost(), None);
}

#[test]
fn a_late_guess_is_not_shown_over_what_is_being_done() {
    let mut app = guessed("um");
    write(&mut app, "x");
    app.suggestion(Some("dois".into()));
    assert_eq!(app.ghost(), None);
    assert_eq!(app.counts.shown, 1);
}

#[test]
fn the_usage_command_counts_the_suggestions() {
    let mut app = guessed("um");
    key(&mut app, KeyCode::Tab);
    for _ in 0..2 {
        key(&mut app, KeyCode::Backspace);
    }
    write(&mut app, "/uso");
    key(&mut app, KeyCode::Enter);
    let said = format!("{:?}", app.take_finished());
    assert!(
        said.contains("1 mostradas, 1 aceitas, 1 editadas"),
        "{said}"
    );
}

#[test]
fn a_free_answer_takes_its_ghost_text_with_tab() {
    let mut asking = dinner();
    asking.kind = QuestionKind::Text;
    asking.options.clear();
    asking.suggested = Some("sopa".into());
    let mut app = asked(vec![asking]);
    assert!(card(&app).contains("sopa [Tab]"), "{}", card(&app));
    key(&mut app, KeyCode::Tab);
    let said = answers(key(&mut app, KeyCode::Enter));
    assert_eq!(said["q1"].other_text.as_deref(), Some("sopa"));
}

#[test]
fn a_guess_does_not_survive_a_rewind_a_new_conversation_or_ctrl_c() {
    let mut app = guessed("um");
    app.went_back("oi");
    for _ in 0..2 {
        key(&mut app, KeyCode::Backspace);
    }
    assert_eq!(app.ghost(), None);
    let mut app = guessed("um");
    app.cleared();
    assert_eq!(app.ghost(), None);
    let mut app = guessed("um");
    press(&mut app, KeyCode::Char('c'), KeyModifiers::CONTROL);
    assert_eq!(app.ghost(), None);
}

#[test]
fn a_tab_inside_an_unmarked_paste_does_not_take_the_guess() {
    let mut app = guessed("um");
    app.pasted_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
    assert_eq!(app.input().0, "");
    assert_eq!(app.ghost(), None);
}

#[test]
fn with_tab_enter_an_enter_typed_before_reading_sends_nothing() {
    let mut app = guessed("um");
    app.tab_enter = true;
    app.drawn();
    assert_eq!(key(&mut app, KeyCode::Enter), Action::None);
    app.guard = std::time::Duration::ZERO;
    assert_eq!(key(&mut app, KeyCode::Enter), Action::Send("um".into()));
}

#[test]
fn ways_of_working_send_a_worded_request_in_the_right_mode() {
    let mut app = App::new(Language::PtBr);
    let Action::Stage { mode, text } = enter(&mut app, "/planejar tela de login") else {
        panic!("expected a stage");
    };
    assert_eq!(mode, Some(PermissionMode::Plan));
    assert!(text.contains("Tarefa: tela de login"), "{text}");
    // Not in the middle of a turn.
    assert_eq!(app.submit("/revisar".into()), Action::None);
}
