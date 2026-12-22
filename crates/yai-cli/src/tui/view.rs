//! Draws the bottom area and sends finished text to the scrollback.

use ratatui::backend::Backend;
use ratatui::layout::{Position, Rect};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Paragraph, Widget};
use ratatui::{Frame, Terminal};
use unicode_width::UnicodeWidthChar;

use super::app::{App, Block};
use super::markdown::render;
use super::theme;

/// Rows of the redrawn area: the open text, the input and a hint.
pub const HEIGHT: u16 = 10;
const INPUT_ROWS: usize = 4;

fn lines(block: &Block, app: &App, width: u16) -> Vec<Line<'static>> {
    let mut lines = match block {
        Block::You(text) => {
            let mut lines = vec![Line::styled(
                app.text("Você", "You").to_owned(),
                theme::strong(),
            )];
            lines.extend(
                wrap_input(text, width, text.len())
                    .0
                    .into_iter()
                    .map(Line::from),
            );
            lines
        }
        Block::Answer(text) => render(text, width),
        Block::Note(text) => {
            let style = if text.starts_with('✗') {
                theme::danger()
            } else {
                theme::muted()
            };
            let lines = render(text, width);
            lines.into_iter().map(|line| line.style(style)).collect()
        }
    };
    lines.push(Line::default());
    lines
}

/// Writes what is finished above the viewport, where the terminal keeps it.
pub fn flush<B: Backend>(terminal: &mut Terminal<B>, app: &mut App) -> Result<(), B::Error> {
    let width = terminal.size()?.width;
    for block in app.take_finished() {
        // A piece at a time: the height of one insert is a `u16`.
        for piece in lines(&block, app, width).chunks(500) {
            let height = u16::try_from(piece.len()).unwrap_or(500);
            terminal.insert_before(height, |buffer| {
                Paragraph::new(Text::from(piece.to_vec())).render(buffer.area, buffer);
            })?;
        }
    }
    Ok(())
}

/// The input wrapped to the width, and where the cursor is in it.
fn wrap_input(text: &str, width: u16, cursor: usize) -> (Vec<String>, (usize, u16)) {
    let width = width.max(1);
    let mut rows = vec![String::new()];
    let (mut column, mut at) = (0u16, (0, 0));
    for (i, c) in text.char_indices() {
        let w = c.width().and_then(|w| u16::try_from(w).ok()).unwrap_or(0);
        if c != '\n' && column + w > width {
            rows.push(String::new());
            column = 0;
        }
        if i == cursor {
            at = (rows.len() - 1, column);
        }
        if c == '\n' {
            rows.push(String::new());
            column = 0;
        } else if let Some(row) = rows.last_mut() {
            row.push(c);
            column += w;
        }
    }
    if cursor >= text.len() {
        if column >= width {
            rows.push(String::new());
            column = 0;
        }
        at = (rows.len() - 1, column);
    }
    (rows, at)
}

pub fn draw(frame: &mut Frame, app: &App) {
    let area = frame.area();
    let row = |y: u16, height: u16| Rect {
        y: area.y + y,
        height,
        ..area
    };
    let (text, cursor) = app.input();
    let inner = area.width.saturating_sub(2);
    let (rows, (line, column)) = wrap_input(text, inner, cursor);
    let shown = rows.len().min(INPUT_ROWS);
    let first = (line + 1).saturating_sub(shown);
    let input: Vec<Line> = rows
        .iter()
        .enumerate()
        .skip(first)
        .take(shown)
        .map(|(i, row)| {
            let prompt = if i == 0 { "› " } else { "  " };
            Line::from(vec![
                Span::styled(prompt, theme::accent()),
                Span::raw(row.clone()),
            ])
        })
        .collect();

    // The end of the open text, right above the input.
    let input_rows = u16::try_from(shown).unwrap_or(1);
    let room = area.height.saturating_sub(input_rows + 2);
    let open = render(app.pending(), area.width);
    let tail = open.len().min(usize::from(room));
    let tail_rows = u16::try_from(tail).unwrap_or(0);
    let y = room - tail_rows;
    frame.render_widget(
        Paragraph::new(open[open.len() - tail..].to_vec()),
        row(y, tail_rows),
    );
    frame.render_widget(Paragraph::new(input), row(room + 1, input_rows));

    let hint = if app.leaving {
        app.text("Ctrl+C de novo para sair", "Ctrl+C again to quit")
    } else if app.busy {
        app.text("respondendo… Esc interrompe", "answering… Esc interrupts")
    } else {
        app.text(
            "Enter envia · Shift+Enter ou \\+Enter quebra a linha · Ctrl+C duas vezes sai",
            "Enter sends · Shift+Enter or \\+Enter breaks the line · Ctrl+C twice quits",
        )
    };
    // A narrow terminal gets the essential half.
    let hint = if Line::from(hint).width() > usize::from(area.width) {
        app.text("Enter envia · Ctrl+C sai", "Enter sends · Ctrl+C quits")
    } else {
        hint
    };
    frame.render_widget(
        Paragraph::new(Line::styled(hint.to_owned(), theme::muted())),
        row(area.height.saturating_sub(1), 1.min(area.height)),
    );
    let x = area.x.saturating_add(2).saturating_add(column);
    let y = area.y + room + 1 + u16::try_from(line - first).unwrap_or(0);
    frame.set_cursor_position(Position::new(x.min(area.right().saturating_sub(1)), y));
}
