//! Markdown of an answer, parsed by the app's Rust side. Nothing in it is HTML:
//! the webview draws each piece as an element of its own.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum Block {
    Paragraph {
        inline: Vec<Inline>,
    },
    Heading {
        level: u8,
        inline: Vec<Inline>,
    },
    List {
        ordered: bool,
        /// The number of the first item of an ordered list.
        start: Option<u32>,
        items: Vec<Vec<Block>>,
    },
    Code {
        lang: Option<String>,
        text: String,
    },
    Quote {
        blocks: Vec<Block>,
    },
    Table {
        header: Vec<Vec<Inline>>,
        rows: Vec<Vec<Vec<Inline>>>,
    },
    Rule,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum Inline {
    Text { text: String },
    Code { text: String },
    Strong { inline: Vec<Inline> },
    Emphasis { inline: Vec<Inline> },
    Strike { inline: Vec<Inline> },
    Link { url: String, inline: Vec<Inline> },
    Break,
}
