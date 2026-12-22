//! `list_dir`, `glob` and `grep`, over the same ignore-aware walk.

use std::path::{Component, Path, PathBuf};

use globset::{GlobBuilder, GlobMatcher};
use grep_matcher::{LineTerminator, Matcher};
use grep_regex::{RegexMatcher, RegexMatcherBuilder};
use grep_searcher::sinks::Lossy;
use grep_searcher::{BinaryDetection, SearcherBuilder};
use ignore::{DirEntry, WalkBuilder};
use serde::Deserialize;

use crate::confine::{self, Access};
use crate::{ToolError, Workspace};

const MAX_ENTRIES: usize = 200;
const MAX_MATCHES: usize = 100;
const MAX_DEPTH: usize = 10;
const MAX_MATCH_CHARS: usize = 200;
/// Keeps the matches from eating the context window, however long the paths are.
const MAX_OUTPUT_BYTES: usize = 32 * 1024;
/// Longest line searched; a file with a longer one is reported as skipped.
const MAX_LINE_BYTES: usize = 8 << 20;
const MAX_SKIPPED_NAMED: usize = 5;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ListDir {
    path: String,
    depth: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Glob {
    pattern: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Grep {
    pattern: String,
    path: Option<String>,
    glob: Option<String>,
}

/// Everything under `start` that git would not ignore, in a stable order. Hidden
/// files are included, the `.git` folder is not, and links are not followed.
/// Ignore files above `base` and the user's global one do not count: the same
/// project must look the same on any machine.
pub(crate) fn walk_from(
    base: &Path,
    only: PathBuf,
    depth: Option<usize>,
) -> impl Iterator<Item = DirEntry> + use<> {
    let inside = only.clone();
    // The workspace may be the home folder itself.
    let home = confine::home();
    WalkBuilder::new(base)
        .hidden(false)
        .require_git(false)
        .parents(false)
        .git_global(false)
        .git_exclude(false)
        .max_depth(depth)
        .filter_entry(move |entry| {
            let path = entry.path();
            entry.file_name() != ".git"
                && !home
                    .as_ref()
                    .is_some_and(|home| confine::is_private(path, home))
                && (path.starts_with(&inside) || inside.starts_with(path))
        })
        .sort_by_file_path(Path::cmp)
        .build()
        .filter_map(Result::ok)
        .filter(move |entry| entry.path() != only && entry.path().starts_with(&only))
}

/// What is under `start`, honoring the ignore files between the root and it. A
/// directory that is itself ignored is walked on its own when asked for.
/// The files a user may mention: what the project does not ignore, as shown to
/// the model, up to `limit`.
pub(crate) fn files(workspace: &Workspace, limit: usize) -> Vec<String> {
    walk(&workspace.root, &workspace.root, None)
        .filter(|entry| entry.file_type().is_some_and(|kind| kind.is_file()))
        .filter(|entry| !workspace.is_denied(entry.path()))
        .take(limit)
        .map(|entry| workspace.display(entry.path()))
        .collect()
}

fn walk(root: &Path, start: &Path, depth: Option<usize>) -> Box<dyn Iterator<Item = DirEntry>> {
    let start: PathBuf = start
        .components()
        .filter(|c| *c != Component::CurDir)
        .collect();
    let below = start
        .strip_prefix(root)
        .ok()
        .filter(|rest| !rest.components().any(|c| c == Component::ParentDir));
    if let Some(levels) = below.map(|rest| rest.components().count()) {
        let target = start.clone();
        let reached = levels == 0
            || walk_from(root, root.to_owned(), Some(levels)).any(|entry| entry.path() == target);
        if reached {
            let depth = depth.map(|depth| depth + levels);
            return Box::new(walk_from(root, start, depth));
        }
    }
    Box::new(walk_from(&start, start.clone(), depth))
}

fn is_file(entry: &DirEntry) -> bool {
    entry.file_type().is_some_and(|kind| kind.is_file())
}

fn matcher(pattern: &str) -> Result<GlobMatcher, ToolError> {
    GlobBuilder::new(pattern)
        .literal_separator(true)
        .build()
        .map(|glob| glob.compile_matcher())
        .map_err(|e| ToolError(format!("invalid glob `{pattern}`: {}", e.kind())))
}

/// A pattern without `/` is about the file name, wherever it is.
fn matches(glob: &GlobMatcher, relative: &str) -> bool {
    if glob.glob().glob().contains('/') {
        glob.is_match(relative)
    } else {
        glob.is_match(relative.rsplit('/').next().unwrap_or(relative))
    }
}

pub(crate) fn list_dir(workspace: &Workspace, args: ListDir) -> Result<String, ToolError> {
    let name = &args.path;
    let start = workspace.resolve(name, Access::Read)?;
    if start.is_file() {
        return Err(ToolError(format!("{name} is a file; use read_file")));
    }
    if !start.is_dir() {
        return Err(ToolError(format!(
            "{name} does not exist; use list_dir on a parent directory"
        )));
    }
    // The walk skips what it cannot open, which would look like an empty folder.
    std::fs::read_dir(&start).map_err(|e| ToolError(format!("could not read {name}: {e}")))?;
    let depth = args.depth.unwrap_or(1).clamp(1, MAX_DEPTH);
    let mut entries = walk(&workspace.root, &start, Some(depth))
        .filter(|e| !workspace.is_denied(e.path()))
        .map(|entry| {
            let slash = if entry.path().is_dir() { "/" } else { "" };
            format!("{}{slash}", workspace.display(entry.path()))
        });
    let mut out: Vec<String> = entries.by_ref().take(MAX_ENTRIES).collect();
    let more = entries.count();
    if out.is_empty() {
        return Ok("(empty directory)".into());
    }
    if more > 0 {
        out.push(format!(
            "({more} more not shown; list a subdirectory or use glob)"
        ));
    }
    Ok(out.join("\n"))
}

pub(crate) fn glob(workspace: &Workspace, args: Glob) -> Result<String, ToolError> {
    let glob = matcher(args.pattern.trim_start_matches("./"))?;
    let mut found = walk(&workspace.root, &workspace.root, None)
        .filter(is_file)
        .filter(|entry| !workspace.is_denied(entry.path()))
        .map(|entry| workspace.display(entry.path()))
        .filter(|path| matches(&glob, path));
    let mut out: Vec<String> = found.by_ref().take(MAX_ENTRIES).collect();
    let more = found.count();
    if out.is_empty() {
        return Ok(format!("No files match `{}`.", args.pattern));
    }
    if more > 0 {
        out.push(format!("({more} more not shown; use a narrower pattern)"));
    }
    Ok(out.join("\n"))
}

pub(crate) fn grep(workspace: &Workspace, args: Grep) -> Result<String, ToolError> {
    let pattern = &args.pattern;
    let regex = RegexMatcherBuilder::new()
        .crlf(true)
        .build(pattern)
        .map_err(|e| ToolError(format!("invalid pattern `{pattern}`: {e}")))?;
    let glob = args.glob.as_deref().map(matcher).transpose()?;
    let start = match &args.path {
        Some(path) => workspace.resolve(path, Access::Read)?,
        None => workspace.root.clone(),
    };
    if !start.exists() {
        return Err(ToolError(format!(
            "{} does not exist; use glob or list_dir to find the right path",
            args.path.unwrap_or_default()
        )));
    }
    let files: Box<dyn Iterator<Item = PathBuf>> = if start.is_file() {
        Box::new(std::iter::once(start))
    } else {
        Box::new(
            walk(&workspace.root, &start, None)
                .filter(is_file)
                .map(DirEntry::into_path),
        )
    };

    let mut searcher = SearcherBuilder::new()
        .binary_detection(BinaryDetection::quit(0))
        .line_terminator(LineTerminator::crlf())
        .line_number(true)
        .heap_limit(Some(MAX_LINE_BYTES))
        .build();
    let mut out: Vec<String> = Vec::new();
    let mut size = 0;
    let mut full = false;
    let mut skipped = Vec::new();
    for file in files {
        let shown = workspace.display(&file);
        if workspace.is_denied(&file) {
            continue;
        }
        if glob.as_ref().is_some_and(|glob| !matches(glob, &shown)) {
            continue;
        }
        let sink = Lossy(|number, line| {
            let text = window(&regex, line.trim_end_matches(['\n', '\r']));
            let found = format!("{shown}:{number}: {text}");
            if out.len() == MAX_MATCHES || size + found.len() > MAX_OUTPUT_BYTES {
                full = true;
                return Ok(false);
            }
            size += found.len() + 1;
            out.push(found);
            Ok(true)
        });
        if searcher.search_path(&regex, &file, sink).is_err() {
            skipped.push(shown);
        }
        if full {
            break;
        }
    }
    if out.is_empty() {
        out.push(format!("No matches for `{pattern}`."));
    }
    if full {
        let shown = out.len();
        out.push(format!(
            "(first {shown} matches; narrow the pattern, path or glob)"
        ));
    }
    if !skipped.is_empty() {
        let more = skipped.len().saturating_sub(MAX_SKIPPED_NAMED);
        skipped.truncate(MAX_SKIPPED_NAMED);
        let tail = if more > 0 {
            format!(" and {more} more")
        } else {
            String::new()
        };
        out.push(format!(
            "(skipped, unreadable or with lines too long: {}{tail})",
            skipped.join(", ")
        ));
    }
    Ok(out.join("\n"))
}

/// The part of a long line around the first match.
pub(crate) fn window(regex: &RegexMatcher, line: &str) -> String {
    if line.chars().count() <= MAX_MATCH_CHARS {
        return line.to_owned();
    }
    let at = regex
        .find(line.as_bytes())
        .ok()
        .flatten()
        .map_or(0, |found| found.start());
    // Some text before the match, without splitting a character.
    let start = line
        .char_indices()
        .take_while(|(index, _)| *index <= at)
        .map(|(index, _)| index)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .nth(MAX_MATCH_CHARS / 4)
        .unwrap_or(0);
    let rest = &line[start..];
    let (body, after) = match rest.char_indices().nth(MAX_MATCH_CHARS) {
        Some((end, _)) => (&rest[..end], "…"),
        None => (rest, ""),
    };
    let before = if start > 0 { "…" } else { "" };
    format!("{before}{body}{after}")
}
