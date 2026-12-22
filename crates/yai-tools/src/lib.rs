//! Agent tools (`docs/plano/04-agente.md` §1 and §3).
//!
//! Outputs are short, stable, never empty, and errors say what to do next.

mod read;
mod search;

use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use yai_protocol::{PermissionRule, ToolDefinition};

/// The directory the tools work in.
#[derive(Debug, Clone)]
pub struct Workspace {
    root: PathBuf,
}

impl Workspace {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    /// Where a path written by the model points. Confinement comes with task 01.4.
    fn resolve(&self, path: &str) -> PathBuf {
        self.root.join(path)
    }

    /// How a file is shown to the model: relative to the root, with `/`.
    fn display(&self, path: &Path) -> String {
        let relative = path.strip_prefix(&self.root).unwrap_or(path);
        let parts: Vec<_> = relative
            .components()
            .filter(|c| !matches!(c, std::path::Component::CurDir))
            .map(|c| c.as_os_str().to_string_lossy())
            .collect();
        // A file name may hold a newline, which would forge a line of output.
        parts.join("/").replace(char::is_control, "?")
    }
}

/// The message is shown to the model, so it says what to do instead.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct ToolError(pub String);

fn arguments<T: DeserializeOwned>(value: &Value) -> Result<T, ToolError> {
    T::deserialize(value).map_err(|e| ToolError(format!("invalid arguments: {e}")))
}

fn definition(
    name: &str,
    description: &str,
    properties: Value,
    required: &[&str],
) -> ToolDefinition {
    ToolDefinition {
        name: name.into(),
        description: description.into(),
        input_schema: json!({
            "type": "object",
            "properties": properties,
            "required": required,
            "additionalProperties": false,
        }),
        default_permission: PermissionRule::Allow,
    }
}

/// The tools, in a fixed order so the prompt prefix stays the same.
pub fn definitions() -> Vec<ToolDefinition> {
    let text = |about: &str| json!({ "type": "string", "description": about });
    let count = |about: &str| json!({ "type": "integer", "minimum": 1, "description": about });
    vec![
        definition(
            "read_file",
            "Read a text file with line numbers, 200 lines at a time.",
            json!({
                "path": text("File, relative to the workspace."),
                "offset": count("First line to read, from 1."),
                "limit": count("Number of lines."),
            }),
            &["path"],
        ),
        definition(
            "list_dir",
            "List a directory, skipping files ignored by git.",
            json!({
                "path": text("Directory, relative to the workspace; `.` is its root."),
                "depth": count("Levels to show; 1 by default."),
            }),
            &["path"],
        ),
        definition(
            "glob",
            "Find files by name. A pattern without `/` matches in any directory.",
            json!({ "pattern": text("Such as `*.rs` or `src/**/*.ts`.") }),
            &["pattern"],
        ),
        definition(
            "grep",
            "Search file contents with a regular expression; returns path:line: text.",
            json!({
                "pattern": text("Rust regular expression."),
                "path": text("File or directory to search; the workspace by default."),
                "glob": text("Only files whose name matches, such as `*.rs`."),
            }),
            &["pattern"],
        ),
    ]
}

/// Runs a tool with the arguments the model wrote.
pub fn run(workspace: &Workspace, tool: &str, args: &Value) -> Result<String, ToolError> {
    match tool {
        "read_file" => read::read_file(workspace, arguments(args)?),
        "list_dir" => search::list_dir(workspace, arguments(args)?),
        "glob" => search::glob(workspace, arguments(args)?),
        "grep" => search::grep(workspace, arguments(args)?),
        _ => {
            let names: Vec<_> = definitions().into_iter().map(|t| t.name).collect();
            Err(ToolError(format!(
                "unknown tool `{tool}`; available: {}",
                names.join(", ")
            )))
        }
    }
}
