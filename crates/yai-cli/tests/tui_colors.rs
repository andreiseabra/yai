//! The screen at each colour level, on a dark and a light background
//! (`docs/plano/13-design-system.md` §5.2). Its own binary: the theme is process wide.

use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::style::Color;
use ratatui::{Terminal, TerminalOptions, Viewport};
use serde_json::json;
use yai_cli::tui::app::App;
use yai_cli::tui::theme::{self, Level};
use yai_cli::tui::view::{HEIGHT, draw, flush};
use yai_protocol::{Event, Language, ToolCall, ToolCallId, ToolResult};

/// Each painted run of text with its colour; unpainted text is left as it is.
fn painted(buffer: &Buffer) -> String {
    let width = usize::from(buffer.area.width);
    let mut out = String::new();
    for row in buffer.content.chunks(width) {
        let mut line = String::new();
        let mut open = Color::Reset;
        for cell in row {
            if cell.fg != open {
                if open != Color::Reset {
                    line.push('}');
                }
                if cell.fg != Color::Reset {
                    line.push_str(&format!("{{{:?}:", cell.fg));
                }
                open = cell.fg;
            }
            line.push_str(cell.symbol());
        }
        if open != Color::Reset {
            line.push('}');
        }
        if !line.trim().is_empty() {
            out.push_str(line.trim_end());
            out.push('\n');
        }
    }
    out
}

fn screen() -> String {
    let mut app = App::new(Language::PtBr);
    let id = ToolCallId("1".into());
    app.event(Event::ToolCall {
        call: ToolCall {
            id: id.clone(),
            name: "edit_file".into(),
            arguments: json!({"path": "a.rs"}),
        },
    });
    app.event(Event::ToolResult {
        result: ToolResult {
            call_id: id,
            content: "ok".into(),
            is_error: false,
            diff: Some("@@ -1 +1 @@\n-a\n+b\n".into()),
        },
    });
    let mut terminal = Terminal::with_options(
        TestBackend::new(60, 24),
        TerminalOptions {
            viewport: Viewport::Inline(HEIGHT),
        },
    )
    .expect("terminal");
    flush(&mut terminal, &mut app).expect("flush");
    terminal.draw(|frame| draw(frame, &app)).expect("draw");
    let backend = terminal.backend();
    format!(
        "{}{}",
        painted(backend.scrollback()),
        painted(backend.buffer())
    )
}

#[test]
fn the_screen_at_every_colour_level() {
    let levels = [
        ("truecolor", Level::TrueColor),
        ("256", Level::Indexed),
        ("16", Level::Ansi),
        ("no_color", Level::None),
    ];
    for (name, level) in levels {
        for (theme_name, light) in [("dark", false), ("light", true)] {
            theme::choose(level, light);
            insta::assert_snapshot!(format!("{name}_{theme_name}"), screen());
        }
    }
}
