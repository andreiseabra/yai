//! How a tool call reads in one line, and the task list it may carry.

use serde_json::Value;
use yai_protocol::{Language, ToolCall};

use super::markdown::{printable, visible};

const MAX_CHARS: usize = 100;

/// Model-chosen text on a single line.
fn one_line(text: &str) -> String {
    let mut line = printable(text.lines().next().unwrap_or_default());
    if let Some((cut, _)) = line.char_indices().nth(MAX_CHARS) {
        line.truncate(cut);
        line.push('…');
    } else if text.lines().nth(1).is_some() {
        line.push('…');
    }
    line
}

pub fn summary(call: &ToolCall, language: Language) -> String {
    let text = |key: &str| {
        call.arguments
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
    };
    let number = |key: &str| call.arguments.get(key).and_then(Value::as_u64);
    let (pt, en, what) = match call.name.as_str() {
        "read_file" => {
            let range = match (number("offset"), number("limit")) {
                (None, None) => String::new(),
                (from, limit) => {
                    let from = from.unwrap_or(1);
                    let to = from.saturating_add(limit.unwrap_or(200).saturating_sub(1));
                    format!(" ({from}–{to})")
                }
            };
            ("Ler", "Read", format!("{}{range}", text("path")))
        }
        "list_dir" => ("Listar", "List", text("path").to_owned()),
        "glob" => (
            "Procurar arquivos",
            "Find files",
            text("pattern").to_owned(),
        ),
        "grep" => ("Buscar", "Search", text("pattern").to_owned()),
        "search" => ("Procurar", "Find", text("query").to_owned()),
        "edit_file" => ("Editar", "Edit", text("path").to_owned()),
        "write_file" => ("Escrever", "Write", text("path").to_owned()),
        "run_command" if call.arguments.get("unsandboxed") == Some(&Value::Bool(true)) => (
            "Rodar FORA do isolamento",
            "Run OUTSIDE the sandbox",
            text("cmd").to_owned(),
        ),
        "run_command" => ("Rodar", "Run", text("cmd").to_owned()),
        "todo_write" => ("Atualizar as tarefas", "Update the tasks", String::new()),
        "ask_user" => ("Perguntar", "Ask", String::new()),
        other => (other, other, String::new()),
    };
    let verb = match language {
        Language::PtBr => pt,
        Language::En => en,
    };
    one_line(format!("{verb} {what}").trim_end())
}

/// Everything a call would do, for the card: nothing is cut and nothing
/// invisible stays invisible.
pub fn preview(call: &ToolCall) -> Vec<String> {
    let text = |key: &str| {
        call.arguments
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
    };
    let flag = |key: &str| call.arguments.get(key) == Some(&Value::Bool(true));
    let marked = |mark: &str, content: &str| {
        visible(content)
            .lines()
            .map(|line| format!("{mark}{line}"))
            .collect::<Vec<_>>()
    };
    let path = || vec![format!("path: {}", visible(text("path")))];
    match call.name.as_str() {
        "run_command" => {
            let mut lines = marked("", text("cmd"));
            let cwd = text("cwd");
            if !matches!(cwd, "" | ".") {
                lines.push(format!("(cwd: {})", visible(cwd)));
            }
            if flag("background") {
                lines.push("(background: true)".into());
            }
            if let Some(seconds) = call.arguments.get("timeout") {
                lines.push(format!("(timeout: {seconds})"));
            }
            lines
        }
        "edit_file" => {
            let mut lines = path();
            lines.extend(marked("-", text("old_string")));
            lines.extend(marked("+", text("new_string")));
            if flag("replace_all") {
                lines.push("(replace_all)".into());
            }
            lines
        }
        "write_file" => {
            let mut lines = path();
            lines.extend(marked("+", text("content")));
            lines
        }
        _ => marked("", &call.arguments.to_string()),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    pub text: String,
    pub done: bool,
    pub doing: bool,
}

/// The list of a `todo_write` call; a malformed one changes nothing.
pub fn tasks(call: &ToolCall) -> Option<Vec<Task>> {
    let items = call.arguments.get("items")?.as_array()?;
    items
        .iter()
        .map(|item| {
            let status = item.get("status")?.as_str()?;
            Some(Task {
                text: one_line(item.get("content")?.as_str()?),
                done: status == "completed",
                doing: status == "in_progress",
            })
        })
        .collect()
}
