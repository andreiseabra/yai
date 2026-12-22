//! The files of a folder the user opened in the editor (roadmap 07.3): list,
//! read, save and search, confined as the agent's tools are (`confine`).
//!
//! Everything here blocks: callers run it off the async threads.

use std::cmp::Ordering;
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::PoisonError;
use std::sync::atomic::{AtomicU64, Ordering as Atomic};
use std::time::{Duration, Instant};

use grep_matcher::{LineTerminator, Matcher};
use grep_regex::RegexMatcherBuilder;
use grep_searcher::sinks::Lossy;
use grep_searcher::{BinaryDetection, SearcherBuilder};
use sha2::{Digest, Sha256};
use similar::{Algorithm, DiffOp, capture_diff_slices_deadline};
use yai_protocol::{FsEntry, FsFile, FsListing, FsMatch, FsSearchResult, LineEnding};

use crate::confine::{self, Access};
use crate::{Workspace, search};

/// The largest file the editor opens or saves.
pub const MAX_EDIT_BYTES: u64 = 5 << 20;
const BOM: &[u8] = b"\xef\xbb\xbf";
const MAX_ENTRIES: usize = 2000;
/// Entries of one folder looked at before they are sorted and cut.
const MAX_SCANNED: usize = 50_000;
const MAX_MATCHES: usize = 500;
const MAX_SEARCHED_FILES: usize = 20_000;
const MAX_QUERY_BYTES: usize = 1000;
const SEARCHING: Duration = Duration::from_secs(10);
const DIFFING: Duration = Duration::from_secs(2);

/// Why a file was not used. The `code` is part of the API.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct FileError {
    pub code: &'static str,
    pub message: String,
}

fn refuse(code: &'static str, message: impl Into<String>) -> FileError {
    FileError {
        code,
        message: message.into(),
    }
}

fn io(name: &str, error: std::io::Error) -> FileError {
    match error.kind() {
        ErrorKind::NotFound => refuse("not_found", format!("{name} does not exist")),
        kind => refuse("io", format!("could not use {name}: {kind}")),
    }
}

fn too_large(name: &str) -> FileError {
    refuse(
        "too_large",
        format!("{name} is larger than {} MB", MAX_EDIT_BYTES >> 20),
    )
}

fn version(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// A folder open in the editor.
pub struct Folder {
    workspace: Workspace,
    /// Yai's own folder: nothing in it is written, its server token never read.
    state: PathBuf,
}

impl Folder {
    pub fn open(path: &Path, state: PathBuf) -> Result<Self, FileError> {
        if !path.is_absolute() {
            return Err(refuse(
                "bad_request",
                "the folder has to be an absolute path",
            ));
        }
        let shown = path.display().to_string();
        let real = confine::canonical(path).map_err(|e| io(&shown, e))?;
        if !real.is_dir() {
            return Err(refuse("not_a_folder", "this is not a folder"));
        }
        let workspace = Workspace::new(real).checkpoints_in(state.clone());
        let state = confine::canonical(&state).unwrap_or(state);
        if confine::is_private_path(&workspace.root) || workspace.is_server_auth(&workspace.root) {
            return Err(refuse(
                "private",
                "this folder holds keys, passwords or browsing data and is never opened",
            ));
        }
        Ok(Self { workspace, state })
    }

    /// Where it is, resolved: what a terminal of this folder starts in.
    pub fn root(&self) -> &Path {
        &self.workspace.root
    }

    /// The folder's own name, for the explorer.
    pub fn name(&self) -> String {
        let root = &self.workspace.root;
        root.file_name().map_or_else(
            || root.display().to_string(),
            |n| n.to_string_lossy().into(),
        )
    }

    fn resolve(&self, path: &str, access: Access) -> Result<PathBuf, FileError> {
        let relative = Path::new(path);
        if relative.has_root() || relative.is_absolute() {
            return Err(refuse("outside", "paths are relative to the open folder"));
        }
        let found = self.workspace.resolve(path, access);
        let real = match found {
            Ok(real) => real,
            Err(_) => {
                let real = confine::real(&self.workspace.root.join(path));
                let private = real.is_some_and(|real| {
                    confine::is_private_path(&real) || self.workspace.is_server_auth(&real)
                });
                return Err(if private {
                    refuse("private", format!("{path} is private and is never used"))
                } else if access == Access::Write
                    && self.workspace.resolve(path, Access::Read).is_ok()
                {
                    protected(path)
                } else {
                    refuse("outside", format!("{path} is outside the open folder"))
                });
            }
        };
        if access == Access::Write && real.starts_with(&self.state) {
            return Err(protected(path));
        }
        Ok(real)
    }

    /// One level of `dir`, without what git would ignore. Folders come first.
    pub fn list(&self, dir: &str) -> Result<FsListing, FileError> {
        let asked = if dir.is_empty() { "." } else { dir };
        let start = self.resolve(asked, Access::Read)?;
        // The walk skips what it cannot open, which would look like an empty folder.
        fs::read_dir(&start).map_err(|e| io(asked, e))?;
        let root = &self.workspace.root;
        let below = start
            .strip_prefix(root)
            .map_or(0, |p| p.components().count());
        let mut entries: Vec<FsEntry> = search::walk_from(root, start.clone(), Some(below + 1))
            .take(MAX_SCANNED)
            .filter(|entry| !self.workspace.is_denied(entry.path()))
            .filter_map(|entry| {
                let name = entry.file_name().to_str()?;
                // Shown altered, it could not be asked for again.
                if name.chars().any(char::is_control) {
                    return None;
                }
                let kind = entry.file_type()?;
                let path = self.workspace.display(entry.path());
                let link_to_file = || {
                    self.resolve(&path, Access::Read)
                        .is_ok_and(|real| real.is_file())
                };
                if !(kind.is_dir() || kind.is_file() || (kind.is_symlink() && link_to_file())) {
                    return None;
                }
                Some(FsEntry {
                    name: name.to_owned(),
                    dir: kind.is_dir(),
                    path,
                })
            })
            .collect();
        entries.sort_by(|a, b| match b.dir.cmp(&a.dir) {
            Ordering::Equal => {
                (a.name.to_lowercase(), &a.name).cmp(&(b.name.to_lowercase(), &b.name))
            }
            order => order,
        });
        let truncated = entries.len() > MAX_ENTRIES;
        entries.truncate(MAX_ENTRIES);
        Ok(FsListing { entries, truncated })
    }

    /// The bytes of a regular file of a size the editor takes.
    fn bytes(&self, name: &str, real: &Path) -> Result<Vec<u8>, FileError> {
        // Checked before opening: opening a pipe would block forever.
        let meta = fs::metadata(real).map_err(|e| io(name, e))?;
        if !meta.is_file() {
            return Err(refuse("not_a_file", format!("{name} is not a file")));
        }
        if meta.len() > MAX_EDIT_BYTES {
            return Err(too_large(name));
        }
        let mut bytes = Vec::new();
        fs::File::open(real)
            .and_then(|file| file.take(MAX_EDIT_BYTES + 1).read_to_end(&mut bytes))
            .map_err(|e| io(name, e))?;
        if bytes.len() as u64 > MAX_EDIT_BYTES {
            return Err(too_large(name));
        }
        Ok(bytes)
    }

    fn text<'a>(name: &str, bytes: &'a [u8]) -> Result<&'a str, FileError> {
        if bytes.contains(&0) {
            return Err(refuse("binary", format!("{name} is a binary file")));
        }
        std::str::from_utf8(bytes)
            .map_err(|_| refuse("not_utf8", format!("{name} is not UTF-8 text")))
    }

    pub fn read(&self, path: &str) -> Result<FsFile, FileError> {
        let real = self.resolve(path, Access::Read)?;
        let bytes = self.bytes(path, &real)?;
        let whole = Self::text(path, &bytes)?;
        let bom = bytes.starts_with(BOM);
        let body = whole.strip_prefix('\u{feff}').unwrap_or(whole);
        Ok(FsFile {
            path: path.to_owned(),
            text: normalize(body),
            version: version(&bytes),
            line_ending: line_ending(body),
            bom,
        })
    }

    /// Saves `text` over the file read as `seen`, and only over that.
    pub fn write(&self, path: &str, text: &str, seen: &str) -> Result<String, FileError> {
        let real = self.resolve(path, Access::Write)?;
        let changed = || {
            refuse(
                "conflict",
                format!("{path} changed on disk since it was read"),
            )
        };
        let _writing = self
            .workspace
            .writing
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let before = match self.bytes(path, &real) {
            Ok(bytes) => bytes,
            // Removed, or grown past what could have been read.
            Err(error) if matches!(error.code, "not_found" | "too_large") => return Err(changed()),
            Err(error) => return Err(error),
        };
        if version(&before) != seen {
            return Err(changed());
        }
        let old = Self::text(path, &before)?;
        if text.contains('\0') {
            return Err(refuse("binary", "the text holds a zero byte"));
        }
        let body = old.strip_prefix('\u{feff}');
        let mut after = if body.is_some() {
            BOM.to_vec()
        } else {
            Vec::new()
        };
        after.extend_from_slice(restore(body.unwrap_or(old), &normalize(text)).as_bytes());
        if after.len() as u64 > MAX_EDIT_BYTES {
            return Err(too_large(path));
        }
        if after == before {
            return Ok(seen.to_owned());
        }
        if fs::metadata(&real).is_ok_and(|meta| meta.permissions().readonly()) {
            return Err(refuse("read_only", format!("{path} is read-only")));
        }
        save_over(&real, &before, &after).map_err(|error| match fs::read(&real) {
            Ok(now) if now == before => io(path, error),
            _ => changed(),
        })?;
        Ok(version(&after))
    }

    /// Saves a file that is gone, or that can no longer be read as text: asked
    /// for by name, never by an ordinary save. Text that can be read is left to
    /// [`Self::write`].
    pub fn recreate(
        &self,
        path: &str,
        text: &str,
        line_ending: LineEnding,
        bom: bool,
    ) -> Result<String, FileError> {
        let real = self.resolve(path, Access::Write)?;
        if text.contains('\0') {
            return Err(refuse("binary", "the text holds a zero byte"));
        }
        let mut after = if bom { BOM.to_vec() } else { Vec::new() };
        let end = match line_ending {
            LineEnding::Crlf => "\r\n",
            LineEnding::Cr => "\r",
            LineEnding::Lf | LineEnding::Mixed => "\n",
        };
        after.extend_from_slice(normalize(text).replace('\n', end).as_bytes());
        if after.len() as u64 > MAX_EDIT_BYTES {
            return Err(too_large(path));
        }
        let _writing = self
            .workspace
            .writing
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let readable = |bytes: &[u8]| Self::text(path, bytes).is_ok();
        match fs::symlink_metadata(&real) {
            Err(error) if error.kind() == ErrorKind::NotFound => {
                create(&real, &after).map_err(|e| io(path, e))?;
            }
            Err(error) => return Err(io(path, error)),
            Ok(meta) if !meta.is_file() => {
                return Err(refuse("not_a_file", format!("{path} is not a file")));
            }
            Ok(meta) if meta.permissions().readonly() => {
                return Err(refuse("read_only", format!("{path} is read-only")));
            }
            Ok(meta) => {
                let before = match self.bytes(path, &real) {
                    Ok(bytes) if readable(&bytes) => {
                        return Err(refuse("conflict", format!("{path} is there again")));
                    }
                    Ok(bytes) => Some(bytes),
                    Err(error) if error.code == "too_large" => None,
                    Err(error) => return Err(error),
                };
                let before = match before {
                    Some(bytes) => bytes,
                    None if meta.len() > MAX_EDIT_BYTES => {
                        fs::read(&real).map_err(|e| io(path, e))?
                    }
                    None => return Err(too_large(path)),
                };
                save_over(&real, &before, &after).map_err(|e| io(path, e))?;
            }
        }
        Ok(version(&after))
    }

    /// The lines holding `query`, ignoring case, in the files git would not ignore.
    pub fn search(&self, query: &str) -> Result<FsSearchResult, FileError> {
        let mut result = FsSearchResult {
            matches: Vec::new(),
            truncated: false,
        };
        if query.is_empty() {
            return Ok(result);
        }
        if query.len() > MAX_QUERY_BYTES || query.contains(['\n', '\r']) {
            return Err(refuse("bad_request", "search for a shorter, single line"));
        }
        let matcher = RegexMatcherBuilder::new()
            .fixed_strings(true)
            .case_insensitive(true)
            .crlf(true)
            .build(query)
            .map_err(|_| refuse("bad_request", "this cannot be searched for"))?;
        let mut searcher = SearcherBuilder::new()
            .binary_detection(BinaryDetection::quit(0))
            .line_terminator(LineTerminator::crlf())
            .line_number(true)
            .heap_limit(Some(MAX_EDIT_BYTES as usize))
            .build();
        let root = &self.workspace.root;
        let started = Instant::now();
        let files = search::walk_from(root, root.clone(), None)
            .filter(|entry| entry.file_type().is_some_and(|kind| kind.is_file()));
        for (at, entry) in files.enumerate() {
            if at == MAX_SEARCHED_FILES || started.elapsed() > SEARCHING {
                result.truncated = true;
                break;
            }
            let file = entry.path();
            if self.workspace.is_denied(file)
                || !entry.metadata().is_ok_and(|m| m.len() <= MAX_EDIT_BYTES)
            {
                continue;
            }
            let path = self.workspace.display(file);
            let found = &mut result;
            let sink = Lossy(|number, line| {
                if found.matches.len() == MAX_MATCHES {
                    found.truncated = true;
                    return Ok(false);
                }
                let line = line.trim_end_matches(['\n', '\r']);
                let before = matcher
                    .find(line.as_bytes())
                    .ok()
                    .flatten()
                    .and_then(|m| line.get(..m.start()))
                    .unwrap_or_default();
                found.matches.push(FsMatch {
                    path: path.clone(),
                    line: u32::try_from(number).unwrap_or(u32::MAX),
                    column: u32::try_from(before.encode_utf16().count() + 1).unwrap_or(u32::MAX),
                    text: search::window(&matcher, line),
                });
                Ok(true)
            });
            // A file that cannot be read has nothing to show.
            let _ = searcher.search_path(&matcher, file, sink);
            if result.truncated {
                break;
            }
        }
        Ok(result)
    }
}

/// The folder's entry is only on disk once the folder is.
fn sync_folder(folder: &Path) {
    #[cfg(unix)]
    if let Ok(folder) = fs::File::open(folder) {
        // The file is already in place: nothing is left to undo.
        let _ = folder.sync_all();
    }
    #[cfg(not(unix))]
    let _ = folder;
}

/// A file that is not there yet; one that appeared meanwhile is not touched.
fn create(real: &Path, content: &[u8]) -> std::io::Result<()> {
    let folder = real.parent().ok_or(ErrorKind::NotFound)?;
    fs::create_dir_all(folder)?;
    // A link put where a folder was would take the file elsewhere.
    if confine::canonical(folder)? != folder {
        return Err(ErrorKind::PermissionDenied.into());
    }
    let mut file = OpenOptions::new().write(true).create_new(true).open(real)?;
    if let Err(error) = file.write_all(content).and_then(|()| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(real);
        return Err(error);
    }
    sync_folder(folder);
    Ok(())
}

/// Writes beside `real` and renames over it, so a failure leaves it intact.
/// `real` was resolved by the confinement and is not followed again: if it, or
/// a folder above it, became a link since, nothing is written.
fn save_over(real: &Path, before: &[u8], content: &[u8]) -> std::io::Result<()> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let folder = real.parent().ok_or(ErrorKind::NotFound)?;
    let mut temporary = real.as_os_str().to_owned();
    temporary.push(format!(
        ".yai-{}-{}.tmp",
        std::process::id(),
        COUNTER.fetch_add(1, Atomic::Relaxed)
    ));
    let temporary = PathBuf::from(temporary);
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    // Nobody else reads it while it has not the file's own permissions.
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    // Outside the cleanup: a file that already had this name is not ours to remove.
    let mut file = options.open(&temporary)?;
    let written = (|| {
        file.write_all(content)?;
        file.set_permissions(fs::symlink_metadata(real)?.permissions())?;
        file.sync_all()?;
        drop(file);
        // Saved by someone else, or swapped for a link, since it was checked.
        let same = fs::symlink_metadata(real)?.is_file()
            && confine::canonical(folder)? == folder
            && fs::read(real)? == before;
        if !same {
            return Err(std::io::Error::other("it changed while being saved"));
        }
        fs::rename(&temporary, real)
    })();
    match written {
        Ok(()) => sync_folder(folder),
        Err(_) => {
            let _ = fs::remove_file(&temporary);
        }
    }
    written
}

fn protected(path: &str) -> FileError {
    refuse(
        "protected",
        format!("{path} is protected: .git and Yai's settings and hooks are not changed here"),
    )
}

/// Every line break as `\n`, which is all an editor keeps.
fn normalize(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// Each line of `text` with the break that ends it, empty for an unended last one.
fn lines(text: &str) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let at = rest.find(['\n', '\r']).unwrap_or(rest.len());
        let (line, tail) = rest.split_at(at);
        let width = match tail.as_bytes() {
            [b'\r', b'\n', ..] => 2,
            [] => 0,
            _ => 1,
        };
        let (end, after) = tail.split_at(width);
        out.push((line, end));
        rest = after;
    }
    out
}

fn line_ending(text: &str) -> LineEnding {
    let mut ends = lines(text)
        .into_iter()
        .map(|l| l.1)
        .filter(|e| !e.is_empty());
    let Some(first) = ends.next() else {
        return LineEnding::Lf;
    };
    match first {
        _ if ends.any(|end| end != first) => LineEnding::Mixed,
        "\r\n" => LineEnding::Crlf,
        "\r" => LineEnding::Cr,
        _ => LineEnding::Lf,
    }
}

/// `new`, which has only `\n`, with the line breaks `old` had: unchanged lines
/// keep theirs, new ones take the most common.
fn restore(old: &str, new: &str) -> String {
    let old = lines(old);
    let count = |end: &str| old.iter().filter(|l| l.1 == end).count();
    let usual = ["\n", "\r\n", "\r"]
        .into_iter()
        .rev()
        .max_by_key(|end| count(end))
        .filter(|end| count(end) > 0)
        .unwrap_or("\n");
    if old.iter().all(|l| l.1.is_empty() || l.1 == usual) {
        return new.replace('\n', usual);
    }
    let new = lines(new);
    let before: Vec<&str> = old.iter().map(|l| l.0).collect();
    let after: Vec<&str> = new.iter().map(|l| l.0).collect();
    let mut ends = vec![usual; new.len()];
    let deadline = Some(Instant::now() + DIFFING);
    for op in capture_diff_slices_deadline(Algorithm::Myers, &before, &after, deadline) {
        if matches!(op, DiffOp::Equal { .. } | DiffOp::Replace { .. }) {
            let kept = old[op.old_range()].iter().map(|l| l.1);
            for (end, was) in ends[op.new_range()].iter_mut().zip(kept) {
                if !was.is_empty() {
                    *end = was;
                }
            }
        }
    }
    let mut out = String::new();
    for ((line, broken), end) in new.into_iter().zip(ends) {
        out.push_str(line);
        if !broken.is_empty() {
            out.push_str(end);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Case {
        base: PathBuf,
        root: PathBuf,
        folder: Folder,
    }

    impl Case {
        fn new(name: &str) -> Self {
            let base =
                std::env::temp_dir().join(format!("yai-files-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&base);
            let (root, state) = (base.join("project"), base.join("state"));
            fs::create_dir_all(&root).expect("dir");
            fs::create_dir_all(state.join("server-auth")).expect("dir");
            fs::write(state.join("server-auth/1.token"), "secret").expect("token");
            let folder = Folder::open(&root, state).expect("open");
            Self { base, root, folder }
        }

        fn put(&self, path: &str, content: &[u8]) {
            let full = self.root.join(path);
            fs::create_dir_all(full.parent().expect("parent")).expect("dir");
            fs::write(full, content).expect("write");
        }

        fn code<T: std::fmt::Debug>(result: Result<T, FileError>) -> &'static str {
            result.expect_err("refused").code
        }
    }

    impl Drop for Case {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.base);
        }
    }

    #[test]
    fn listing_honors_gitignore_and_puts_folders_first() {
        let case = Case::new("list");
        for path in [
            "b.rs",
            "A.txt",
            "src/in.rs",
            "target/out",
            ".git/config",
            "x.log",
        ] {
            case.put(path, b"x");
        }
        case.put(".gitignore", b"target/\n*.log\n");
        let names = |dir: &str| -> Vec<String> {
            let listing = case.folder.list(dir).expect("list");
            listing.entries.into_iter().map(|e| e.path).collect()
        };
        assert_eq!(names(""), ["src", ".gitignore", "A.txt", "b.rs"]);
        assert_eq!(names("src"), ["src/in.rs"]);
    }

    #[test]
    fn nothing_leaves_the_folder() {
        let case = Case::new("escape");
        case.put("a.txt", b"a");
        let token = case.base.join("state/server-auth/1.token");
        for path in [
            "../state/server-auth/1.token",
            "a.txt/../../state/server-auth/1.token",
            token.to_str().expect("utf-8"),
        ] {
            let code = Case::code(case.folder.read(path));
            assert!(matches!(code, "outside" | "private"), "{path}: {code}");
            assert_ne!(Case::code(case.folder.write(path, "x", "v")), "conflict");
        }
        assert_eq!(Case::code(case.folder.list("..")), "outside");
    }

    #[cfg(unix)]
    #[test]
    fn links_out_of_the_folder_are_refused() {
        let case = Case::new("links");
        std::os::unix::fs::symlink(case.base.join("state"), case.root.join("out")).expect("link");
        std::os::unix::fs::symlink(
            case.base.join("state/server-auth/1.token"),
            case.root.join("token"),
        )
        .expect("link");
        assert!(case.folder.read("token").is_err());
        assert!(case.folder.read("out/server-auth/1.token").is_err());
        assert!(case.folder.list("out").is_err());
        assert!(case.folder.list("").expect("list").entries.is_empty());
        assert!(
            case.folder
                .search("secret")
                .expect("search")
                .matches
                .is_empty()
        );
    }

    #[test]
    fn the_token_is_never_read_even_with_the_state_folder_open() {
        let case = Case::new("token");
        let folder = Folder::open(&case.base, case.base.join("state")).expect("open");
        assert_eq!(
            Case::code(folder.read("state/server-auth/1.token")),
            "private"
        );
        assert!(folder.search("secret").expect("search").matches.is_empty());
        let auth = case.base.join("state/server-auth");
        let opened = Folder::open(&auth, case.base.join("state"));
        assert_eq!(opened.map(|_| ()).expect_err("refused").code, "private");
    }

    #[test]
    fn git_and_settings_are_not_written() {
        let case = Case::new("protected");
        case.put(".git/config", b"x");
        case.put(".yai/settings.json", b"{}");
        for path in [".git/config", ".yai/settings.json"] {
            let file = case.folder.read(path).expect("read");
            let saved = case.folder.write(path, "y", &file.version);
            assert_eq!(Case::code(saved), "protected", "{path}");
        }
    }

    #[test]
    fn saving_keeps_the_bytes_that_were_not_edited() {
        let case = Case::new("bytes");
        let samples: [&[u8]; 6] = [
            b"a\r\nb\r\n",
            b"\xef\xbb\xbfa\r\nb",
            b"a\nb\r\nc\rd\n",
            b"a\r\r",
            b"no break",
            b"",
        ];
        for original in samples {
            case.put("f", original);
            let read = case.folder.read("f").expect("read");
            assert!(!read.text.contains('\r'));
            let version = case.folder.write("f", &read.text, &read.version);
            assert_eq!(version.expect("write"), read.version);
            assert_eq!(fs::read(case.root.join("f")).expect("read"), original);
        }
        let edit = |original: &[u8], from: &str, to: &str| {
            case.put("f", original);
            let read = case.folder.read("f").expect("read");
            let text = read.text.replace(from, to);
            case.folder.write("f", &text, &read.version).expect("write");
            fs::read(case.root.join("f")).expect("read")
        };
        assert_eq!(
            edit(b"\xef\xbb\xbfa\r\nb\r\n", "a", "z\ny"),
            b"\xef\xbb\xbfz\r\ny\r\nb\r\n"
        );
        assert_eq!(edit(b"a\nb\r\nc\r\n", "c", "C"), b"a\nb\r\nC\r\n");
        assert_eq!(
            edit(b"a\nb\r\nc\r\n", "a\n", "a\nnew\n"),
            b"a\nnew\r\nb\r\nc\r\n"
        );
    }

    #[test]
    fn a_file_changed_on_disk_is_not_overwritten() {
        let case = Case::new("conflict");
        case.put("f", b"one");
        let read = case.folder.read("f").expect("read");
        case.put("f", b"two");
        assert_eq!(
            Case::code(case.folder.write("f", "mine", &read.version)),
            "conflict"
        );
        assert_eq!(fs::read(case.root.join("f")).expect("read"), b"two");
        fs::remove_file(case.root.join("f")).expect("remove");
        assert_eq!(
            Case::code(case.folder.write("f", "mine", &read.version)),
            "conflict"
        );
        assert!(!case.root.join("f").exists());
    }

    #[test]
    fn binary_large_and_other_encodings_are_refused() {
        let case = Case::new("refused");
        case.put("bin", b"a\0b");
        case.put("latin1", b"\xe9");
        case.put("big", &vec![b'a'; MAX_EDIT_BYTES as usize + 1]);
        assert_eq!(Case::code(case.folder.read("bin")), "binary");
        assert_eq!(Case::code(case.folder.read("latin1")), "not_utf8");
        assert_eq!(Case::code(case.folder.read("big")), "too_large");
        assert_eq!(Case::code(case.folder.read("none")), "not_found");
        assert_eq!(Case::code(case.folder.read("")), "not_a_file");
    }

    #[test]
    fn search_finds_lines_with_the_column_the_editor_counts() {
        let case = Case::new("search");
        case.put("src/a.rs", "x\n  // 😀 Needle (.*)\r\n".as_bytes());
        case.put("skip.log", b"needle");
        case.put(".gitignore", b"*.log\n");
        let found = case.folder.search("needle (.*)").expect("search");
        assert!(!found.truncated);
        assert_eq!(found.matches.len(), 1);
        let first = &found.matches[0];
        assert_eq!(
            (first.path.as_str(), first.line, first.column),
            ("src/a.rs", 2, 9)
        );
        assert_eq!(first.text, "  // 😀 Needle (.*)");
    }

    #[test]
    fn a_file_gone_or_no_longer_text_can_be_saved_again_on_purpose() {
        let case = Case::new("recreate");
        case.put("d/f", b"a\r\n");
        fs::remove_dir_all(case.root.join("d")).expect("remove");
        let again = |path| case.folder.recreate(path, "x\ny\n", LineEnding::Crlf, true);
        again("d/f").expect("recreate");
        assert_eq!(
            fs::read(case.root.join("d/f")).expect("read"),
            b"\xef\xbb\xbfx\r\ny\r\n"
        );
        // Text that can be read is only replaced by a write that saw it.
        assert_eq!(Case::code(again("d/f")), "conflict");
        case.put("d/f", b"a\0b");
        again("d/f").expect("over a binary file");
        assert_eq!(Case::code(again("../out")), "outside");
        assert_eq!(Case::code(again(".git/x")), "protected");
    }

    #[cfg(unix)]
    #[test]
    fn saving_keeps_the_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let case = Case::new("mode");
        case.put("run.sh", b"a\n");
        let full = case.root.join("run.sh");
        fs::set_permissions(&full, fs::Permissions::from_mode(0o754)).expect("mode");
        let read = case.folder.read("run.sh").expect("read");
        case.folder
            .write("run.sh", "b\n", &read.version)
            .expect("write");
        let mode = fs::metadata(&full).expect("meta").permissions().mode();
        assert_eq!(mode & 0o777, 0o754);
        assert_eq!(fs::read_dir(&case.root).expect("dir").count(), 1);
    }
}
