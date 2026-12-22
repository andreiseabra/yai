//! `search`: where something is done, asked in words (`docs/plano/03-eficiencia.md`
//! §6.3). BM25 over pieces of the files, fused with the repository map's order.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::Path;
use std::time::{Instant, SystemTime};

use serde::Deserialize;
use tantivy::collector::TopDocs;
use tantivy::query::{BooleanQuery, BoostQuery, Query, TermQuery};
use tantivy::schema::{
    Field, IndexRecordOption, STORED, STRING, Schema, TextFieldIndexing, TextOptions, Value,
};
use tantivy::{Index as Tantivy, IndexWriter, TantivyDocument, Term, doc};
use yai_context::RepoMap;

use crate::{ToolError, Workspace, search};

const MAX_FILES: usize = 20_000;
const MAX_BYTES: u64 = 512 * 1024;
/// The text kept in memory, whatever the size of the tree: PCs of 8 GB count.
const MAX_INDEXED: u64 = 150 << 20;
/// How long one refresh may read; what is left waits for the next search.
const READING: std::time::Duration = std::time::Duration::from_secs(20);
/// Lines in each indexed piece.
const PIECE: usize = 60;
/// Pieces looked at before they are grouped by file.
const PIECES: usize = 200;
const RESULTS: usize = 10;
const LINES: usize = 3;
const MAX_LINE_CHARS: usize = 160;
/// Reciprocal rank fusion (`k` of the usual formula).
const FUSION: f64 = 60.0;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Search {
    query: String,
}

struct Fields {
    path: Field,
    name: Field,
    body: Field,
    line: Field,
}

/// The workspace's words, kept in memory and refreshed by modification time.
pub(crate) struct Index {
    index: Tantivy,
    writer: IndexWriter,
    fields: Fields,
    files: HashMap<String, (Option<SystemTime>, u64)>,
    map: RepoMap,
    /// Some files were left out: an empty answer proves nothing.
    partial: bool,
}

fn failed(error: impl std::fmt::Display) -> ToolError {
    ToolError(format!("the search index failed: {error}; use grep"))
}

impl Index {
    fn new() -> Result<Self, ToolError> {
        // Words arrive already split and stemmed, on both sides.
        let words = TextOptions::default().set_indexing_options(
            TextFieldIndexing::default()
                .set_tokenizer("whitespace")
                .set_index_option(IndexRecordOption::WithFreqs),
        );
        let mut schema = Schema::builder();
        let fields = Fields {
            path: schema.add_text_field("path", STRING | STORED),
            name: schema.add_text_field("name", words.clone()),
            body: schema.add_text_field("body", words),
            line: schema.add_u64_field("line", STORED),
        };
        let index = Tantivy::create_in_ram(schema.build());
        let writer = index
            .writer_with_num_threads(1, 30_000_000)
            .map_err(failed)?;
        Ok(Self {
            index,
            writer,
            fields,
            files: HashMap::new(),
            map: RepoMap::default(),
            partial: false,
        })
    }

    /// Reads what changed; files the rules forbid never enter.
    fn refresh(&mut self, workspace: &Workspace) -> Result<(), ToolError> {
        let listed = search::files(workspace, MAX_FILES);
        // The listing is not reading: it does not spend the time below.
        let started = Instant::now();
        let mut seen = BTreeSet::new();
        let mut complete = true;
        let mut kept = 0;
        self.partial = listed.len() == MAX_FILES;
        for path in listed {
            if workspace.cancelled() {
                return Err(ToolError("interrupted".into()));
            }
            let full = workspace.root.join(&path);
            let Ok(data) = fs::symlink_metadata(&full) else {
                continue;
            };
            if !data.is_file() || data.len() > MAX_BYTES {
                continue;
            }
            if kept + data.len() > MAX_INDEXED {
                complete = false;
                continue;
            }
            kept += data.len();
            seen.insert(path.clone());
            let stamp = (data.modified().ok(), data.len());
            if self.files.get(&path) == Some(&stamp) {
                continue;
            }
            if started.elapsed() > READING {
                complete = false;
                continue;
            }
            self.forget(&path);
            self.add(&path, &full)?;
            self.files.insert(path, stamp);
        }
        let gone: Vec<String> = self
            .files
            .keys()
            .filter(|path| complete && !seen.contains(*path))
            .cloned()
            .collect();
        for path in gone {
            self.forget(&path);
            self.files.remove(&path);
        }
        self.partial |= !complete;
        self.writer.commit().map_err(failed)?;
        if workspace.cancelled() {
            return Err(ToolError("interrupted".into()));
        }
        self.map
            .update(&workspace.root, &|path| seen.contains(path));
        Ok(())
    }

    fn forget(&mut self, path: &str) {
        self.writer
            .delete_term(Term::from_field_text(self.fields.path, path));
    }

    fn add(&mut self, path: &str, full: &Path) -> Result<(), ToolError> {
        // Not text: there is nothing to look for in it.
        let Ok(text) = fs::read_to_string(full) else {
            return Ok(());
        };
        let name = yai_context::words(path).join(" ");
        let lines: Vec<&str> = text.lines().collect();
        for (i, piece) in lines.chunks(PIECE).enumerate() {
            self.writer
                .add_document(doc!(
                    self.fields.path => path,
                    self.fields.name => name.as_str(),
                    self.fields.body => yai_context::words(&piece.join("\n")).join(" "),
                    self.fields.line => (i * PIECE) as u64,
                ))
                .map_err(failed)?;
        }
        Ok(())
    }

    /// The files that best match, each with where its best piece starts.
    fn matches(&self, terms: &HashMap<String, f64>) -> Result<Vec<(String, usize)>, ToolError> {
        let mut wanted: Vec<(&String, &f64)> = terms.iter().collect();
        wanted.sort_by(|a, b| a.0.cmp(b.0));
        let mut queries: Vec<Box<dyn Query>> = Vec::new();
        for (term, weight) in wanted {
            for (field, boost) in [(self.fields.body, 1.0), (self.fields.name, 2.0)] {
                let term = Term::from_field_text(field, term);
                let found = TermQuery::new(term, IndexRecordOption::WithFreqs);
                let boosted = BoostQuery::new(Box::new(found), (boost * weight) as f32);
                queries.push(Box::new(boosted));
            }
        }
        let searcher = self.index.reader().map_err(failed)?.searcher();
        let query = BooleanQuery::union(queries);
        let found = searcher
            .search(&query, &TopDocs::with_limit(PIECES).order_by_score())
            .map_err(failed)?;
        let mut files: Vec<(String, usize)> = Vec::new();
        for (_, address) in found {
            let document: TantivyDocument = searcher.doc(address).map_err(failed)?;
            let text = |field| document.get_first(field).and_then(|v| v.as_str());
            let Some(path) = text(self.fields.path) else {
                continue;
            };
            if files.iter().any(|(seen, _)| seen == path) {
                continue;
            }
            let line = document.get_first(self.fields.line);
            let line = line.and_then(|v| v.as_u64()).unwrap_or_default();
            files.push((path.to_owned(), line as usize));
        }
        Ok(files)
    }

    /// Both orders fused: words found, and what the map says matters.
    fn search(&self, query: &str) -> Result<Vec<(String, usize)>, ToolError> {
        let terms = yai_context::terms(query);
        let lexical = self.matches(&terms)?;
        let mapped = self.map.rank(query, &[]);
        let mut scores: HashMap<&str, f64> = HashMap::new();
        for (rank, (path, _)) in lexical.iter().enumerate() {
            *scores.entry(path).or_default() += 1.0 / (FUSION + rank as f64);
        }
        for (rank, file) in mapped.iter().take(PIECES).enumerate() {
            *scores.entry(file.path).or_default() += 1.0 / (FUSION + rank as f64);
        }
        // Without one word in common there is nothing to show.
        let mut found: Vec<(&str, f64)> = scores
            .into_iter()
            .filter(|(path, _)| lexical.iter().any(|(other, _)| other == path))
            .collect();
        found.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(b.0)));
        Ok(found
            .into_iter()
            .filter_map(|(path, _)| lexical.iter().find(|(other, _)| other == path).cloned())
            .collect())
    }
}

/// The lines of a piece with the most of the words asked for, in file order.
fn best_lines(text: &str, start: usize, terms: &HashMap<String, f64>) -> Vec<(usize, String)> {
    let mut scored: Vec<(f64, usize, &str)> = text
        .lines()
        .enumerate()
        .skip(start)
        .take(PIECE)
        .filter_map(|(i, line)| {
            let words: BTreeSet<String> = yai_context::words(line).into_iter().collect();
            let score: f64 = words.iter().filter_map(|w| terms.get(w)).sum();
            (score > 0.0).then_some((score, i + 1, line))
        })
        .collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    scored.truncate(LINES);
    scored.sort_by_key(|line| line.1);
    let short = |line: &str| {
        let line = line.trim().chars().filter(|c| !c.is_control());
        line.take(MAX_LINE_CHARS).collect()
    };
    scored.into_iter().map(|(_, n, l)| (n, short(l))).collect()
}

pub(crate) fn search(workspace: &Workspace, args: Search) -> Result<String, ToolError> {
    let terms = yai_context::terms(&args.query);
    if terms.is_empty() {
        return Err(ToolError(
            "the query has no word to look for; describe what the code does".into(),
        ));
    }
    let mut kept = workspace
        .index
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let index = match kept.as_mut() {
        Some(index) => index,
        None => kept.insert(Index::new()?),
    };
    // Waiting for another search may have outlived the turn.
    if workspace.cancelled() {
        return Err(ToolError("interrupted".into()));
    }
    index.refresh(workspace)?;
    let mut out = Vec::new();
    let mut files = 0;
    for (path, start) in index.search(&args.query)? {
        // The rules may have changed since the file was indexed.
        let full = workspace.root.join(&path);
        if workspace.is_denied(&full) {
            continue;
        }
        // Since then it may have become a link, or grown, or left the folder.
        let plain =
            fs::symlink_metadata(&full).is_ok_and(|data| data.is_file() && data.len() <= MAX_BYTES);
        if !plain || crate::confine::canonical(&full).map_or(true, |real| real != full) {
            continue;
        }
        let Ok(text) = fs::read_to_string(full) else {
            continue;
        };
        let lines = best_lines(&text, start, &terms);
        match lines.is_empty() {
            true => out.push(format!("{path}: (matched by its name)")),
            false => out.extend(lines.iter().map(|(n, l)| format!("{path}:{n}: {l}"))),
        }
        files += 1;
        if files == RESULTS {
            break;
        }
    }
    if out.is_empty() {
        out.push(format!(
            "Nothing matches `{}`; try other words, or grep for an exact name.",
            args.query
        ));
    }
    if index.partial {
        out.push("(part of the files is not indexed yet; search again, or use grep)".into());
    }
    Ok(out.join("\n"))
}
