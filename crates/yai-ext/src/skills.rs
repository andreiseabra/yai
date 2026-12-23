//! Skills in the open Agent Skills format (agentskills.io): a folder with a
//! `SKILL.md`. Only name and description go to the model up front; the rest is
//! read when the skill is used (`docs/plano/04-agente.md` §8).
//!
//! A skill is text and files from someone else: nothing here runs any of it, and
//! reading stays inside the skill's folder.

use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::Deserialize;

/// Limits of the specification.
const NAME: usize = 64;
const DESCRIPTION: usize = 1024;
/// Recommended size of `SKILL.md`, above which small models suffer.
const LINES: usize = 500;
const CHARS: usize = 20_000;
/// Most read from one file of a skill.
const FILE: u64 = 100_000;
const FILES: usize = 100;
/// Bounds on what a hostile folder can make us do.
const FRONT: usize = 8_000;
const SKILLS: usize = 200;
const LISTED: usize = 24_000;
const VISITED: usize = 1_000;
/// Most of one file given to the model.
const GIVEN: usize = 40_000;

macro_rules! builtin {
    ($name:literal) => {
        (
            $name,
            include_str!(concat!(
                "../../../resources/skills/",
                $name,
                "/SKILL.pt-BR.md"
            )),
            include_str!(concat!("../../../resources/skills/", $name, "/SKILL.en.md")),
        )
    };
}

/// The skills that come inside Yai, in Portuguese and English.
const BUILTIN: [(&str, &str, &str); 6] = [
    builtin!("arquitetura-de-software"),
    builtin!("criar-servidor-mcp"),
    builtin!("criar-skill"),
    builtin!("plano-de-implementacao"),
    builtin!("revisao-de-codigo"),
    builtin!("testes"),
];

#[derive(Debug, thiserror::Error)]
pub enum SkillError {
    #[error("there is no skill `{0}`")]
    Unknown(String),
    #[error("`{0}` is not a text file of this skill")]
    File(String),
}

#[derive(Debug, Clone)]
pub struct Skill {
    pub name: String,
    pub description: String,
    /// The real folder.
    pub dir: PathBuf,
    /// It came with the project, not from the user.
    pub of_project: bool,
    /// The `SKILL.md` in Portuguese and English of one that comes inside Yai.
    builtin: Option<(&'static str, &'static str)>,
}

#[derive(Deserialize)]
struct Front {
    name: String,
    description: String,
}

#[derive(Debug, Default, Clone)]
pub struct Skills {
    skills: BTreeMap<String, Skill>,
    problems: Vec<String>,
}

/// Where skills are looked for, the user's first. A project's must stay inside
/// the project, since it came with it.
pub fn folders(home: &Path, root: &Path) -> Vec<(PathBuf, Option<PathBuf>)> {
    vec![
        (home.join("skills"), None),
        (root.join(".yai/skills"), Some(root.to_owned())),
    ]
}

pub(crate) fn text_of(path: &Path) -> Option<String> {
    // Opening a pipe would wait for ever.
    if !fs::metadata(path).ok()?.is_file() {
        return None;
    }
    let file = fs::File::open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut text = String::new();
    file.take(FILE + 1).read_to_string(&mut text).ok()?;
    (text.len() as u64 <= FILE).then_some(text)
}

/// Control, format, invisible and direction characters: what can make the
/// screen differ from what is there. The same set the app writes out.
fn disguises(c: char) -> bool {
    c.is_control()
        || matches!(
            u32::from(c),
            0xad | 0x34f
                | 0x600..=0x605
                | 0x61c
                | 0x6dd
                | 0x70f
                | 0x890..=0x891
                | 0x8e2
                | 0x115f..=0x1160
                | 0x17b4..=0x17b5
                | 0x180b..=0x180f
                | 0x200b..=0x200f
                | 0x2028..=0x202e
                | 0x2060..=0x206f
                | 0x3164
                | 0xfe00..=0xfe0f
                | 0xfeff
                | 0xffa0
                | 0xfff0..=0xfffb
                | 0x110bd
                | 0x110cd
                | 0x13430..=0x1343f
                | 0x1bca0..=0x1bca3
                | 0x1d173..=0x1d17a
                | 0xe0000..=0xe0fff
        )
}

/// Without what cannot be seen or reorders what is.
pub fn visible(text: &str) -> String {
    text.chars()
        .map(|c| if disguises(c) { ' ' } else { c })
        .collect()
}

/// Whether Yai comes with a skill of this name.
pub fn is_builtin_name(name: &str) -> bool {
    BUILTIN.iter().any(|(builtin, ..)| *builtin == name)
}

fn cut(mut text: String) -> String {
    if text.len() > GIVEN {
        let mut end = GIVEN;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        text.push_str("\n[cut here: the file is too long to give whole]");
    }
    text
}

/// The frontmatter and what follows it.
pub(crate) fn split(text: &str) -> Option<(&str, &str)> {
    let rest = text.trim_start_matches('\u{feff}').strip_prefix("---")?;
    let rest = rest
        .strip_prefix('\n')
        .or_else(|| rest.strip_prefix("\r\n"))?;
    let mut at = 0;
    for line in rest.split_inclusive('\n') {
        if line.trim_end() == "---" {
            return Some((&rest[..at], &rest[at + line.len()..]));
        }
        at += line.len();
    }
    None
}

pub(crate) fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= NAME
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !name.starts_with('-')
        && !name.ends_with('-')
        && !name.contains("--")
}

/// `folder` is the name the folder must have, when it is already in place.
/// The description of a built-in `SKILL.md`.
fn described(text: &str) -> String {
    split(text)
        .and_then(|(front, _)| serde_yaml_ng::from_str::<Front>(front).ok())
        .map(|front| front.description)
        .unwrap_or_default()
}

fn parse(dir: &Path, folder: Option<&str>) -> Result<(Skill, bool), String> {
    let text = text_of(&dir.join("SKILL.md")).ok_or("SKILL.md cannot be read or is too large")?;
    let (front, _) = split(&text).ok_or("SKILL.md has no frontmatter between `---` lines")?;
    if front.len() > FRONT {
        return Err("the frontmatter is too large".into());
    }
    let front: Front =
        serde_yaml_ng::from_str(front).map_err(|error| format!("invalid frontmatter: {error}"))?;
    if !valid_name(&front.name) {
        return Err("the name must be lowercase letters, digits and single hyphens".into());
    }
    if folder.is_some_and(|folder| front.name != folder) {
        return Err("the name must be that of the folder".into());
    }
    // One line, whatever was written: it goes into a list.
    let description = visible(&front.description);
    let description = description.split_whitespace().collect::<Vec<_>>().join(" ");
    if description.is_empty() || description.chars().count() > DESCRIPTION {
        return Err("the description must have from 1 to 1024 characters".into());
    }
    let long = text.lines().count() > LINES || text.len() > CHARS;
    let skill = Skill {
        name: front.name,
        description,
        dir: dir.to_owned(),
        of_project: false,
        builtin: None,
    };
    Ok((skill, long))
}

/// The name, the description and `allowed-tools` of the skill in `dir`.
pub(crate) fn header(dir: &Path) -> Result<(String, String, Option<String>), String> {
    let (skill, _) = parse(dir, None)?;
    let text = text_of(&dir.join("SKILL.md")).unwrap_or_default();
    let tools = split(&text)
        .and_then(|(front, _)| serde_yaml_ng::from_str::<serde_yaml_ng::Value>(front).ok())
        .and_then(|front| {
            let value = front.get("allowed-tools")?;
            let text = serde_yaml_ng::to_string(value).ok()?;
            let text = visible(&text)
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            // Long enough to be read, not to push the rest off the screen.
            Some(match text.char_indices().nth(300) {
                Some((end, _)) => format!("{}…", &text[..end]),
                None => text,
            })
        });
    Ok((skill.name, skill.description, tools))
}

/// The files that come with a skill, links left out.
fn files(root: &Path, dir: &Path, depth: usize, left: &mut usize, found: &mut Vec<String>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.filter_map(Result::ok).take(*left).collect();
    *left -= entries.len();
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        if found.len() >= FILES {
            return;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if kind.is_dir() && depth > 0 {
            files(root, &path, depth - 1, left, found);
        } else if kind.is_file()
            && let Ok(relative) = path.strip_prefix(root)
            && relative != Path::new("SKILL.md")
        {
            let name = relative.to_string_lossy().replace('\\', "/");
            // A name with a line break would forge lines of the answer.
            if visible(&name) == name {
                found.push(name);
            }
        }
    }
}

impl Skill {
    /// It comes inside Yai.
    pub fn is_builtin(&self) -> bool {
        self.builtin.is_some()
    }
}

impl Skills {
    pub fn iter(&self) -> impl Iterator<Item = &Skill> {
        self.skills.values()
    }

    /// Reads what is in each folder. An earlier one wins a repeated name.
    pub fn discover(folders: &[(PathBuf, Option<PathBuf>)]) -> Self {
        let mut found = Self::default();
        for (folder, inside) in folders {
            // A project's skills are below its own folder of skills, which is
            // inside it: a link may not make a skill of anything else.
            let below = match inside {
                None => None,
                Some(root) => match (root.canonicalize(), folder.canonicalize()) {
                    (Ok(root), Ok(real)) if real.starts_with(&root) => Some(real),
                    _ => continue,
                },
            };
            let Ok(entries) = fs::read_dir(folder) else {
                continue;
            };
            let mut entries: Vec<_> = entries.filter_map(Result::ok).collect();
            entries.sort_by_key(fs::DirEntry::file_name);
            for entry in entries {
                let name = visible(&entry.file_name().to_string_lossy());
                let Ok(dir) = entry.path().canonicalize() else {
                    continue;
                };
                if !dir.join("SKILL.md").exists() {
                    continue;
                }
                if below
                    .as_ref()
                    .is_some_and(|below| !dir.starts_with(below) || dir == *below)
                {
                    found
                        .problems
                        .push(format!("{name}: it points outside the project's skills"));
                    continue;
                }
                if found.skills.len() >= SKILLS {
                    found.problems.push(format!("{name}: too many skills"));
                    break;
                }
                match parse(&dir, Some(&name)) {
                    Err(problem) => found.problems.push(format!("{name}: {problem}")),
                    Ok((mut skill, long)) => {
                        skill.of_project = below.is_some();
                        if found.skills.contains_key(&skill.name) {
                            found
                                .problems
                                .push(format!("another skill named `{name}` comes first"));
                            continue;
                        }
                        if long {
                            found.problems.push(format!(
                                "{name}: SKILL.md is over {LINES} lines or about 5000 tokens"
                            ));
                        }
                        found.skills.insert(skill.name.clone(), skill);
                    }
                }
            }
        }
        found
    }

    /// Adds the skills that come inside Yai. One of the user's or the project's
    /// with the same name stays in its place.
    pub fn with_builtins(mut self) -> Self {
        for (name, portuguese, english) in BUILTIN {
            self.skills.entry(name.to_owned()).or_insert_with(|| Skill {
                name: name.to_owned(),
                description: described(portuguese),
                dir: PathBuf::new(),
                of_project: false,
                builtin: Some((portuguese, english)),
            });
        }
        self
    }

    pub fn is_empty(&self) -> bool {
        self.skills.is_empty()
    }

    pub fn names(&self) -> Vec<&str> {
        self.skills.keys().map(String::as_str).collect()
    }

    pub fn problems(&self) -> &[String] {
        &self.problems
    }

    /// One line per skill, for the system prompt.
    pub fn list(&self) -> String {
        self.list_in(true)
    }

    /// The same, with the built-in ones in Portuguese or English.
    pub fn list_in(&self, portuguese: bool) -> String {
        let mut list = String::new();
        for skill in self.skills.values() {
            let from = if skill.of_project { " (project)" } else { "" };
            let description = match skill.builtin {
                Some((_, english)) if !portuguese => described(english),
                _ => skill.description.clone(),
            };
            let line = format!("- {}{from}: {description}", skill.name);
            if list.len() + line.len() > LISTED {
                list.push_str("\n[more skills not listed]");
                break;
            }
            if !list.is_empty() {
                list.push('\n');
            }
            list.push_str(&line);
        }
        list
    }

    /// The instructions of a skill, or one of the files that come with it.
    pub fn activate(&self, name: &str, file: Option<&str>) -> Result<String, SkillError> {
        self.activate_unless(name, file, |_| false)
    }

    /// Like `activate`, leaving unread what `denied` says the rules keep.
    pub fn activate_unless(
        &self,
        name: &str,
        file: Option<&str>,
        denied: impl Fn(&Path) -> bool,
    ) -> Result<String, SkillError> {
        self.activate_in(name, file, true, denied)
    }

    /// `activate_unless`, with the built-in ones in Portuguese or English.
    pub fn activate_in(
        &self,
        name: &str,
        file: Option<&str>,
        portuguese: bool,
        denied: impl Fn(&Path) -> bool,
    ) -> Result<String, SkillError> {
        let skill = self
            .skills
            .get(name)
            .ok_or_else(|| SkillError::Unknown(name.to_owned()))?;
        if let Some((pt, en)) = skill.builtin {
            if let Some(file) = file {
                return Err(SkillError::File(file.to_owned()));
            }
            let text = if portuguese { pt } else { en };
            let body = split(text).map_or(text, |(_, body)| body);
            return Ok(format!("Skill `{name}`\n\n{}\n", body.trim()));
        }
        if let Some(file) = file {
            let refused = || SkillError::File(file.to_owned());
            // Links and `..` are followed before looking where it ends.
            let path = skill.dir.join(file).canonicalize().map_err(|_| refused())?;
            if !path.starts_with(&skill.dir) || denied(&path) {
                return Err(refused());
            }
            return text_of(&path).map(cut).ok_or_else(refused);
        }
        let unknown = || SkillError::File("SKILL.md".into());
        let path = skill.dir.join("SKILL.md").canonicalize();
        let path = path.map_err(|_| unknown())?;
        if !path.starts_with(&skill.dir) || denied(&path) {
            return Err(unknown());
        }
        let text = text_of(&path).ok_or_else(unknown)?;
        let body = split(&text).map_or(text.as_str(), |(_, body)| body);
        let mut result = format!(
            "Skill `{name}`, in {}\n\n{}\n",
            skill.dir.display(),
            cut(body.trim().to_owned())
        );
        let mut found = Vec::new();
        files(&skill.dir, &skill.dir, 3, &mut { VISITED }, &mut found);
        found.retain(|file| !denied(&skill.dir.join(file)));
        if !found.is_empty() {
            result.push_str(&format!(
                "\nFiles of this skill (read one with `skill` and `file`):\n{}\n",
                found.join("\n")
            ));
        }
        Ok(result)
    }
}
