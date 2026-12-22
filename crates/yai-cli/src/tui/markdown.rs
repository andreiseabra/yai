//! Markdown to terminal lines, already wrapped to the width.

use std::sync::LazyLock;

use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use syntect::parsing::{ParseState, ScopeStack, SyntaxSet};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use super::theme;

static SYNTAXES: LazyLock<SyntaxSet> = LazyLock::new(SyntaxSet::load_defaults_newlines);

/// Model output is untrusted: keep it from driving the terminal.
pub fn printable(text: &str) -> String {
    text.replace('\t', "    ")
        .replace(|c: char| c.is_control() && c != '\n', "?")
}

/// For what the user approves: a character that draws nothing or reorders the
/// line is spelled out, or it would run without having been seen.
pub fn visible(text: &str) -> String {
    let mut out = String::new();
    for c in printable(text).chars() {
        let blank = matches!(c, '\u{3164}' | '\u{ffa0}' | '\u{2800}');
        if c != '\n' && (c.width() == Some(0) || blank) {
            out.extend(c.escape_unicode());
        } else {
            out.push(c);
        }
    }
    out
}

#[derive(Default)]
struct Writer {
    width: usize,
    lines: Vec<Line<'static>>,
    spans: Vec<Span<'static>>,
    used: usize,
    styles: Vec<Style>,
    lists: Vec<Option<u64>>,
    /// Address of the open link and the text shown for it.
    link: Option<(String, String)>,
    cell: usize,
}

impl Writer {
    fn style(&self) -> Style {
        self.styles
            .iter()
            .fold(Style::new(), |all, one| all.patch(*one))
    }

    fn end_line(&mut self) {
        self.lines.push(Line::from(std::mem::take(&mut self.spans)));
        self.used = 0;
    }

    fn close(&mut self) {
        if !self.spans.is_empty() {
            self.end_line();
        }
    }

    /// Between blocks, one empty line.
    fn gap(&mut self) {
        self.close();
        if self.lines.last().is_some_and(|l| !l.spans.is_empty()) {
            self.lines.push(Line::default());
        }
    }

    /// Breaks at spaces; a word wider than the line breaks anywhere.
    fn push(&mut self, text: &str, style: Style) {
        for word in text.split_inclusive(' ') {
            let width = word.trim_end().width();
            if self.used > 0 && width <= self.width && self.used + width > self.width {
                self.end_line();
            }
            let mut piece = String::new();
            // By grapheme, as the screen measures them.
            for c in word.graphemes(true) {
                let w = c.width();
                if self.used + w > self.width {
                    if c == " " {
                        continue;
                    }
                    self.add(std::mem::take(&mut piece), style);
                    self.end_line();
                }
                if w <= self.width {
                    piece.push_str(c);
                    self.used += w;
                }
            }
            self.add(piece, style);
        }
    }

    fn add(&mut self, text: String, style: Style) {
        if text.is_empty() {
            return;
        }
        match self.spans.last_mut() {
            Some(last) if last.style == style => last.content.to_mut().push_str(&text),
            _ => self.spans.push(Span::styled(text, style)),
        }
    }

    fn code_block(&mut self, language: &str, code: &str) {
        let syntax = SYNTAXES
            .find_syntax_by_token(language)
            .unwrap_or_else(|| SYNTAXES.find_syntax_plain_text());
        let mut state = ParseState::new(syntax);
        let mut stack = ScopeStack::new();
        for line in code.split_inclusive('\n') {
            let line_end = format!("{}\n", line.trim_end_matches('\n'));
            let ops = state.parse_line(&line_end, &SYNTAXES).unwrap_or_default();
            let mut from = 0;
            let ends = ops.into_iter().map(|(at, op)| (at, Some(op)));
            for (to, op) in ends.chain([(line_end.len(), None)]) {
                let text = line_end.get(from..to).unwrap_or_default();
                let style = stack.scopes.iter().fold(theme::code(), |all, scope| {
                    all.patch(theme::syntax(&scope.build_string()))
                });
                self.push(text.trim_end_matches('\n'), style);
                from = to;
                // An operation the stack cannot apply only loses highlighting.
                if let Some(op) = op {
                    let _ = stack.apply(&op);
                }
            }
            self.end_line();
        }
    }
}

pub fn render(source: &str, width: u16) -> Vec<Line<'static>> {
    let source = printable(source);
    let mut out = Writer {
        width: usize::from(width.max(1)),
        ..Writer::default()
    };
    let mut code: Option<(String, String)> = None;
    for event in Parser::new_ext(
        &source,
        Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES,
    ) {
        match event {
            Event::Start(Tag::CodeBlock(kind)) => {
                out.gap();
                let language = match kind {
                    CodeBlockKind::Fenced(info) => info.to_string(),
                    CodeBlockKind::Indented => String::new(),
                };
                code = Some((language, String::new()));
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some((language, text)) = code.take() {
                    out.code_block(language.split([' ', ',']).next().unwrap_or(""), &text);
                }
            }
            Event::Text(text) | Event::Html(text) | Event::InlineHtml(text) => match &mut code {
                Some((_, all)) => all.push_str(&text),
                None => {
                    if let Some((_, shown)) = &mut out.link {
                        shown.push_str(&text);
                    }
                    let style = out.style();
                    for (i, line) in text.trim_end_matches('\n').split('\n').enumerate() {
                        if i > 0 {
                            out.end_line();
                        }
                        out.push(line, style);
                    }
                }
            },
            Event::Code(text) => {
                let style = out.style().patch(theme::inline_code());
                out.push(&format!("`{text}`"), style);
            }
            Event::SoftBreak => {
                let style = out.style();
                out.push(" ", style);
            }
            Event::HardBreak => out.end_line(),
            Event::Rule => {
                out.gap();
                out.push(&"─".repeat(out.width), theme::muted());
                out.close();
            }
            Event::Start(Tag::Paragraph) if out.lists.is_empty() => out.gap(),
            Event::Start(Tag::Heading { .. }) => {
                out.gap();
                out.styles.push(theme::heading());
            }
            Event::Start(Tag::List(first)) => {
                if out.lists.is_empty() {
                    out.gap();
                }
                out.lists.push(first);
            }
            Event::End(TagEnd::List(_)) => {
                out.lists.pop();
            }
            Event::Start(Tag::Item) => {
                out.close();
                let depth = out.lists.len().saturating_sub(1);
                let marker = match out.lists.last_mut() {
                    Some(Some(n)) => {
                        *n += 1;
                        format!("{}. ", *n - 1)
                    }
                    _ => "• ".to_owned(),
                };
                out.push(&format!("{}{marker}", "  ".repeat(depth)), theme::muted());
            }
            Event::End(TagEnd::Item) => out.close(),
            Event::Start(Tag::Emphasis) => out.styles.push(theme::emphasis()),
            Event::Start(Tag::Strong) => out.styles.push(theme::strong()),
            Event::Start(Tag::Strikethrough) => out.styles.push(theme::muted()),
            Event::End(TagEnd::Heading(_)) => {
                out.styles.pop();
                out.close();
            }
            Event::End(TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough) => {
                out.styles.pop();
            }
            Event::End(TagEnd::Paragraph) => out.close(),
            Event::Start(Tag::Link { dest_url, .. }) => {
                out.link = Some((dest_url.into_string(), String::new()));
            }
            // Where it leads is part of the answer.
            Event::End(TagEnd::Link) => {
                if let Some((url, shown)) = out.link.take()
                    && url != shown
                {
                    out.push(&format!(" ({url})"), theme::muted());
                }
            }
            Event::Start(Tag::Table(_)) => out.gap(),
            Event::Start(Tag::TableHead | Tag::TableRow) => out.cell = 0,
            Event::Start(Tag::TableCell) => {
                if out.cell > 0 {
                    out.push(" │ ", theme::muted());
                }
                out.cell += 1;
            }
            Event::End(TagEnd::TableHead | TagEnd::TableRow) => out.close(),
            _ => {}
        }
    }
    out.close();
    out.lines
}
