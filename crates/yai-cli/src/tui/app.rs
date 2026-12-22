//! State of the TUI. It draws nothing and does no I/O: keys and agent events
//! come in, actions and finished text go out.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use yai_protocol::{Event, Language};

use super::markdown::printable;

/// A code block longer than this goes out in pieces.
const MAX_OPEN_LINES: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    None,
    Send(String),
    Interrupt,
    Quit,
}

/// Finished text, on its way to the scrollback.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    You(String),
    Answer(String),
    Note(String),
}

pub struct App {
    pub language: Language,
    input: String,
    /// Byte position in `input`, always on a character boundary.
    cursor: usize,
    pub busy: bool,
    /// Ctrl+C was pressed once.
    pub leaving: bool,
    pending: String,
    finished: Vec<Block>,
}

impl App {
    pub fn new(language: Language) -> Self {
        Self {
            language,
            input: String::new(),
            cursor: 0,
            busy: false,
            leaving: false,
            pending: String::new(),
            finished: Vec::new(),
        }
    }

    pub fn text<'a>(&self, pt: &'a str, en: &'a str) -> &'a str {
        match self.language {
            Language::PtBr => pt,
            Language::En => en,
        }
    }

    pub fn input(&self) -> (&str, usize) {
        (&self.input, self.cursor)
    }

    /// The part of the answer still being written.
    pub fn pending(&self) -> &str {
        &self.pending
    }

    pub fn take_finished(&mut self) -> Vec<Block> {
        std::mem::take(&mut self.finished)
    }

    pub fn paste(&mut self, text: &str) {
        let text = printable(&text.replace("\r\n", "\n").replace('\r', "\n"));
        self.input.insert_str(self.cursor, &text);
        self.cursor += text.len();
    }

    /// Starts a turn with `text`, as if it had been typed and sent.
    pub fn submit(&mut self, text: String) -> Action {
        self.busy = true;
        self.finished.push(Block::You(printable(&text)));
        Action::Send(text)
    }

    pub fn key(&mut self, key: KeyEvent) -> Action {
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        if control && key.code == KeyCode::Char('c') {
            if self.leaving {
                return Action::Quit;
            }
            self.leaving = true;
            self.input.clear();
            self.cursor = 0;
            return Action::None;
        }
        self.leaving = false;
        let before = self.input[..self.cursor].chars().next_back();
        let after = self.input[self.cursor..].chars().next();
        let line_start = self.input[..self.cursor].rfind('\n').map_or(0, |i| i + 1);
        let line_end = self.input[self.cursor..]
            .find('\n')
            .map_or(self.input.len(), |i| self.cursor + i);
        match key.code {
            KeyCode::Enter
                if key
                    .modifiers
                    .intersects(KeyModifiers::SHIFT | KeyModifiers::ALT) =>
            {
                self.paste("\n");
            }
            KeyCode::Enter if before == Some('\\') => {
                self.cursor -= 1;
                self.input.remove(self.cursor);
                self.paste("\n");
            }
            KeyCode::Enter if !self.busy && !self.input.trim().is_empty() => {
                self.cursor = 0;
                let text = std::mem::take(&mut self.input);
                return self.submit(text);
            }
            // Ctrl+J is what some terminals send for Shift+Enter.
            KeyCode::Char('j') if control => self.paste("\n"),
            // AltGr arrives as Ctrl+Alt on Windows.
            KeyCode::Char(c) if !control || key.modifiers.contains(KeyModifiers::ALT) => {
                self.paste(c.encode_utf8(&mut [0; 4]))
            }
            KeyCode::Backspace => {
                if let Some(c) = before {
                    self.cursor -= c.len_utf8();
                    self.input.remove(self.cursor);
                }
            }
            KeyCode::Delete if after.is_some() => {
                self.input.remove(self.cursor);
            }
            KeyCode::Left => self.cursor -= before.map_or(0, char::len_utf8),
            KeyCode::Right => self.cursor += after.map_or(0, char::len_utf8),
            KeyCode::Home => self.cursor = line_start,
            KeyCode::End => self.cursor = line_end,
            KeyCode::Up if line_start > 0 => {
                let column = self.input[line_start..self.cursor].chars().count();
                let above = self.input[..line_start - 1]
                    .rfind('\n')
                    .map_or(0, |i| i + 1);
                self.cursor = column_in(&self.input, above, line_start - 1, column);
            }
            KeyCode::Down if line_end < self.input.len() => {
                let column = self.input[line_start..self.cursor].chars().count();
                let below = line_end + 1;
                let end = self.input[below..]
                    .find('\n')
                    .map_or(self.input.len(), |i| below + i);
                self.cursor = column_in(&self.input, below, end, column);
            }
            KeyCode::Esc if self.busy => return Action::Interrupt,
            _ => {}
        }
        Action::None
    }

    pub fn event(&mut self, event: Event) {
        match event {
            Event::Token { text } => {
                self.pending.push_str(&text);
                self.commit_complete();
            }
            Event::Result { truncated, .. } => {
                self.end_turn();
                if truncated {
                    let note = self.text(
                        "(resposta cortada no limite de tokens)",
                        "(answer cut at the token limit)",
                    );
                    self.finished.push(Block::Note(note.to_owned()));
                }
            }
            Event::Interrupted => {
                self.end_turn();
                let note = self.text("interrompido", "interrupted").to_owned();
                self.finished.push(Block::Note(note));
            }
            Event::Error { message } => {
                self.end_turn();
                self.finished
                    .push(Block::Note(format!("✗ {}", printable(&message))));
            }
            _ => {}
        }
    }

    fn end_turn(&mut self) {
        self.busy = false;
        if !self.pending.trim().is_empty() {
            let rest = std::mem::take(&mut self.pending);
            self.finished.push(Block::Answer(rest));
        }
        self.pending.clear();
    }

    /// Moves whole blocks out of the open text, so it stays small.
    fn commit_complete(&mut self) {
        let mut fence: Option<Fence> = None;
        // Where the last blank line ended, until what follows it is known.
        let mut blank = None;
        let (mut at, mut cut, mut lines, mut list) = (0, 0, 0, false);
        for line in self.pending.split_inclusive('\n') {
            let complete = line.ends_with('\n');
            if let Some(open) = &fence {
                if !complete {
                    break;
                }
                at += line.len();
                if open.closes(line) {
                    fence = None;
                    cut = at;
                } else {
                    lines += 1;
                }
                continue;
            }
            if line.trim().is_empty() {
                if !complete {
                    break;
                }
                at += line.len();
                blank = Some(at);
                continue;
            }
            // A list or an indented line may continue what is above the blank.
            let item = is_item(line);
            if !complete && list && line.chars().all(|c| c.is_ascii_digit()) {
                break;
            }
            if let Some(end) = blank.take()
                && !line.starts_with([' ', '\t'])
                && !(list && item)
            {
                cut = end;
                list = false;
                lines = 0;
            }
            if !complete {
                break;
            }
            list |= item;
            lines += 1;
            fence = Fence::open(line, at);
            at += line.len();
        }
        if cut > 0 {
            let done: String = self.pending.drain(..cut).collect();
            // A lone blank line would only add space on screen.
            if !done.trim().is_empty() {
                self.finished.push(Block::Answer(done));
            }
        } else if lines > MAX_OPEN_LINES {
            match fence {
                // Close this piece and reopen the fence for the rest.
                Some(Fence { start, marker }) => {
                    let header = self.pending[start..]
                        .split_inclusive('\n')
                        .next()
                        .unwrap_or_default()
                        .to_owned();
                    let done = format!("{}{marker}\n", &self.pending[..at]);
                    self.pending.replace_range(..at, &header);
                    self.finished.push(Block::Answer(done));
                }
                None => {
                    let done = self.pending.drain(..at).collect();
                    self.finished.push(Block::Answer(done));
                }
            }
        }
    }

    /// Before leaving: what was being written is kept.
    pub fn close(&mut self) {
        self.end_turn();
    }

    /// A key that arrived glued to others, as a paste does where the terminal
    /// does not mark it: there, Enter is part of the text.
    pub fn pasted_key(&mut self, key: KeyEvent) -> Action {
        if key.code == KeyCode::Enter {
            self.paste("\n");
            return Action::None;
        }
        self.key(key)
    }
}

/// An open code block: where it starts and what closes it.
struct Fence {
    start: usize,
    marker: String,
}

impl Fence {
    fn open(line: &str, start: usize) -> Option<Self> {
        let text = line.trim_start_matches(' ');
        let c = text.chars().next().filter(|c| matches!(c, '`' | '~'))?;
        let length = text.len() - text.trim_start_matches(c).len();
        // Backticks after the run make it inline code, not a fence.
        let inline = c == '`' && text[length..].contains('`');
        (line.len() - text.len() < 4 && length >= 3 && !inline).then(|| Self {
            start,
            marker: c.to_string().repeat(length),
        })
    }

    fn closes(&self, line: &str) -> bool {
        let text = line.trim();
        line.len() - line.trim_start_matches(' ').len() < 4
            && text.starts_with(&self.marker)
            && text.chars().all(|c| self.marker.starts_with(c))
    }
}

fn is_item(line: &str) -> bool {
    let after_number = line.trim_start_matches(|c: char| c.is_ascii_digit());
    match after_number.len() < line.len() {
        true => after_number.starts_with(['.', ')']),
        false => line.starts_with(['-', '*', '+']),
    }
}

/// Position of the `column`-th character of the line in `start..end`.
fn column_in(text: &str, start: usize, end: usize, column: usize) -> usize {
    text[start..end]
        .char_indices()
        .nth(column)
        .map_or(end, |(i, _)| start + i)
}
