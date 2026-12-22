//! `edit_file` and `write_file` (`docs/plano/04-agente.md` §4).

use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::PoisonError;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::Deserialize;

use crate::confine::Access;
use crate::read::{MAX_FILE_BYTES, cut};
use similar::TextDiff;
use std::time::Duration;

use crate::{ToolError, Workspace, checkpoint, syntax};

const CLOSEST: usize = 3;
const REGION_LINES: usize = 6;
/// Searching for look-alikes compares every window, so huge inputs are trimmed.
const COMPARED_LINES: usize = 20;
const COMPARED_CHARS: usize = 200;
const BOM: &str = "\u{feff}";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct EditFile {
    path: String,
    old_string: String,
    new_string: String,
    #[serde(default)]
    replace_all: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WriteFile {
    path: String,
    content: String,
}

fn failed(name: &str, error: std::io::Error) -> ToolError {
    ToolError(format!("could not change {name}: {error}"))
}

/// The text of an existing file, or `None` if there is none.
fn existing(name: &str, path: &Path) -> Result<Option<String>, ToolError> {
    let meta = match fs::metadata(path) {
        Ok(meta) => meta,
        // Writing through a dangling link would replace the link with a file.
        Err(error) if error.kind() == ErrorKind::NotFound && path.is_symlink() => {
            return Err(ToolError(format!(
                "{name} is a link to a file that does not exist"
            )));
        }
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(failed(name, error)),
    };
    if meta.is_dir() {
        return Err(ToolError(format!("{name} is a directory")));
    }
    if !meta.is_file() {
        return Err(ToolError(format!("{name} is not a regular file")));
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err(ToolError(format!("{name} is too large to edit")));
    }
    // A rename would silently get around this protection.
    if meta.permissions().readonly() {
        return Err(ToolError(format!(
            "{name} is read-only; ask the user before changing it"
        )));
    }
    let bytes = fs::read(path).map_err(|e| failed(name, e))?;
    match String::from_utf8(bytes) {
        Ok(text) if !text.contains('\0') => Ok(Some(text)),
        // Rewriting it as text would corrupt whatever is not UTF-8.
        _ => Err(ToolError(format!(
            "{name} is a binary file or not UTF-8, and cannot be edited"
        ))),
    }
}

/// Writes beside the target and renames over it, so a failure leaves it intact.
/// The new file does not keep hard links, the owner or extended attributes.
pub(crate) fn replace(
    path: &Path,
    before: Option<&str>,
    content: &[u8],
    mode: Option<u32>,
) -> std::io::Result<()> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    // Through a link, so the link stays a link.
    let target = path.canonicalize().unwrap_or_else(|_| path.to_owned());
    if let Some(folder) = target.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut temporary = target.clone().into_os_string();
    temporary.push(format!(
        ".yai-{}-{}.tmp",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let temporary = PathBuf::from(temporary);
    // Outside the cleanup: a file that already had this name is not ours to remove.
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)?;
    let written = (|| {
        file.write_all(content)?;
        file.sync_all()?;
        if let Ok(meta) = fs::metadata(&target) {
            file.set_permissions(meta.permissions())?;
        } else {
            // A file being brought back gets the permissions it had.
            #[cfg(unix)]
            if let Some(mode) = mode {
                use std::os::unix::fs::PermissionsExt;
                file.set_permissions(fs::Permissions::from_mode(mode))?;
            }
            #[cfg(not(unix))]
            let _ = mode;
        }
        drop(file);
        // The user may have saved the file since it was checked.
        if before.is_some_and(|before| !fs::read(&target).is_ok_and(|now| now == before.as_bytes()))
        {
            return Err(std::io::Error::other("it changed while being edited"));
        }
        fs::rename(&temporary, &target)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    written
}

/// Checks the syntax, writes and remembers the new content.
fn save(
    workspace: &Workspace,
    name: &str,
    path: &Path,
    before: Option<&str>,
    after: &str,
) -> Result<(), ToolError> {
    if let Some(line) = syntax::new_error(path, before.unwrap_or_default(), after) {
        let around: Vec<String> = after
            .lines()
            .enumerate()
            .skip(line.saturating_sub(2))
            .take(5)
            .map(|(number, text)| format!("{}: {}", number + 1, cut(text)))
            .collect();
        return Err(ToolError(format!(
            "not saved: the change would break the syntax of {name} near line {}:\n{}",
            line + 1,
            around.join("\n")
        )));
    }
    if workspace.cancelled() {
        return Err(ToolError("not saved: interrupted by the user".into()));
    }
    let no_copy = |e| ToolError(format!("not saved: could not keep a copy of {name}: {e}"));
    let copies = workspace.copies().map_err(no_copy)?;
    // Held until written, so an undo elsewhere cannot run in between.
    let _lock = checkpoint::lock(&copies).map_err(no_copy)?;
    // The wait for the lock may have been long.
    if workspace.cancelled() {
        return Err(ToolError("not saved: interrupted by the user".into()));
    }
    let id = checkpoint::record(
        &copies,
        &workspace.session,
        &workspace.root,
        path,
        before,
        after,
    )
    .map_err(no_copy)?;
    if let Err(error) = replace(path, before, after.as_bytes(), None) {
        // Nothing changed, so there is nothing to undo.
        let _ = checkpoint::discard(&copies, id);
        return Err(failed(name, error));
    }
    workspace.remember(path, after.as_bytes());
    *workspace
        .diff
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some(unified(before.unwrap_or_default(), after));
    Ok(())
}

/// Changed lines with three of context. Minified files have lines of megabytes,
/// so both each line and the whole are cut.
fn unified(before: &str, after: &str) -> String {
    const MAX_LINES: usize = 200;
    const MAX_BYTES: usize = 16 * 1024;
    // A file too large for a quick comparison is compared roughly.
    let diff = TextDiff::configure()
        .timeout(Duration::from_millis(500))
        .diff_lines(before, after)
        .unified_diff()
        .context_radius(3)
        .to_string();
    let total = diff.lines().count();
    let mut shown = String::new();
    let mut lines = 0;
    for line in diff.lines().take(MAX_LINES) {
        if shown.len() >= MAX_BYTES {
            break;
        }
        shown.push_str(&cut(line));
        shown.push('\n');
        lines += 1;
    }
    if total > lines {
        shown.push_str(&format!("… (+{})", total - lines));
    }
    shown.trim_end().to_owned()
}

pub(crate) fn write_file(workspace: &Workspace, args: WriteFile) -> Result<String, ToolError> {
    let name = &args.path;
    let path = workspace.resolve(name, Access::Write)?;
    let _writing = workspace
        .writing
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let before = existing(name, &path)?;
    if let Some(before) = &before {
        workspace.check_seen(name, &path, before.as_bytes())?;
    }
    // Keep what the file had and the model does not write: the BOM and CRLF.
    let mut content = args.content.clone();
    if let Some(before) = &before {
        if before.contains("\r\n") {
            content = content.replace("\r\n", "\n").replace('\n', "\r\n");
        }
        if before.starts_with(BOM) && !content.starts_with(BOM) {
            content.insert_str(0, BOM);
        }
    }
    save(workspace, name, &path, before.as_deref(), &content)?;
    let verb = if before.is_some() {
        "Overwrote"
    } else {
        "Created"
    };
    Ok(format!(
        "{verb} {name} ({} lines).",
        args.content.lines().count()
    ))
}

pub(crate) fn edit_file(workspace: &Workspace, args: EditFile) -> Result<String, ToolError> {
    let name = &args.path;
    let path = workspace.resolve(name, Access::Write)?;
    let _writing = workspace
        .writing
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let Some(whole) = existing(name, &path)? else {
        return Err(ToolError(format!(
            "{name} does not exist; use write_file to create it"
        )));
    };
    workspace.check_seen(name, &path, whole.as_bytes())?;
    // Matching ignores the BOM; it is put back when saving.
    let (bom, before) = match whole.strip_prefix(BOM) {
        Some(rest) => (BOM, rest),
        None => ("", whole.as_str()),
    };
    if args.old_string.is_empty() {
        return Err(ToolError(
            "old_string is empty; use write_file to create or replace a file".into(),
        ));
    }
    // The model writes `\n`; a Windows file keeps its own line endings.
    let crlf = before.contains("\r\n");
    let local = |text: &str| {
        let text = text.replace("\r\n", "\n");
        if crlf {
            text.replace('\n', "\r\n")
        } else {
            text
        }
    };
    let (old, new) = (local(&args.old_string), local(&args.new_string));
    if old == new {
        return Err(ToolError(
            "old_string and new_string are the same; nothing to change".into(),
        ));
    }

    let mut found: Vec<usize> = before.match_indices(&old).map(|(at, _)| at).collect();
    // Whole lines copied with too little indentation also match exactly, but the
    // lines that follow in new_string would end up misaligned.
    if let [at] = found[..]
        && short_of_indentation(before, at, &old, &new)
    {
        found.clear();
    }
    let line_of = |at: usize| before[..at].matches('\n').count() + 1;
    let (after, message) = match found[..] {
        [] => {
            let (after, line) = loosely(name, before, &old, &new)?;
            let message = format!(
                "Edited {name}: 1 replacement at line {line}. old_string differed only in \
                 whitespace; the indentation of the file was kept."
            );
            (after, message)
        }
        [at] => (
            before.replacen(&old, &new, 1),
            format!("Edited {name}: 1 replacement at line {}.", line_of(at)),
        ),
        [first, ..] if args.replace_all => (
            before.replace(&old, &new),
            format!(
                "Edited {name}: {} replacements, first at line {}.",
                found.len(),
                line_of(first)
            ),
        ),
        _ => {
            let lines: Vec<String> = found
                .iter()
                .take(10)
                .map(|&at| line_of(at).to_string())
                .collect();
            return Err(ToolError(format!(
                "old_string appears {} times (lines {}); include more surrounding text or set \
                 replace_all",
                found.len(),
                lines.join(", ")
            )));
        }
    };
    save(
        workspace,
        name,
        &path,
        Some(&whole),
        &format!("{bom}{after}"),
    )?;
    Ok(message)
}

/// Whether `old`, found at `at`, is whole lines that start inside the indentation.
fn short_of_indentation(before: &str, at: usize, old: &str, new: &str) -> bool {
    let line_start = before[..at].rfind('\n').map_or(0, |end| end + 1);
    let missed = &before[line_start..at];
    let end = at + old.len();
    let whole =
        old.ends_with('\n') || before[end..].starts_with(['\r', '\n']) || end == before.len();
    old.starts_with([' ', '\t'])
        && !missed.is_empty()
        && missed.trim().is_empty()
        && whole
        && new.trim_end().contains('\n')
}

fn indent(line: &str) -> &str {
    &line[..line.len() - line.trim_start().len()]
}

fn gcd(a: usize, b: usize) -> usize {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// How the indentation the model wrote maps onto the file's: `base` characters
/// there are `ours` here, and every `step` beyond that is one `unit`.
struct Indentation<'a> {
    base: usize,
    step: usize,
    ours: &'a str,
    unit: String,
}

impl<'a> Indentation<'a> {
    /// `None` when the lines are not nested the way the model wrote them.
    fn of(file: &[&'a str], wanted: &[&str], new: &str, tabs: bool) -> Option<Self> {
        let pairs: Vec<(usize, &str)> = wanted
            .iter()
            .zip(file)
            .filter(|(wanted, _)| !wanted.trim().is_empty())
            .map(|(wanted, line)| (indent(wanted).len(), indent(line)))
            .collect();
        let &(base, ours) = pairs.iter().min_by_key(|(width, _)| *width)?;
        let step = wanted
            .iter()
            .copied()
            .chain(new.lines())
            .filter(|line| !line.trim().is_empty())
            .fold(0, |step, line| gcd(indent(line).len().abs_diff(base), step));
        let step = if step == 0 { 4 } else { step };
        let mut unit: Option<String> = None;
        for &(width, theirs) in &pairs {
            let levels = (width - base) / step;
            if levels == 0 {
                if theirs != ours {
                    return None;
                }
                continue;
            }
            let extra = theirs.strip_prefix(ours)?;
            let one = extra.get(..extra.len() / levels)?;
            if one.is_empty()
                || one.repeat(levels) != extra
                || unit.as_deref().is_some_and(|unit| unit != one)
            {
                return None;
            }
            unit = Some(one.to_owned());
        }
        let unit = unit.unwrap_or_else(|| if tabs { "\t".into() } else { " ".repeat(step) });
        Some(Self {
            base,
            step,
            ours,
            unit,
        })
    }

    fn apply(&self, line: &str) -> String {
        let width = indent(line).len();
        let text = line.trim_start();
        if width >= self.base {
            let extra = width - self.base;
            let levels = self.unit.repeat(extra / self.step);
            format!(
                "{}{levels}{}{text}",
                self.ours,
                " ".repeat(extra % self.step)
            )
        } else {
            let levels = (self.base - width).div_ceil(self.step);
            let keep = self.ours.len().saturating_sub(levels * self.unit.len());
            format!("{}{text}", &self.ours[..keep])
        }
    }
}

/// Matches whole lines ignoring indentation and trailing spaces, as long as they
/// are nested the same way. Returns the new text and the line replaced.
fn loosely(name: &str, before: &str, old: &str, new: &str) -> Result<(String, usize), ToolError> {
    let lines: Vec<&str> = before.split_inclusive('\n').collect();
    let wanted: Vec<&str> = old.lines().collect();
    let tabs = lines.iter().any(|line| line.starts_with('\t'));
    let places: Vec<(usize, Indentation)> = if wanted.iter().all(|line| line.trim().is_empty()) {
        Vec::new()
    } else {
        lines
            .windows(wanted.len())
            .enumerate()
            .filter(|(_, window)| {
                window
                    .iter()
                    .zip(&wanted)
                    .all(|(a, b)| a.trim() == b.trim())
            })
            .filter_map(|(start, window)| {
                Some((start, Indentation::of(window, &wanted, new, tabs)?))
            })
            .collect()
    };
    let [(start, indentation)] = &places[..] else {
        return Err(ToolError(if places.is_empty() {
            format!(
                "old_string was not found in {name}. Closest lines:\n{}",
                closest(&lines, &wanted)
            )
        } else {
            format!(
                "old_string matches {} places when whitespace is ignored; include more \
                 surrounding text",
                places.len()
            )
        }));
    };
    let start = *start;

    let newline = if before.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let shifted: Vec<String> = new
        .lines()
        .map(|line| {
            if line.trim().is_empty() {
                String::new()
            } else {
                indentation.apply(line)
            }
        })
        .collect();
    let mut replacement = shifted.join(newline);
    let end = start + wanted.len();
    if !replacement.is_empty() && lines[end - 1].ends_with('\n') {
        replacement.push_str(newline);
    }
    let after = lines[..start].concat() + &replacement + &lines[end..].concat();
    Ok((after, start + 1))
}

/// The pairs of neighboring characters of a line, sorted.
fn pairs(line: &str) -> Vec<(char, char)> {
    let chars: Vec<char> = line.trim().chars().take(COMPARED_CHARS).collect();
    let mut pairs: Vec<(char, char)> = chars.windows(2).map(|w| (w[0], w[1])).collect();
    pairs.sort_unstable();
    pairs
}

/// Pairs in common, from 0 to 1.
fn similarity(a: &[(char, char)], b: &[(char, char)]) -> f32 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let (mut i, mut j, mut shared) = (0, 0, 0);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => {
                shared += 1;
                i += 1;
                j += 1;
            }
        }
    }
    2.0 * shared as f32 / (a.len() + b.len()) as f32
}

/// The regions that look most like what was asked for, with line numbers.
fn closest(lines: &[&str], wanted: &[&str]) -> String {
    let wanted: Vec<_> = wanted
        .iter()
        .take(COMPARED_LINES)
        .map(|line| pairs(line))
        .collect();
    let size = wanted.len().clamp(1, lines.len().max(1));
    let known: Vec<_> = lines.iter().map(|line| pairs(line)).collect();
    let mut scored: Vec<(f32, usize)> = known
        .windows(size)
        .enumerate()
        .map(|(start, window)| {
            let score = window
                .iter()
                .zip(&wanted)
                .map(|(a, b)| similarity(a, b))
                .sum();
            (score, start)
        })
        .collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));

    let mut chosen: Vec<usize> = Vec::new();
    for (_, start) in scored {
        if chosen.iter().all(|&other| start.abs_diff(other) >= size) {
            chosen.push(start);
            if chosen.len() == CLOSEST {
                break;
            }
        }
    }
    chosen.sort_unstable();
    chosen
        .into_iter()
        .map(|start| {
            let shown: Vec<String> = lines[start..]
                .iter()
                .take(size.min(REGION_LINES))
                .zip(start + 1..)
                .map(|(line, number)| format!("{number}: {}", cut(line.trim_end())))
                .collect();
            shown.join("\n")
        })
        .collect::<Vec<_>>()
        .join("\n---\n")
}
