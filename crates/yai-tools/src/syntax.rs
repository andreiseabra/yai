//! Refuses edits that would break a file the parser understood.

use std::path::Path;

use tree_sitter::{Language, Node, Parser};

fn language(path: &Path) -> Option<Language> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match extension.as_str() {
        "rs" => tree_sitter_rust::LANGUAGE.into(),
        "py" => tree_sitter_python::LANGUAGE.into(),
        "js" | "jsx" | "mjs" | "cjs" => tree_sitter_javascript::LANGUAGE.into(),
        "ts" | "mts" | "cts" => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
        "tsx" => tree_sitter_typescript::LANGUAGE_TSX.into(),
        "json" => tree_sitter_json::LANGUAGE.into(),
        _ => return None,
    })
}

/// The lines (from 0) where the parser could not make sense of the text.
fn errors(language: &Language, json: bool, text: &str) -> Option<Vec<usize>> {
    let mut parser = Parser::new();
    parser.set_language(language).ok()?;
    let tree = parser.parse(text, None)?;
    let root = tree.root_node();
    let mut rows = Vec::new();
    let mut pending: Vec<Node> = vec![root];
    // An explicit stack: deeply nested files would overflow a recursive walk.
    while let Some(node) = pending.pop() {
        if node.is_error() || node.is_missing() {
            rows.push(node.start_position().row);
        }
        if node.has_error() {
            let mut cursor = node.walk();
            pending.extend(node.children(&mut cursor));
        }
    }
    if json {
        // The grammar takes several values in a row; a JSON file holds one.
        let mut cursor = root.walk();
        let values = root
            .named_children(&mut cursor)
            .filter(|node| !node.is_extra() && !node.is_error());
        rows.extend(values.skip(1).map(|node| node.start_position().row));
    }
    rows.sort_unstable();
    Some(rows)
}

/// The line (from 0) where `after` has an error that `before` did not.
pub(crate) fn new_error(path: &Path, before: &str, after: &str) -> Option<usize> {
    let language = language(path)?;
    let json = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("json"));
    let old = errors(&language, json, before)?;
    let new = errors(&language, json, after)?;
    if new.len() <= old.len() {
        return None;
    }
    // Point at a line that was not already among the broken ones.
    let line = |text: &str, row: usize| text.lines().nth(row).map(str::to_owned);
    let known: Vec<_> = old.iter().map(|&row| line(before, row)).collect();
    new.iter()
        .copied()
        .find(|&row| !known.contains(&line(after, row)))
        .or_else(|| new.first().copied())
}
