//! A conversation as its user saw it, for a client that picks a session up: no
//! system prompt and nothing that went along with a message without being typed.

use serde_json::{Value, json};
use yai_protocol::{Message, Role, SessionId, ToolCall};

use crate::{Core, CoreError};

/// The most recent messages sent; what is older stays in the session.
const MESSAGES: usize = 400;
/// Of a tool's output or a call's arguments.
const OUTPUT: usize = 20_000;
const TEXT: usize = 100_000;

/// What the core appends to a message, apart from files: the map and notes.
const ATTACHED: [&str; 4] = [
    "\n\n<repo_map>",
    "\n\nThe user ran this command themselves: ",
    "\n\nThe user ran `",
    "\n\nThe user added this to the project memory",
];
const FILE: &str = "\n\n<file path=\"";

/// What the user typed, of a message as it was sent. Used when the session no
/// longer has the typed text (after a restart): files come before the notes and
/// close the message, so a `<file path=` the user wrote stays unless their own
/// text ends in `</file>`.
fn typed(sent: &str) -> &str {
    let end = ATTACHED.iter().filter_map(|mark| sent.find(mark)).min();
    let sent = &sent[..end.unwrap_or(sent.len())];
    match sent.find(FILE) {
        Some(at) if sent.ends_with("\n</file>") => &sent[..at],
        _ => sent,
    }
}

fn cut(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_owned(),
    }
}

fn short(call: &ToolCall) -> ToolCall {
    let whole = call.arguments.to_string();
    let arguments: Value = match whole.len() > OUTPUT {
        true => json!({ "command": cut(&whole, OUTPUT) }),
        false => call.arguments.clone(),
    };
    ToolCall {
        id: call.id.clone(),
        name: call.name.clone(),
        arguments,
    }
}

/// A summary that replaced older messages is told by a system message without
/// text.
fn shown(history: &[Message], marks: &[(usize, &str)]) -> Vec<Message> {
    let mut all = Vec::new();
    let mut summarised = false;
    for (at, message) in history.iter().enumerate() {
        let after_summary = std::mem::take(&mut summarised);
        let (role, content) = match message.role {
            Role::System => continue,
            Role::User if message.content.starts_with("<summary>") => {
                summarised = true;
                (Role::System, String::new())
            }
            Role::User if message.content.starts_with("[hook] ") => continue,
            Role::User => {
                let mark = marks.iter().find(|(marked, _)| *marked == at);
                let text = mark.map_or_else(|| typed(&message.content), |(_, text)| text);
                (Role::User, cut(text, TEXT))
            }
            // The model's "understood" to the summary.
            Role::Assistant if after_summary && message.tool_calls.is_empty() => continue,
            Role::Assistant => (Role::Assistant, cut(&message.content, TEXT)),
            Role::Tool => (Role::Tool, cut(&message.content, OUTPUT)),
        };
        all.push(Message {
            role,
            content,
            tool_calls: message.tool_calls.iter().map(short).collect(),
            tool_call_id: message.tool_call_id.clone(),
        });
    }
    all.drain(..all.len().saturating_sub(MESSAGES));
    all
}

impl Core {
    pub fn history(&self, id: &SessionId) -> Result<Vec<Message>, CoreError> {
        self.inner.with(id, |session| {
            let marks: Vec<_> = session
                .marks
                .iter()
                .map(|mark| (mark.at, mark.text.as_str()))
                .collect();
            shown(&session.history, &marks)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use yai_protocol::ToolCallId;

    fn said(role: Role, content: &str) -> Message {
        Message {
            role,
            content: content.into(),
            tool_calls: Vec::new(),
            tool_call_id: None,
        }
    }

    #[test]
    fn only_what_was_typed_and_answered_is_shown() {
        let history = [
            said(Role::System, "secret prompt"),
            said(Role::User, "fix it\n\n<repo_map>\nnotes\n</repo_map>"),
            said(Role::User, "[hook] again"),
            said(Role::Assistant, "done"),
            said(Role::User, "see @a.rs\n\n<file path=\"a.rs\">\nx\n</file>"),
            said(Role::User, "<summary>\nold\n</summary>"),
            said(Role::Assistant, "Understood."),
        ];
        let shown = shown(&history, &[]);
        let texts: Vec<_> = shown.iter().map(|m| m.content.as_str()).collect();
        assert_eq!(texts, ["fix it", "done", "see @a.rs", ""]);
        assert_eq!(shown[3].role, Role::System);
    }

    #[test]
    fn what_the_user_wrote_is_not_cut() {
        let wrote = "why does\n\n<file path=\"a\">\nfail?";
        assert_eq!(typed(wrote), wrote);
        let interrupted =
            "go\n\nThe user ran `ls` themselves and interrupted it; it may have run partly.";
        assert_eq!(typed(interrupted), "go");
        // While the session has what was typed, that is shown.
        let whole = "x\n\n<file path=\"a\">\ny\n</file>";
        let history = [said(Role::User, whole)];
        assert_eq!(shown(&history, &[(0, whole)])[0].content, whole);
        assert_eq!(shown(&history, &[])[0].content, "x");
    }

    #[test]
    fn long_conversations_and_outputs_are_bounded() {
        let mut history = vec![said(Role::User, "a"); MESSAGES + 5];
        let mut call = said(Role::Assistant, "");
        call.tool_calls.push(ToolCall {
            id: ToolCallId("1".into()),
            name: "write_file".into(),
            arguments: json!({ "content": "é".repeat(OUTPUT + 1) }),
        });
        history.push(call);
        history.push(said(Role::Tool, &"é".repeat(OUTPUT + 1)));
        let shown = shown(&history, &[]);
        assert_eq!(shown.len(), MESSAGES);
        assert_eq!(shown[MESSAGES - 1].content.chars().count(), OUTPUT + 1);
        let arguments = &shown[MESSAGES - 2].tool_calls[0].arguments;
        assert!(
            arguments["command"]
                .as_str()
                .is_some_and(|a| a.len() < 3 * OUTPUT)
        );
    }
}
