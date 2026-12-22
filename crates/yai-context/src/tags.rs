//! What a source file defines and which names it mentions, read by tree-sitter.

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use tree_sitter::{Language, Node, Parser, Query, QueryCursor, StreamingIterator};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Definition {
    pub name: String,
    /// Zero-based.
    pub line: u32,
    /// The first line of the definition, without its body.
    pub signature: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FileTags {
    pub definitions: Vec<Definition>,
    /// Every name mentioned and how many times.
    pub names: HashMap<String, u32>,
    /// Words of comments and strings, lowercased, for matching a request.
    pub words: HashMap<String, u32>,
}

const SIGNATURE: usize = 120;

struct Grammar {
    language: Language,
    query: Query,
}

macro_rules! grammar {
    ($language:expr, $($query:expr),+) => {{
        static GRAMMAR: OnceLock<Option<Grammar>> = OnceLock::new();
        GRAMMAR
            .get_or_init(|| {
                let language = Language::new($language);
                let source = [$($query),+].join("\n");
                let query = Query::new(&language, &source).ok()?;
                Some(Grammar { language, query })
            })
            .as_ref()
    }};
}

/// C has no tags of its own that cover types and macros.
const C_TAGS: &str = r#"
(function_declarator declarator: (identifier) @name) @definition.function
(struct_specifier name: (type_identifier) @name body: (_)) @definition.class
(enum_specifier name: (type_identifier) @name body: (_)) @definition.class
(type_definition declarator: (type_identifier) @name) @definition.type
(preproc_function_def name: (identifier) @name) @definition.macro
"#;

fn grammar(extension: &str) -> Option<&'static Grammar> {
    match extension {
        "rs" => grammar!(tree_sitter_rust::LANGUAGE, tree_sitter_rust::TAGS_QUERY),
        "py" | "pyi" => grammar!(tree_sitter_python::LANGUAGE, tree_sitter_python::TAGS_QUERY),
        "js" | "jsx" | "mjs" | "cjs" => grammar!(
            tree_sitter_javascript::LANGUAGE,
            tree_sitter_javascript::TAGS_QUERY
        ),
        "ts" | "mts" | "cts" => grammar!(
            tree_sitter_typescript::LANGUAGE_TYPESCRIPT,
            tree_sitter_javascript::TAGS_QUERY,
            tree_sitter_typescript::TAGS_QUERY
        ),
        "tsx" => grammar!(
            tree_sitter_typescript::LANGUAGE_TSX,
            tree_sitter_javascript::TAGS_QUERY,
            tree_sitter_typescript::TAGS_QUERY
        ),
        "go" => grammar!(tree_sitter_go::LANGUAGE, tree_sitter_go::TAGS_QUERY),
        "java" => grammar!(tree_sitter_java::LANGUAGE, tree_sitter_java::TAGS_QUERY),
        "c" | "h" => grammar!(tree_sitter_c::LANGUAGE, C_TAGS),
        "cc" | "cpp" | "cxx" | "hpp" | "hh" => {
            grammar!(tree_sitter_cpp::LANGUAGE, tree_sitter_cpp::TAGS_QUERY)
        }
        "cs" => grammar!(
            tree_sitter_c_sharp::LANGUAGE,
            tree_sitter_c_sharp::TAGS_QUERY
        ),
        "rb" => grammar!(tree_sitter_ruby::LANGUAGE, tree_sitter_ruby::TAGS_QUERY),
        "php" => grammar!(tree_sitter_php::LANGUAGE_PHP, tree_sitter_php::TAGS_QUERY),
        _ => None,
    }
}

pub fn supported(extension: &str) -> bool {
    grammar(extension).is_some()
}

/// The words of a name or of prose: `readFile_v2` gives `read`, `file`, `v2`.
pub fn split_words(text: &str) -> impl Iterator<Item = String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut previous = ' ';
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let hump = c.is_uppercase()
            && (previous.is_lowercase()
                || previous.is_uppercase() && chars.peek().is_some_and(|n| n.is_lowercase()));
        if (!c.is_alphanumeric() || hump) && !word.is_empty() {
            words.push(std::mem::take(&mut word));
        }
        if c.is_alphanumeric() {
            word.extend(c.to_lowercase());
        }
        previous = c;
    }
    words.push(word);
    words.into_iter().filter(|w| w.chars().count() > 1)
}

/// The declaration line, cut before the body and kept short.
fn signature(source: &str, start: usize) -> String {
    let from = source[..start].rfind('\n').map_or(0, |i| i + 1);
    let line = source[from..].lines().next().unwrap_or_default();
    // A value may be a secret: only the name of what receives it is kept.
    let line = match line.find(" = ") {
        Some(at) => &line[..at],
        None => line,
    };
    let line = line.trim_end().trim_end_matches(['{', ':']).trim();
    // What is in the file is not ours: nothing that drives a terminal.
    line.chars()
        .filter(|c| !c.is_control())
        .take(SIGNATURE)
        .collect()
}

fn mentions(node: Node<'_>, source: &str, tags: &mut FileTags) {
    let mut cursor = node.walk();
    let mut stack = vec![node];
    while let Some(node) = stack.pop() {
        let kind = node.kind();
        if node.child_count() == 0 {
            let text = source.get(node.byte_range()).unwrap_or_default();
            if kind.contains("identifier") || kind == "constant" || kind == "name" {
                *tags.names.entry(text.to_owned()).or_default() += 1;
            } else if kind.contains("comment") || kind.contains("string") {
                for word in split_words(text) {
                    *tags.words.entry(word).or_default() += 1;
                }
            }
        }
        stack.extend(node.children(&mut cursor));
    }
}

/// `None` when the language is not one of ours or the file cannot be parsed.
pub fn extract(extension: &str, source: &str) -> Option<FileTags> {
    let grammar = grammar(extension)?;
    let mut parser = Parser::new();
    parser.set_language(&grammar.language).ok()?;
    let tree = parser.parse(source, None)?;
    let mut tags = FileTags::default();
    mentions(tree.root_node(), source, &mut tags);
    let names = grammar.query.capture_names();
    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(&grammar.query, tree.root_node(), source.as_bytes());
    while let Some(found) = matches.next() {
        let capture = |wanted: &str| {
            let mut all = found.captures().iter();
            all.find(|c| names[c.index as usize].starts_with(wanted))
        };
        let (Some(name), Some(definition)) = (capture("name"), capture("definition")) else {
            continue;
        };
        let text = source.get(name.node.byte_range()).unwrap_or_default();
        let line = name.node.start_position().row as u32;
        if text.is_empty() || tags.definitions.iter().any(|d| d.line == line) {
            continue;
        }
        // A doc comment may be part of the definition: the name's line is not.
        let start = definition.node.start_byte();
        let same_line = definition.node.start_position().row as u32 == line;
        let at = if same_line {
            start
        } else {
            name.node.start_byte()
        };
        tags.definitions.push(Definition {
            name: text.to_owned(),
            line,
            signature: signature(source, at),
        });
    }
    tags.definitions.sort_by_key(|d| d.line);
    Some(tags)
}
