//! Every protocol type survives a JSON round trip, and the wire format stays stable.

use std::fmt::Debug;

use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use yai_protocol::*;

fn roundtrip<T: Serialize + DeserializeOwned + PartialEq + Debug>(value: T, wire: Value) {
    let encoded = serde_json::to_value(&value).expect("serialize");
    assert_eq!(encoded, wire);
    let decoded: T = serde_json::from_value(encoded).expect("deserialize");
    assert_eq!(decoded, value);
}

fn call() -> ToolCall {
    ToolCall {
        id: ToolCallId("c1".into()),
        name: "read_file".into(),
        arguments: json!({"path": "src/main.rs"}),
    }
}

#[test]
fn session() {
    roundtrip(
        Session {
            id: SessionId("s1".into()),
            workspace: "/tmp/p".into(),
            mode: PermissionMode::AcceptEdits,
            language: Language::PtBr,
            title: None,
            created_at_ms: 1_700_000_000_000,
            pinned: true,
        },
        json!({"id": "s1", "workspace": "/tmp/p", "mode": "accept_edits",
               "language": "pt-BR", "created_at_ms": 1_700_000_000_000_u64,
               "pinned": true}),
    );
}

#[test]
fn permission_modes() {
    use PermissionMode::*;
    for (mode, wire) in [
        (Plan, "plan"),
        (Manual, "manual"),
        (AcceptEdits, "accept_edits"),
        (Auto, "auto"),
        (DontAsk, "dont_ask"),
        (FullAccess, "full_access"),
    ] {
        roundtrip(mode, json!(wire));
    }
    assert_eq!(PermissionMode::default(), Manual);
    assert_eq!(Language::default(), Language::PtBr);
}

#[test]
fn messages() {
    roundtrip(
        Message {
            role: Role::User,
            content: "olá".into(),
            tool_calls: vec![],
            tool_call_id: None,
            attachments: Vec::new(),
        },
        json!({"role": "user", "content": "olá"}),
    );
    roundtrip(
        Message {
            role: Role::Assistant,
            content: String::new(),
            tool_calls: vec![call()],
            tool_call_id: None,
            attachments: Vec::new(),
        },
        json!({"role": "assistant", "content": "", "tool_calls": [
            {"id": "c1", "name": "read_file", "arguments": {"path": "src/main.rs"}}]}),
    );
}

#[test]
fn tool_definition() {
    roundtrip(
        ToolDefinition {
            name: "read_file".into(),
            description: "Reads a file".into(),
            input_schema: json!({"type": "object", "additionalProperties": false}),
            default_permission: PermissionRule::Allow,
        },
        json!({"name": "read_file", "description": "Reads a file",
               "input_schema": {"type": "object", "additionalProperties": false},
               "default_permission": "allow"}),
    );
}

#[test]
fn permission_decisions() {
    roundtrip(Decision::AllowOnce, json!({"decision": "allow_once"}));
    roundtrip(
        Decision::AllowAlways {
            pattern: "Shell(npm test *)".into(),
        },
        json!({"decision": "allow_always", "pattern": "Shell(npm test *)"}),
    );
    roundtrip(
        Decision::Deny { instruction: None },
        json!({"decision": "deny"}),
    );
}

#[test]
fn events() {
    roundtrip(Event::Interrupted, json!({"type": "interrupted"}));
    roundtrip(
        Event::Token { text: "oi".into() },
        json!({"type": "token", "text": "oi"}),
    );
    roundtrip(
        Event::ToolCall { call: call() },
        json!({"type": "tool_call", "call":
            {"id": "c1", "name": "read_file", "arguments": {"path": "src/main.rs"}}}),
    );
    roundtrip(
        Event::ToolResult {
            result: ToolResult {
                call_id: ToolCallId("c1".into()),
                content: "1: fn main() {}".into(),
                is_error: false,
                diff: None,
            },
        },
        json!({"type": "tool_result", "result":
            {"call_id": "c1", "content": "1: fn main() {}", "is_error": false}}),
    );
    roundtrip(
        Event::ApprovalNeeded {
            request: ApprovalRequest {
                id: ApprovalId("a1".into()),
                call: call(),
                summary: "Ler src/main.rs".into(),
                allow_always_pattern: None,
            },
        },
        json!({"type": "approval_needed", "request": {"id": "a1", "summary": "Ler src/main.rs",
            "call": {"id": "c1", "name": "read_file", "arguments": {"path": "src/main.rs"}}}}),
    );
    roundtrip(
        Event::Result {
            text: "feito".into(),
            usage: Usage {
                input: 10,
                output: 2,
                reasoning: 0,
                ..Usage::default()
            },
            truncated: false,
        },
        json!({"type": "result", "text": "feito",
               "usage": {"input": 10, "output": 2, "reasoning": 0,
                         "cached": 0, "prompt_ms": 0, "output_ms": 0}, "truncated": false}),
    );
    roundtrip(
        Event::Error {
            code: "x".into(),
            message: "modelo indisponível".into(),
        },
        json!({"type": "error", "message": "modelo indisponível", "code": "x"}),
    );
}

#[test]
fn unknown_event_is_rejected() {
    assert!(serde_json::from_value::<Event>(json!({"type": "nope"})).is_err());
}

/// Key order must survive: reordering would break the prompt prefix cache and
/// change the property order the model's grammar follows.
#[test]
fn json_key_order_is_preserved() {
    let wire = r#"{"id":"c1","name":"edit_file","arguments":{"path":"a","old_string":"b","new_string":"c"}}"#;
    let decoded: ToolCall = serde_json::from_str(wire).expect("deserialize");
    assert_eq!(serde_json::to_string(&decoded).expect("serialize"), wire);
}
