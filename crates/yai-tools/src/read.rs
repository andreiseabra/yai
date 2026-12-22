use std::fs::File;
use std::io::{BufRead, BufReader, ErrorKind, Read};

use serde::Deserialize;

use crate::confine::Access;
use crate::{ToolError, Workspace};

const DEFAULT_LINES: usize = 200;
const MAX_LINE_CHARS: usize = 2000;
/// Keeps a page from eating the context window, whatever `limit` asks.
const MAX_OUTPUT_BYTES: usize = 32 * 1024;
/// Larger files are almost never source code, and are read whole to count lines.
pub(crate) const MAX_FILE_BYTES: u64 = 20 << 20;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ReadFile {
    path: String,
    offset: Option<usize>,
    limit: Option<usize>,
}

pub(crate) fn read_file(workspace: &Workspace, args: ReadFile) -> Result<String, ToolError> {
    let name = &args.path;
    let path = workspace.resolve(name, Access::Read)?;
    let failed = |error: std::io::Error| {
        ToolError(match error.kind() {
            ErrorKind::NotFound => {
                format!("{name} does not exist; use glob or list_dir to find the right path")
            }
            _ => format!("could not read {name}: {error}"),
        })
    };
    // Checked before opening: opening a pipe would block forever.
    let meta = std::fs::metadata(&path).map_err(failed)?;
    if meta.is_dir() {
        return Err(ToolError(format!("{name} is a directory; use list_dir")));
    }
    if !meta.is_file() {
        return Err(ToolError(format!("{name} is not a regular file")));
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err(ToolError(format!(
            "{name} is too large to read ({} MB); use grep to find the part you need",
            meta.len() >> 20
        )));
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    File::open(&path)
        .and_then(|file| file.take(MAX_FILE_BYTES).read_to_end(&mut bytes))
        .map_err(failed)?;
    if bytes.contains(&0) {
        return Err(ToolError(format!(
            "{name} is a binary file and cannot be shown"
        )));
    }

    let lines: Vec<Vec<u8>> = BufReader::new(bytes.as_slice())
        .split(b'\n')
        .collect::<Result<_, _>>()
        .map_err(failed)?;
    if lines.is_empty() {
        workspace.remember(&path, &bytes);
        return Ok("(empty file)".into());
    }
    let first = args.offset.unwrap_or(1).max(1);
    if first > lines.len() {
        return Err(ToolError(format!(
            "offset {first} is past the end: the file has {} lines",
            lines.len()
        )));
    }

    workspace.remember(&path, &bytes);
    let mut out = Vec::new();
    let mut size = 0;
    let limit = args.limit.unwrap_or(DEFAULT_LINES).max(1);
    for (number, line) in (first..).zip(lines.iter().skip(first - 1).take(limit)) {
        let shown = format!(
            "{number}: {}",
            cut(String::from_utf8_lossy(line).trim_end_matches('\r'))
        );
        if size + shown.len() > MAX_OUTPUT_BYTES && !out.is_empty() {
            break;
        }
        size += shown.len() + 1;
        out.push(shown);
    }
    let last = first + out.len() - 1;
    if last < lines.len() {
        out.push(format!(
            "(lines {first}-{last} of {}; use offset={} to continue)",
            lines.len(),
            last + 1
        ));
    }
    Ok(out.join("\n"))
}

pub(crate) fn cut(line: &str) -> String {
    match line.char_indices().nth(MAX_LINE_CHARS) {
        Some((end, _)) => format!("{}… [line cut]", &line[..end]),
        None => line.to_owned(),
    }
}
