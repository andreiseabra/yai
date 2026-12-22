//! The map of a repository (`docs/plano/03-eficiencia.md` §6.2): the files that
//! matter for a request, with the signatures they define.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Instant, UNIX_EPOCH};

use petgraph::graph::DiGraph;
use petgraph::visit::EdgeRef;
use serde::{Deserialize, Serialize};

use crate::tags::{self, FileTags, split_words};

const GLOSSARY: &str = include_str!("../../../resources/glossary.pt-en.tsv");

const MAX_FILES: usize = 5000;
/// How long one walk may take, whatever it finds.
const WALKING: std::time::Duration = std::time::Duration::from_secs(5);
/// Changed with what is extracted: an older cache is built again.
const VERSION: u32 = 2;
const MAX_BYTES: u64 = 512 * 1024;
/// How long one build may spend parsing; the cache keeps what was done.
const PARSING: std::time::Duration = std::time::Duration::from_secs(3);
/// A name defined in more files than this says nothing about any of them.
const AMBIGUOUS: usize = 4;
/// How much of the rank flows along references; the rest stays on the focus.
const DAMPING: f64 = 0.35;
const TOLERANCE: f64 = 1e-9;

/// Words of a request that match too much to mean anything.
const COMMON: &[&str] = &[
    "the", "and", "for", "with", "when", "that", "this", "from", "into", "how", "why", "what",
    "where", "which", "does", "are", "is", "it", "of", "to", "in", "on", "an", "as", "be", "if",
    "not", "fix", "add", "make", "change", "please", "file", "code", "de", "do", "da", "que",
    "para", "com", "um", "uma", "os", "as", "em", "no", "na", "ao", "se", "por", "como", "onde",
    "quando", "corrija", "adicione", "faz", "feito", "está", "são",
];

#[derive(Serialize, Deserialize)]
struct Entry {
    modified: u128,
    size: u64,
    tags: FileTags,
}

/// The repository as last seen. Files are read again only when they change.
#[derive(Default, Serialize, Deserialize)]
pub struct RepoMap {
    version: u32,
    files: HashMap<String, Entry>,
}

struct Walked {
    seen: HashSet<String>,
    parsed: usize,
    complete: bool,
}

pub struct Ranked<'a> {
    /// Relative to the root, with `/`.
    pub path: &'a str,
    pub score: f64,
}

fn fold(word: &str) -> String {
    word.chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' => 'a',
            'é' | 'ê' => 'e',
            'í' => 'i',
            'ó' | 'ô' | 'õ' => 'o',
            'ú' | 'ü' => 'u',
            'ç' => 'c',
            other => other,
        })
        .collect()
}

/// Cheap and the same on both sides, so that `retries` finds `retry`.
fn stem(word: &str) -> String {
    let mut word = fold(word);
    for (suffix, with) in [("ies", "y"), ("ing", ""), ("ed", ""), ("es", ""), ("s", "")] {
        if word.len() > suffix.len() + 3 && word.ends_with(suffix) {
            word.truncate(word.len() - suffix.len());
            word.push_str(with);
            break;
        }
    }
    if word.len() > 4 && word.ends_with('e') {
        word.pop();
    }
    word
}

/// Names and prose as the words that are compared: split and stemmed.
pub fn words(text: &str) -> Vec<String> {
    split_words(text).map(|w| stem(&w)).collect()
}

/// The words to look for in code, and how much each one counts: those of the
/// request that say something, with the Portuguese ones put as code puts them.
pub fn terms(request: &str) -> HashMap<String, f64> {
    let glossary: HashMap<&str, &str> = GLOSSARY
        .lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| line.split_once('\t'))
        .collect();
    let mut terms = HashMap::new();
    for word in split_words(request) {
        let folded = fold(&word);
        if COMMON.contains(&word.as_str()) {
            continue;
        }
        let singular = folded.strip_suffix('s').unwrap_or(&folded);
        match glossary
            .get(folded.as_str())
            .or_else(|| glossary.get(singular))
        {
            Some(meanings) => {
                for meaning in meanings.split_whitespace() {
                    terms.insert(stem(meaning), 0.7);
                }
            }
            None => {
                terms.insert(stem(&word), 1.0);
            }
        }
    }
    terms
}

/// The words of one file, weighted by where they appear.
fn document(path: &str, tags: &FileTags) -> HashMap<String, f64> {
    let mut words: HashMap<String, f64> = HashMap::new();
    let mut add = |word: String, weight: f64| *words.entry(stem(&word)).or_default() += weight;
    for word in split_words(path) {
        add(word, 8.0);
    }
    for definition in &tags.definitions {
        split_words(&definition.name).for_each(|w| add(w, 3.0));
    }
    for (name, count) in &tags.names {
        split_words(name).for_each(|w| add(w, 0.2 * f64::from(*count)));
    }
    for (word, count) in &tags.words {
        add(word.clone(), 0.5 * f64::from(*count));
    }
    words
}

/// Tests are rarely what is asked about.
fn is_test(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    path.split('/')
        .any(|part| matches!(part, "test" | "tests" | "__tests__" | "spec"))
        || name.starts_with("test_")
        || name.contains(".test.")
        || name.contains(".spec.")
        || name.contains("_test.")
}

impl RepoMap {
    /// The map kept at `cache`, or an empty one.
    pub fn load(cache: &Path) -> Self {
        fs::read(cache)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .filter(|map: &Self| map.version == VERSION)
            .unwrap_or_default()
    }

    pub fn save(&self, cache: &Path) -> std::io::Result<()> {
        if let Some(folder) = cache.parent() {
            fs::create_dir_all(folder)?;
        }
        // Written aside and renamed, for its owner only: two sessions may save.
        let aside = cache.with_extension(format!("{}.tmp", std::process::id()));
        let mut options = fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        std::io::Write::write_all(&mut options.open(&aside)?, &serde_json::to_vec(self)?)?;
        fs::rename(aside, cache)
    }

    /// Reads what changed under `root`. Ignored files, links and what
    /// `allowed` refuses stay out. Returns how many files were parsed.
    pub fn update(&mut self, root: &Path, allowed: &dyn Fn(&str) -> bool) -> usize {
        self.version = VERSION;
        // In a repository the rules above the folder count, as they do for git.
        // Should they leave nothing, the project itself is what was opened.
        let in_git = root.ancestors().any(|folder| folder.join(".git").exists());
        let mut walked = self.walk(root, allowed, in_git);
        if in_git && walked.seen.is_empty() {
            walked = self.walk(root, allowed, false);
        }
        // Cut short, what was not visited is not known to be gone.
        if walked.complete {
            self.files.retain(|path, _| walked.seen.contains(path));
        }
        self.files.retain(|path, _| allowed(path));
        walked.parsed
    }

    fn walk(&mut self, root: &Path, allowed: &dyn Fn(&str) -> bool, parents: bool) -> Walked {
        let started = Instant::now();
        let mut walked = Walked {
            seen: HashSet::new(),
            parsed: 0,
            complete: true,
        };
        let walk = ignore::WalkBuilder::new(root)
            .require_git(false)
            .follow_links(false)
            .parents(parents)
            .sort_by_file_name(std::cmp::Ord::cmp)
            .filter_entry(|entry| {
                let name = entry.file_name().to_str().unwrap_or_default();
                !matches!(name, "node_modules" | "target" | "vendor" | "__pycache__")
            })
            .build();
        for entry in walk.filter_map(Result::ok) {
            if walked.seen.len() >= MAX_FILES || started.elapsed() > WALKING {
                walked.complete = false;
                break;
            }
            let path: PathBuf = entry.into_path();
            let extension = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or_default();
            if !tags::supported(extension) {
                continue;
            }
            let Ok(data) = fs::symlink_metadata(&path) else {
                continue;
            };
            if !data.is_file() || data.len() > MAX_BYTES {
                continue;
            }
            let Ok(relative) = path.strip_prefix(root) else {
                continue;
            };
            let relative = relative.to_string_lossy().replace('\\', "/");
            // A name could write lines of its own into the map.
            if relative.chars().any(|c| c.is_control() || c == '<') || !allowed(&relative) {
                continue;
            }
            let modified = data
                .modified()
                .ok()
                .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_nanos());
            walked.seen.insert(relative.clone());
            let same = |e: &Entry| e.modified == modified && e.size == data.len();
            if self.files.get(&relative).is_some_and(same) || started.elapsed() > PARSING {
                continue;
            }
            let Ok(source) = fs::read_to_string(&path) else {
                continue;
            };
            if let Some(tags) = tags::extract(extension, &source) {
                walked.parsed += 1;
                let size = data.len();
                self.files.insert(
                    relative,
                    Entry {
                        modified,
                        size,
                        tags,
                    },
                );
            }
        }
        walked
    }

    /// Personalised PageRank over "mentions a name defined there", starting
    /// from the files that match the request. Most relevant first.
    pub fn rank(&self, request: &str, focus: &[String]) -> Vec<Ranked<'_>> {
        let mut paths: Vec<&str> = self.files.keys().map(String::as_str).collect();
        paths.sort_unstable();
        let count = paths.len();
        if count == 0 {
            return Vec::new();
        }
        let lexical = self.matches(&paths, request);

        let mut definers: HashMap<&str, Vec<usize>> = HashMap::new();
        for (i, path) in paths.iter().enumerate() {
            for definition in &self.files[*path].tags.definitions {
                let files = definers.entry(&definition.name).or_default();
                if files.last() != Some(&i) {
                    files.push(i);
                }
            }
        }
        let mut graph: DiGraph<(), f64> = DiGraph::new();
        let nodes: Vec<_> = paths.iter().map(|_| graph.add_node(())).collect();
        for (from, path) in paths.iter().enumerate() {
            let mut edges: HashMap<usize, f64> = HashMap::new();
            for (name, times) in &self.files[*path].tags.names {
                let Some(files) = definers.get(name.as_str()) else {
                    continue;
                };
                if name.len() < 3 || files.len() > AMBIGUOUS {
                    continue;
                }
                for &to in files.iter().filter(|&&to| to != from) {
                    *edges.entry(to).or_default() += f64::from(*times).sqrt() / files.len() as f64;
                }
            }
            let mut edges: Vec<_> = edges.into_iter().collect();
            edges.sort_by_key(|edge| edge.0);
            for (to, weight) in edges {
                graph.add_edge(nodes[from], nodes[to], weight);
            }
        }

        let total: f64 = lexical.iter().sum();
        let mut start: Vec<f64> = match total > 0.0 {
            true => lexical.iter().map(|score| score / total).collect(),
            false => vec![1.0 / count as f64; count],
        };
        let focused: Vec<usize> = (0..count)
            .filter(|&i| focus.iter().any(|f| f == paths[i]))
            .collect();
        if !focused.is_empty() {
            start.iter_mut().for_each(|p| *p *= 0.5);
            for &i in &focused {
                start[i] += 0.5 / focused.len() as f64;
            }
        }

        let outgoing: Vec<f64> = nodes
            .iter()
            .map(|&node| graph.edges(node).map(|edge| *edge.weight()).sum())
            .collect();
        let mut rank = start.clone();
        for _ in 0..100 {
            // What a file with no references holds goes back to the focus.
            let stuck: f64 = (0..count)
                .filter(|&i| outgoing[i] == 0.0)
                .map(|i| rank[i])
                .sum();
            let mut next: Vec<f64> = start
                .iter()
                .map(|p| (1.0 - DAMPING + DAMPING * stuck) * p)
                .collect();
            for (from, &node) in nodes.iter().enumerate() {
                for edge in graph.edges(node) {
                    let share = edge.weight() / outgoing[from];
                    next[edge.target().index()] += DAMPING * rank[from] * share;
                }
            }
            let moved: f64 = next.iter().zip(&rank).map(|(a, b)| (a - b).abs()).sum();
            rank = next;
            if moved < TOLERANCE {
                break;
            }
        }
        let mut ranked: Vec<Ranked<'_>> = paths
            .iter()
            .zip(rank)
            .map(|(path, score)| {
                let score = if is_test(path) { score * 0.2 } else { score };
                Ranked { path, score }
            })
            .collect();
        ranked.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.path.cmp(b.path)));
        ranked
    }

    /// BM25 of the request against each file.
    fn matches(&self, paths: &[&str], request: &str) -> Vec<f64> {
        let terms = terms(request);
        let documents: Vec<HashMap<String, f64>> = paths
            .iter()
            .map(|path| document(path, &self.files[*path].tags))
            .collect();
        let lengths: Vec<f64> = documents.iter().map(|d| d.values().sum()).collect();
        let average = lengths.iter().sum::<f64>() / paths.len() as f64;
        let mut scores = vec![0.0; paths.len()];
        for (term, weight) in &terms {
            let having = documents.iter().filter(|d| d.contains_key(term)).count() as f64;
            let rare = ((paths.len() as f64 - having + 0.5) / (having + 0.5) + 1.0).ln();
            for (i, document) in documents.iter().enumerate() {
                let found = document.get(term).copied().unwrap_or_default();
                let long = 1.2 * (0.25 + 0.75 * lengths[i] / average.max(1.0));
                scores[i] += weight * rare * found * 2.2 / (found + long);
            }
        }
        // Squared: the good matches should hold the rank, not the many weak ones.
        scores.iter().map(|s| s * s).collect()
    }

    /// The map as text, in about `budget` tokens: the best files first, each
    /// with as many of its signatures as fit.
    pub fn render(&self, request: &str, focus: &[String], budget: usize) -> String {
        // About four characters to a token, in code.
        let mut left = budget.saturating_mul(4);
        let wanted = terms(request);
        let mut map = String::new();
        for file in self.rank(request, focus) {
            let tags = &self.files[file.path].tags;
            let heading = format!("{}:\n", file.path);
            if heading.len() >= left {
                break;
            }
            left -= heading.len();
            map.push_str(&heading);
            // What the request names goes first, then the order of the file.
            let mut definitions: Vec<_> = tags.definitions.iter().collect();
            definitions.sort_by_key(|d| {
                let named = split_words(&d.name).any(|w| wanted.contains_key(&stem(&w)));
                (!named, d.line)
            });
            definitions.truncate(8);
            definitions.sort_by_key(|d| d.line);
            for definition in definitions {
                let line = format!("  {}\n", definition.signature);
                if line.len() >= left {
                    break;
                }
                left -= line.len();
                map.push_str(&line);
            }
        }
        map
    }
}
