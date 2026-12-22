use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    /// Of the task as it is meant to be run by default.
    language: String,
    category: String,
    difficulty: String,
    timeout_secs: u64,
    prompt: BTreeMap<String, String>,
}

#[derive(Debug, Clone)]
pub struct Task {
    pub id: String,
    pub folder: PathBuf,
    pub language: String,
    pub category: String,
    pub difficulty: String,
    pub timeout_secs: u64,
    prompt: BTreeMap<String, String>,
}

impl Task {
    /// The request in `language`, or in the task's own.
    pub fn prompt<'a>(&'a self, language: Option<&str>) -> (&'a str, &'a str) {
        let found = language.and_then(|wanted| self.prompt.get_key_value(wanted));
        let (language, prompt) = found
            .or_else(|| self.prompt.get_key_value(&self.language))
            .map_or(("", ""), |(l, p)| (l.as_str(), p.as_str()));
        (language, prompt)
    }
}

fn read(folder: &Path) -> Result<Task, String> {
    let id = folder
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("the folder has no name")?
        .to_owned();
    let failed = |why: String| format!("task `{id}`: {why}");
    let text = fs::read_to_string(folder.join("task.toml")).map_err(|e| failed(e.to_string()))?;
    let file: File = toml::from_str(&text).map_err(|e| failed(e.to_string()))?;
    if !file.prompt.contains_key(&file.language) {
        return Err(failed("there is no prompt in its language".into()));
    }
    if !folder.join("repo").is_dir() || !folder.join("verify.sh").is_file() {
        return Err(failed("needs `repo/` and `verify.sh`".into()));
    }
    Ok(Task {
        id,
        folder: folder.to_owned(),
        language: file.language,
        category: file.category,
        difficulty: file.difficulty,
        timeout_secs: file.timeout_secs,
        prompt: file.prompt,
    })
}

/// The tasks under `folder`, by name; `filter` keeps those whose id has it.
pub fn load(folder: &Path, filter: Option<&str>) -> Result<Vec<Task>, String> {
    let entries = fs::read_dir(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let mut folders: Vec<PathBuf> = entries
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| path.join("task.toml").is_file())
        .filter(|path| {
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
            filter.is_none_or(|wanted| name.is_some_and(|n| n.contains(wanted)))
        })
        .collect();
    folders.sort();
    folders.iter().map(|path| read(path)).collect()
}
