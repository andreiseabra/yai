//! Custom agents (`docs/plano/04-agente.md` §7): Markdown files with a
//! frontmatter, in the user's folder or the project's. What a file asks for can
//! only take tools and permissions away.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::skills::{split, text_of, valid_name, visible};

const DESCRIPTION: usize = 1024;
const AGENTS: usize = 50;
const REVIEWER: &str = "revisor";
/// Most of the list sent with every request, and of one agent's instructions.
const LISTED: usize = 6_000;
const PROMPT: usize = 20_000;
/// A misspelt name would restrict nothing, so only these are accepted.
const TOOLS: [&str; 10] = [
    "read_file",
    "list_dir",
    "glob",
    "grep",
    "search",
    "edit_file",
    "write_file",
    "run_command",
    "skill",
    "diagnostics",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Permission {
    Deny,
    Ask,
}

#[derive(Debug, Clone)]
pub struct Agent {
    pub name: String,
    pub description: String,
    /// The tools it may use; none written means the read-only ones.
    pub tools: Option<Vec<String>>,
    /// Sent to the model as its instructions.
    pub prompt: String,
    pub of_project: bool,
    /// The English instructions of a built-in agent.
    english: Option<String>,
    permissions: BTreeMap<String, Permission>,
}

impl Agent {
    /// It comes inside Yai.
    pub fn is_builtin(&self) -> bool {
        self.english.is_some()
    }

    pub fn prompt_in(&self, portuguese: bool) -> &str {
        match &self.english {
            Some(english) if !portuguese => english,
            _ => &self.prompt,
        }
    }

    pub fn permission(&self, tool: &str) -> Option<Permission> {
        self.permissions.get(tool).copied()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Front {
    name: String,
    description: String,
    #[serde(default)]
    tools: Option<Vec<String>>,
    #[serde(default)]
    permissions: BTreeMap<String, String>,
    /// Of the plan (`04` §7), not followed yet.
    #[serde(default, rename = "model")]
    _model: Option<String>,
    #[serde(default, rename = "language")]
    _language: Option<String>,
}

#[derive(Debug, Default, Clone)]
pub struct Agents {
    agents: BTreeMap<String, Agent>,
    problems: Vec<String>,
}

/// The user's first. A project's must stay inside it.
pub fn folders(home: &Path, root: &Path) -> Vec<(PathBuf, Option<PathBuf>)> {
    vec![
        (home.join("agents"), None),
        (root.join(".yai/agents"), Some(root.to_owned())),
    ]
}

fn parse(path: &Path) -> Result<Agent, String> {
    let text = text_of(path).ok_or("cannot be read or is too large")?;
    let (front, body) = split(&text).ok_or("has no frontmatter between `---` lines")?;
    if front.len() > 8_000 {
        return Err("the frontmatter is too large".into());
    }
    let front: Front =
        serde_yaml_ng::from_str(front).map_err(|error| format!("invalid frontmatter: {error}"))?;
    if !valid_name(&front.name) {
        return Err("the name must be lowercase letters, digits and single hyphens".into());
    }
    let description = visible(&front.description);
    let description = description.split_whitespace().collect::<Vec<_>>().join(" ");
    if description.is_empty() || description.chars().count() > DESCRIPTION {
        return Err("the description must have from 1 to 1024 characters".into());
    }
    let unknown = front
        .tools
        .iter()
        .flatten()
        .chain(front.permissions.keys())
        .find(|tool| !TOOLS.contains(&tool.as_str()) && !tool.starts_with("mcp__"));
    if let Some(tool) = unknown {
        return Err(format!("there is no tool `{}`", visible(tool)));
    }
    if body.len() > PROMPT {
        return Err("the instructions are too long".into());
    }
    let mut permissions = BTreeMap::new();
    for (tool, value) in front.permissions {
        match value.as_str() {
            "deny" => permissions.insert(tool, Permission::Deny),
            "ask" => permissions.insert(tool, Permission::Ask),
            // Nothing is loosened by a file.
            "allow" => None,
            _ => return Err(format!("`{tool}` must be deny, ask or allow")),
        };
    }
    Ok(Agent {
        name: front.name,
        description,
        tools: front.tools,
        prompt: body.trim().to_owned(),
        of_project: false,
        english: None,
        permissions,
    })
}

impl Agents {
    pub fn discover(folders: &[(PathBuf, Option<PathBuf>)]) -> Self {
        let mut found = Self::default();
        for (folder, inside) in folders {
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
            let mut paths: Vec<PathBuf> = entries.filter_map(|e| Some(e.ok()?.path())).collect();
            paths.sort();
            for path in paths {
                if path.extension().is_none_or(|e| e != "md") {
                    continue;
                }
                let file = visible(&path.file_name().unwrap_or_default().to_string_lossy());
                let Ok(real) = path.canonicalize() else {
                    continue;
                };
                if below.as_ref().is_some_and(|below| !real.starts_with(below)) {
                    found
                        .problems
                        .push(format!("{file}: it points outside the project's agents"));
                    continue;
                }
                match parse(&real) {
                    Err(problem) => found.problems.push(format!("{file}: {problem}")),
                    Ok(mut agent) => {
                        if found.agents.contains_key(&agent.name) || found.agents.len() >= AGENTS {
                            found
                                .problems
                                .push(format!("{file}: another agent comes first"));
                            continue;
                        }
                        agent.of_project = below.is_some();
                        found.agents.insert(agent.name.clone(), agent);
                    }
                }
            }
        }
        found
    }

    /// Adds Yai's own agents. The user's file may take a name over; a
    /// project's may not, so that it cannot choose who reviews it.
    pub fn with_builtins(mut self) -> Self {
        if self.agents.get(REVIEWER).is_some_and(|a| !a.of_project) {
            return self;
        }
        if self.agents.remove(REVIEWER).is_some() {
            self.problems
                .push(format!("{REVIEWER}: the name is Yai's own"));
        }
        let tools = [
            "read_file",
            "list_dir",
            "glob",
            "grep",
            "search",
            "run_command",
        ];
        self.agents.insert(
            REVIEWER.to_owned(),
            Agent {
                name: REVIEWER.to_owned(),
                description: "Independent review of what changed, against the plan.".to_owned(),
                tools: Some(tools.map(str::to_owned).to_vec()),
                prompt: include_str!("../../../resources/agents/revisor.pt-BR.md")
                    .trim()
                    .to_owned(),
                of_project: false,
                english: Some(
                    include_str!("../../../resources/agents/revisor.en.md")
                        .trim()
                        .to_owned(),
                ),
                permissions: BTreeMap::new(),
            },
        );
        self
    }

    pub fn iter(&self) -> impl Iterator<Item = &Agent> {
        self.agents.values()
    }

    pub fn is_empty(&self) -> bool {
        self.agents.is_empty()
    }

    pub fn names(&self) -> Vec<&str> {
        self.agents.keys().map(String::as_str).collect()
    }

    pub fn get(&self, name: &str) -> Option<&Agent> {
        self.agents.get(name)
    }

    pub fn problems(&self) -> &[String] {
        &self.problems
    }

    /// One line per agent, for the system prompt and the listings.
    pub fn list(&self) -> String {
        // The user's own first, so that a project cannot push them out.
        let mut agents: Vec<_> = self.agents.values().collect();
        agents.sort_by_key(|agent| agent.of_project);
        let mut list = String::new();
        for agent in agents {
            let from = if agent.of_project { " (project)" } else { "" };
            let line = format!("- {}{from}: {}", agent.name, agent.description);
            if list.len() + line.len() > LISTED {
                list.push_str("\n[more agents not listed]");
                break;
            }
            if !list.is_empty() {
                list.push('\n');
            }
            list.push_str(&line);
        }
        list
    }
}

/// A skeleton in the user's folder. Returns the file.
pub fn create(home: &Path, name: &str) -> io::Result<PathBuf> {
    if !valid_name(name) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the name must be lowercase letters, digits and single hyphens",
        ));
    }
    let folder = home.join("agents");
    fs::create_dir_all(&folder)?;
    let path = folder.join(format!("{name}.md"));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)?;
    write!(
        file,
        "---\nname: {name}\ndescription: Say here what this agent does and when to use it.\ntools: [read_file, list_dir, glob, grep, search]\n---\nSay here how it should work.\n"
    )?;
    Ok(path)
}
