//! Draws the bottom area and sends finished text to the scrollback.

use ratatui::backend::Backend;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Paragraph, Widget};
use ratatui::{Frame, Terminal};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use super::app::{App, Block, Card};
use super::commands::Menu;
use super::markdown::{render, visible};
use super::question::{Kind, QuestionCard};
use super::theme;
use yai_protocol::{Language, PermissionMode};

/// Rows of the redrawn area: the open text, the input and a hint.
pub const HEIGHT: u16 = 15;
const TASK_ROWS: usize = 4;
const INPUT_ROWS: usize = 4;

/// Plain text in one style, wrapped and indented.
fn indented(text: &str, style: Style, width: u16) -> impl Iterator<Item = Line<'static>> {
    wrap_input(text, width.saturating_sub(2), text.len())
        .0
        .into_iter()
        .map(move |row| Line::styled(format!("  {row}"), style))
}

fn diff_lines(diff: &str, width: u16) -> Vec<Line<'static>> {
    diff.lines()
        .flat_map(|line| {
            let style = match line.chars().next() {
                Some('+') => theme::added(),
                Some('-') => theme::danger(),
                Some('@') => theme::muted(),
                _ => Style::new(),
            };
            indented(line, style, width)
        })
        .collect()
}

/// `open` shows what is collapsed by default.
fn lines(block: &Block, app: &App, width: u16, open: bool) -> Vec<Line<'static>> {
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
        // As written: a command in it must not be read as markdown.
        Block::Note(text) => {
            let style = if text.starts_with('✗') {
                theme::danger()
            } else {
                theme::muted()
            };
            let rows = wrap_input(text, width, 0).0;
            rows.into_iter()
                .map(|row| Line::styled(row, style))
                .collect()
        }
        Block::Tool {
            summary,
            output,
            diff,
            is_error,
        } => {
            let (mark, style) = match is_error {
                true => ("✗", theme::danger()),
                false => ("●", theme::accent()),
            };
            let mut lines: Vec<Line> = wrap_input(summary, width.saturating_sub(2), 0)
                .0
                .into_iter()
                .enumerate()
                .map(|(i, row)| {
                    let mark = if i == 0 { mark } else { " " };
                    Line::from(vec![
                        Span::styled(format!("{mark} "), style),
                        Span::raw(row),
                    ])
                })
                .collect();
            if let Some(diff) = diff {
                lines.extend(diff_lines(diff, width));
            }
            if open {
                lines.extend(indented(output, theme::muted(), width));
            } else if *is_error {
                let first = output.lines().next().unwrap_or_default();
                lines.extend(indented(first, theme::danger(), width));
            }
            lines
        }
        Block::Thought { seconds, text } => {
            let note = match app.language {
                Language::PtBr => format!("pensou por {seconds} s"),
                Language::En => format!("thought for {seconds} s"),
            };
            let mut lines = vec![Line::styled(note, theme::muted())];
            if open {
                lines.extend(indented(text, theme::muted(), width));
            }
            lines
        }
        Block::Request {
            summary,
            preview,
            pattern,
        } => {
            let title = app.text("Aprovação necessária", "Approval needed");
            let mut lines: Vec<Line> = wrap_input(&format!("{title}: {summary}"), width, 0)
                .0
                .into_iter()
                .map(|row| Line::styled(row, theme::accent().patch(theme::strong())))
                .collect();
            for line in preview {
                let style = match line.chars().next() {
                    Some('+') => theme::added(),
                    Some('-') => theme::danger(),
                    _ => Style::new(),
                };
                lines.extend(indented(line, style, width));
            }
            if let Some(pattern) = pattern {
                let label = app.text("Regra oferecida", "Offered rule");
                lines.extend(indented(
                    &format!("{label}: {pattern}"),
                    theme::muted(),
                    width,
                ));
            }
            lines
        }
        Block::Open(all) => {
            let title = app.text("── histórico completo ──", "── full history ──");
            let mut lines = vec![Line::styled(title.to_owned(), theme::muted())];
            lines.push(Line::default());
            for block in all {
                lines.extend(self::lines(block, app, width, true));
            }
            return lines;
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
        for piece in lines(&block, app, width, false).chunks(500) {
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
    for (i, c) in text.grapheme_indices(true) {
        let newline = c == "\n";
        let w = match newline {
            true => 0,
            false => u16::try_from(c.width()).unwrap_or(0),
        };
        if !newline && column + w > width {
            rows.push(String::new());
            column = 0;
        }
        if (i..i + c.len()).contains(&cursor) {
            at = (rows.len() - 1, column);
        }
        if newline {
            rows.push(String::new());
            column = 0;
        } else if let Some(row) = rows.last_mut() {
            row.push_str(c);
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

fn task_lines(app: &App) -> Vec<Line<'static>> {
    if app.tasks.iter().all(|task| task.done) {
        return Vec::new();
    }
    // A long list starts where the work is.
    let first = app.tasks.iter().position(|t| !t.done).unwrap_or(0);
    let first = first.min(app.tasks.len().saturating_sub(TASK_ROWS));
    let mut lines: Vec<Line> = app
        .tasks
        .iter()
        .skip(first)
        .take(TASK_ROWS)
        .map(|task| {
            let (mark, style) = match (task.done, task.doing) {
                (true, _) => ("✓", theme::muted()),
                (_, true) => ("▸", theme::accent()),
                _ => ("○", Style::new()),
            };
            Line::styled(format!("{mark} {}", task.text), style)
        })
        .collect();
    let hidden = app.tasks.len().saturating_sub(first + TASK_ROWS);
    if hidden > 0 {
        lines.push(Line::styled(format!("… +{hidden}"), theme::muted()));
    }
    lines
}

fn status_line(app: &App) -> Line<'static> {
    let (before, mode, after) = app.status();
    let style = match app.mode {
        // A red band, not just red text: nothing holds anything back here.
        PermissionMode::FullAccess => theme::danger().add_modifier(Modifier::REVERSED),
        PermissionMode::Auto => theme::danger(),
        PermissionMode::AcceptEdits => theme::added(),
        PermissionMode::Plan => theme::accent(),
        _ => theme::strong(),
    };
    Line::from(vec![
        Span::styled(before, theme::muted()),
        Span::styled(mode, style),
        Span::styled(after, theme::muted()),
    ])
}

/// The rows of the open list.
fn menu_lines(app: &App, menu: &Menu, width: u16) -> Vec<Line<'static>> {
    // One row each, so the chosen one is always on screen.
    let row = |chosen: bool, text: &str| {
        let text = format!("{} {}", if chosen { "›" } else { " " }, visible(text));
        let first = wrap_input(&text, width, 0).0.into_iter().next();
        let style = if chosen {
            theme::accent().patch(theme::strong())
        } else {
            Style::new()
        };
        Line::styled(first.unwrap_or_default(), style)
    };
    let title = |pt: &'static str, en: &'static str| {
        Line::styled(app.text(pt, en).to_owned(), theme::strong())
    };
    match menu {
        Menu::Files { matches, selected } => matches
            .iter()
            .enumerate()
            .map(|(i, path)| row(i == *selected, path))
            .collect(),
        Menu::Turns { turns, selected } => {
            const SHOWN: usize = 8;
            let first = selected.saturating_sub(SHOWN - 1);
            let mut lines = vec![title(
                "Voltar para antes de qual mensagem? (Enter escolhe, Esc cancela)",
                "Go back to before which message? (Enter picks, Esc cancels)",
            )];
            lines.extend(
                turns
                    .iter()
                    .enumerate()
                    .skip(first)
                    .take(SHOWN)
                    .map(|(i, turn)| {
                        let text = turn.text.lines().next().unwrap_or_default();
                        row(i == *selected, text)
                    }),
            );
            lines
        }
        Menu::Confirm { files, .. } => {
            const SHOWN: usize = 6;
            let mut lines = vec![title(
                "Arquivos alterados desde essa mensagem:",
                "Files changed since that message:",
            )];
            lines.extend(files.iter().take(SHOWN).map(|path| row(false, path)));
            if files.len() > SHOWN {
                lines.push(Line::raw(format!("  … +{}", files.len() - SHOWN)));
            }
            for (pt, en) in [
                (
                    "1. Voltar a conversa e desfazer os arquivos",
                    "1. Go back and restore the files",
                ),
                ("2. Voltar só a conversa", "2. Go back, keep the files"),
                (
                    "Esc cancela · o que comandos mudaram não volta",
                    "Esc cancels · what commands changed is not restored",
                ),
            ] {
                lines.push(Line::raw(app.text(pt, en).to_owned()));
            }
            lines
        }
    }
}

/// Takes the place of the input, above the status bar.
fn draw_overlay(frame: &mut Frame, app: &App, mut lines: Vec<Line<'static>>) {
    let area = frame.area();
    lines.push(status_line(app));
    let used = u16::try_from(lines.len())
        .unwrap_or(area.height)
        .min(area.height);
    let bottom = Rect {
        y: area.y + area.height - used,
        height: used,
        ..area
    };
    frame.render_widget(Paragraph::new(lines), bottom);
}

/// The options; what they are about is in the scrollback right above.
fn draw_card(frame: &mut Frame, app: &App, card: &Card) {
    let area = frame.area();
    let width = area.width;
    let mut lines: Vec<Line> = wrap_input(&card.summary, width, 0)
        .0
        .into_iter()
        .take(2)
        .map(|row| Line::styled(row, theme::accent().patch(theme::strong())))
        .collect();
    let mut options = vec![app.text("1. Sim", "1. Yes").to_owned()];
    if let Some(pattern) = &card.pattern {
        let label = app.text(
            "2. Sim, e não perguntar de novo",
            "2. Yes, and don't ask again",
        );
        options.push(format!("{label}: {pattern}"));
    }
    options.push(
        app.text(
            "3. Não, e dizer o que fazer em vez disso",
            "3. No, and say what to do instead",
        )
        .to_owned(),
    );
    for option in options {
        lines.extend(wrap_input(&option, width, 0).0.into_iter().map(Line::from));
    }
    let hint = match &card.refusing {
        Some(text) => {
            let ask = app.text(
                "O que fazer em vez disso (Enter envia):",
                "What to do instead (Enter sends):",
            );
            lines.push(Line::styled(ask.to_owned(), theme::strong()));
            lines.extend(
                wrap_input(&format!("› {text}"), width, 0)
                    .0
                    .into_iter()
                    .map(Line::from),
            );
            app.text("Esc interrompe", "Esc interrupts")
        }
        None => app.text(
            "Esc interrompe · Shift+Tab muda o modo",
            "Esc interrupts · Shift+Tab changes the mode",
        ),
    };
    // The end matters most: the options and what is being typed.
    let room = usize::from(area.height.saturating_sub(2));
    let skip = lines.len().saturating_sub(room);
    lines.drain(..skip);
    lines.push(Line::styled(hint.to_owned(), theme::muted()));
    lines.push(status_line(app));
    let used = u16::try_from(lines.len())
        .unwrap_or(area.height)
        .min(area.height);
    let bottom = Rect {
        y: area.y + area.height - used,
        height: used,
        ..area
    };
    frame.render_widget(Paragraph::new(lines), bottom);
}

/// The agent's question, in the place of the input.
fn draw_question(frame: &mut Frame, app: &App, card: &QuestionCard) {
    let area = frame.area();
    let (rows, focused) = card.lines(app.language);
    let mut lines: Vec<Line> = Vec::new();
    // Where the focused row ends, to keep it on screen.
    let mut end = 0;
    // Where the hint starts.
    let mut hint = 0;
    for (i, row) in rows.iter().enumerate() {
        let style = match row.kind {
            Kind::Title => theme::accent().patch(theme::strong()),
            Kind::Plain => Style::new(),
            Kind::Focused => theme::accent(),
            Kind::Hint => theme::muted(),
        };
        if row.kind == Kind::Hint {
            hint = lines.len();
        }
        let wrapped = wrap_input(&row.text, area.width, 0).0;
        lines.extend(wrapped.into_iter().map(|text| Line::styled(text, style)));
        if i <= focused {
            end = lines.len();
        }
    }
    // A short terminal keeps the focus in sight and the hint under it, and
    // says when there is more below.
    let room = usize::from(area.height.saturating_sub(1));
    if lines.len() > room {
        let hint = lines.split_off(hint);
        let room = room.saturating_sub(hint.len() + 1);
        let first = end.saturating_sub(room);
        let below = lines.len() > first + room;
        let more = app.text("  ↓ mais", "  ↓ more");
        lines = lines.into_iter().skip(first).take(room).collect();
        if below {
            lines.push(Line::styled(more.to_owned(), theme::muted()));
        }
        lines.extend(hint);
    }
    draw_overlay(frame, app, lines);
}

pub fn draw(frame: &mut Frame, app: &App) {
    let area = frame.area();
    let row = |y: u16, height: u16| Rect {
        y: area.y + y,
        height,
        ..area
    };
    if let Some(card) = app.card() {
        return draw_card(frame, app, card);
    }
    if let Some(card) = app.question() {
        return draw_question(frame, app, card);
    }
    if let Some(menu @ (Menu::Turns { .. } | Menu::Confirm { .. })) = app.menu() {
        return draw_overlay(frame, app, menu_lines(app, menu, frame.area().width));
    }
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

    // The guess of the next prompt, faint, in the empty box.
    let input = match app.ghost().filter(|_| text.is_empty()) {
        Some(ghost) => {
            let rows = wrap_input(&format!("{ghost} [Tab]"), inner, 0).0;
            rows.into_iter()
                .take(INPUT_ROWS)
                .enumerate()
                .map(|(i, row)| {
                    let prompt = if i == 0 { "› " } else { "  " };
                    Line::from(vec![
                        Span::styled(prompt, theme::accent()),
                        Span::styled(row, theme::muted().patch(theme::emphasis())),
                    ])
                })
                .collect()
        }
        None => input,
    };
    let shown = input.len().max(1);

    // The end of the open text, right above the input.
    let input_rows = u16::try_from(shown).unwrap_or(1);
    // The task list stays right above the input while work remains.
    // The list of files takes the place of the tasks while it is open.
    let tasks = match app.menu() {
        Some(menu) => menu_lines(app, menu, area.width),
        None => task_lines(app),
    };
    let task_rows = u16::try_from(tasks.len()).unwrap_or(0);
    let room = area.height.saturating_sub(input_rows + 3 + task_rows);
    let open = render(app.pending(), area.width);
    let tail = open.len().min(usize::from(room));
    let tail_rows = u16::try_from(tail).unwrap_or(0);
    let y = room - tail_rows;
    frame.render_widget(
        Paragraph::new(open[open.len() - tail..].to_vec()),
        row(y, tail_rows),
    );
    frame.render_widget(Paragraph::new(tasks), row(room, task_rows));
    frame.render_widget(Paragraph::new(input), row(room + task_rows + 1, input_rows));

    let hint = if app.menu().is_some() {
        app.text(
            "↑↓ escolhe · Tab anexa · Esc fecha",
            "↑↓ picks · Tab attaches · Esc closes",
        )
    } else if app.leaving {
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
    let hint = match app.warning {
        Some(warning) => Line::styled(warning, theme::danger()),
        None => Line::styled(hint.to_owned(), theme::muted()),
    };
    frame.render_widget(
        Paragraph::new(hint),
        row(area.height.saturating_sub(2), 1.min(area.height)),
    );
    frame.render_widget(
        Paragraph::new(status_line(app)),
        row(area.height.saturating_sub(1), 1.min(area.height)),
    );
    let x = area.x.saturating_add(2).saturating_add(column);
    let y = area.y + room + task_rows + 1 + u16::try_from(line - first).unwrap_or(0);
    frame.set_cursor_position(Position::new(x.min(area.right().saturating_sub(1)), y));
}
