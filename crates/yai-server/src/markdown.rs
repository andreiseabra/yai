//! Markdown of an answer, as blocks the app draws without reading HTML.

use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use yai_protocol::{Block, Inline};

/// Longer texts, deeper nesting or more pieces than these are shown as they are.
const BYTES: usize = 256 * 1024;
const DEPTH: usize = 24;
const PIECES: usize = 20_000;

/// What is being filled between the start and the end of a tag.
enum Open {
    Inline(Vec<Inline>, Wrap),
    Heading(u8, Vec<Inline>),
    Paragraph(Vec<Inline>),
    Code(Option<String>, String),
    /// Blocks of a quote or of a list item; `loose` holds the text of a tight
    /// item until it becomes a paragraph.
    Blocks(Vec<Block>, Vec<Inline>, bool),
    List(Option<u64>, Vec<Vec<Block>>),
    Table(Vec<Vec<Inline>>, Vec<Vec<Vec<Inline>>>),
    Row(Vec<Vec<Inline>>),
    Cell(Vec<Inline>),
    /// A tag with no shape of its own: what is inside stays where it is.
    Through,
}

enum Wrap {
    Strong,
    Emphasis,
    Strike,
    Link(String),
}

/// The blocks of `text`. Never fails: what is too much comes back unformatted.
pub fn blocks(text: &str) -> Vec<Block> {
    parse(text).unwrap_or_else(|| plain(text))
}

fn plain(text: &str) -> Vec<Block> {
    vec![Block::Paragraph {
        inline: vec![Inline::Text { text: text.into() }],
    }]
}

/// Only addresses a browser opens harmlessly stay links.
fn safe(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    ["http://", "https://", "mailto:"]
        .iter()
        .any(|scheme| lower.starts_with(scheme))
        && !url.chars().any(|c| c.is_control() || c.is_whitespace())
}

fn push_text(into: &mut Vec<Inline>, more: &str) {
    match into.last_mut() {
        Some(Inline::Text { text }) => text.push_str(more),
        _ => into.push(Inline::Text { text: more.into() }),
    }
}

struct Builder {
    root: Vec<Block>,
    stack: Vec<Open>,
}

impl Builder {
    fn inline(&mut self) -> Option<&mut Vec<Inline>> {
        let at = self
            .stack
            .iter()
            .rposition(|open| !matches!(open, Open::Through))?;
        match &mut self.stack[at] {
            Open::Inline(inline, _)
            | Open::Heading(_, inline)
            | Open::Paragraph(inline)
            | Open::Cell(inline)
            | Open::Blocks(_, inline, _) => Some(inline),
            _ => None,
        }
    }

    fn text(&mut self, text: &str) {
        if let Some(Open::Code(_, code)) = self.stack.last_mut() {
            code.push_str(text);
        } else if let Some(inline) = self.inline() {
            push_text(inline, text);
        } else {
            // Raw HTML between blocks.
            let text = text.trim_end_matches('\n');
            if !text.is_empty() {
                self.block(Block::Paragraph {
                    inline: vec![Inline::Text { text: text.into() }],
                });
            }
        }
    }

    fn add(&mut self, inline: Inline) {
        if let Some(into) = self.inline() {
            into.push(inline);
        }
    }

    fn block(&mut self, block: Block) {
        let parent = self.stack.iter_mut().rev().find_map(|open| match open {
            Open::Blocks(blocks, loose, _) => Some((blocks, loose)),
            _ => None,
        });
        match parent {
            Some((blocks, loose)) => {
                flush(blocks, loose);
                blocks.push(block);
            }
            None => self.root.push(block),
        }
    }

    fn start(&mut self, tag: Tag<'_>) {
        // A list or code inside a tight item comes after its text.
        let open = match tag {
            Tag::Paragraph => Open::Paragraph(Vec::new()),
            Tag::Heading { level, .. } => Open::Heading(level as u8, Vec::new()),
            Tag::CodeBlock(kind) => {
                let lang = match kind {
                    CodeBlockKind::Fenced(info) => {
                        info.split_whitespace().next().map(str::to_owned)
                    }
                    CodeBlockKind::Indented => None,
                };
                Open::Code(lang, String::new())
            }
            Tag::BlockQuote(_) => Open::Blocks(Vec::new(), Vec::new(), true),
            Tag::Item => Open::Blocks(Vec::new(), Vec::new(), false),
            Tag::List(start) => Open::List(start, Vec::new()),
            Tag::Table(_) => Open::Table(Vec::new(), Vec::new()),
            Tag::TableHead | Tag::TableRow => Open::Row(Vec::new()),
            Tag::TableCell => Open::Cell(Vec::new()),
            Tag::Strong => Open::Inline(Vec::new(), Wrap::Strong),
            Tag::Emphasis => Open::Inline(Vec::new(), Wrap::Emphasis),
            Tag::Strikethrough => Open::Inline(Vec::new(), Wrap::Strike),
            Tag::Link { dest_url, .. } if safe(&dest_url) => {
                Open::Inline(Vec::new(), Wrap::Link(dest_url.into_string()))
            }
            _ => Open::Through,
        };
        self.stack.push(open);
    }

    fn end(&mut self, end: TagEnd) {
        let Some(open) = self.stack.pop() else {
            return;
        };
        match open {
            Open::Through => {}
            Open::Inline(inline, wrap) => self.add(match wrap {
                Wrap::Strong => Inline::Strong { inline },
                Wrap::Emphasis => Inline::Emphasis { inline },
                Wrap::Strike => Inline::Strike { inline },
                Wrap::Link(url) => Inline::Link { url, inline },
            }),
            Open::Heading(level, inline) => self.block(Block::Heading { level, inline }),
            Open::Paragraph(inline) => self.block(Block::Paragraph { inline }),
            Open::Code(lang, mut text) => {
                if text.ends_with('\n') {
                    text.pop();
                }
                self.block(Block::Code { lang, text });
            }
            Open::Blocks(mut blocks, mut loose, quote) => {
                flush(&mut blocks, &mut loose);
                if quote {
                    self.block(Block::Quote { blocks });
                } else if let Some(Open::List(_, items)) = self.stack.last_mut() {
                    items.push(blocks);
                }
            }
            Open::List(start, items) => self.block(Block::List {
                ordered: start.is_some(),
                start: start.and_then(|n| u32::try_from(n).ok()),
                items,
            }),
            Open::Table(header, rows) => self.block(Block::Table { header, rows }),
            Open::Row(cells) => {
                if let Some(Open::Table(header, rows)) = self.stack.last_mut() {
                    match end {
                        TagEnd::TableHead => *header = cells,
                        _ => rows.push(cells),
                    }
                }
            }
            Open::Cell(inline) => {
                if let Some(Open::Row(cells)) = self.stack.last_mut() {
                    cells.push(inline);
                }
            }
        }
    }
}

fn flush(blocks: &mut Vec<Block>, loose: &mut Vec<Inline>) {
    if !loose.is_empty() {
        let inline = std::mem::take(loose);
        blocks.push(Block::Paragraph { inline });
    }
}

fn parse(text: &str) -> Option<Vec<Block>> {
    if text.len() > BYTES {
        return None;
    }
    let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH;
    let mut builder = Builder {
        root: Vec::new(),
        stack: Vec::new(),
    };
    for (count, event) in Parser::new_ext(text, options).enumerate() {
        if count >= PIECES || builder.stack.len() > DEPTH {
            return None;
        }
        match event {
            Event::Start(tag) => {
                // Text of a tight item goes before the block that follows it.
                if matches!(tag, Tag::List(_) | Tag::CodeBlock(_) | Tag::BlockQuote(_))
                    && let Some(Open::Blocks(blocks, loose, _)) = builder.stack.last_mut()
                {
                    flush(blocks, loose);
                }
                builder.start(tag);
            }
            Event::End(end) => builder.end(end),
            Event::Text(text) | Event::Html(text) | Event::InlineHtml(text) => builder.text(&text),
            Event::Code(text) => builder.add(Inline::Code { text: text.into() }),
            // As typed: models end lines of a list or an address with one newline.
            Event::SoftBreak | Event::HardBreak => builder.add(Inline::Break),
            Event::Rule => builder.block(Block::Rule),
            _ => {}
        }
    }
    Some(builder.root)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn of(text: &str) -> serde_json::Value {
        serde_json::to_value(blocks(text)).expect("json")
    }

    fn said(text: &str) -> serde_json::Value {
        json!({"type": "text", "text": text})
    }

    fn paragraph(text: &str) -> serde_json::Value {
        json!({"type": "paragraph", "inline": [said(text)]})
    }

    #[test]
    fn the_usual_pieces_of_an_answer() {
        assert_eq!(
            of("## T **b** *i* ~~s~~ `c`"),
            json!([{"type": "heading", "level": 2, "inline": [
                said("T "), {"type": "strong", "inline": [said("b")]}, said(" "),
                {"type": "emphasis", "inline": [said("i")]}, said(" "),
                {"type": "strike", "inline": [said("s")]}, said(" "),
                {"type": "code", "text": "c"}]}])
        );
        assert_eq!(
            of("3. um\n   - dois\n4. três"),
            json!([{"type": "list", "ordered": true, "start": 3, "items": [
                [paragraph("um"), {"type": "list", "ordered": false, "start": null,
                    "items": [[paragraph("dois")]]}],
                [paragraph("três")]]}])
        );
        assert_eq!(
            of("```rust\nfn a() {}\n```\n\n> q\n\n---"),
            json!([{"type": "code", "lang": "rust", "text": "fn a() {}"},
                {"type": "quote", "blocks": [paragraph("q")]}, {"type": "rule"}])
        );
        assert_eq!(
            of("|a|b|\n|-|-|\n|1|2|"),
            json!([{"type": "table", "header": [[said("a")], [said("b")]],
                "rows": [[[said("1")], [said("2")]]]}])
        );
        assert_eq!(
            of("um  \ndois\ntrês"),
            json!([{"type": "paragraph",
                "inline": [said("um"), {"type": "break"}, said("dois"), {"type": "break"}, said("três")]}])
        );
    }

    #[test]
    fn html_is_text_and_only_web_links_are_links() {
        assert_eq!(
            of("<script>x()</script>"),
            json!([paragraph("<script>x()</script>")])
        );
        assert_eq!(of("a <b>b</b>"), json!([paragraph("a <b>b</b>")]));
        assert_eq!(
            of("[a](https://x.dev) [b](javascript:alert(1)) ![c](file:///etc/passwd)"),
            json!([{"type": "paragraph", "inline": [
                {"type": "link", "url": "https://x.dev", "inline": [said("a")]},
                said(" b c")]}])
        );
    }

    #[test]
    fn too_much_comes_back_as_it_is() {
        for text in [
            "> ".repeat(200),
            "a".repeat(BYTES + 1),
            "*a* ".repeat(10_000),
        ] {
            assert_eq!(blocks(&text), plain(&text));
        }
    }
}
