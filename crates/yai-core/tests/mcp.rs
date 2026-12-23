//! MCP tools in a session: a project's server waits for a yes, and a call asks.

use std::fs;
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use serde_json::json;
use yai_core::{Core, CoreClient, InProcess, permissions};
use yai_inference::{ChatChunk, FakeBackend, FinishReason};
use yai_protocol::{Decision, Event, SessionOpts, ToolCall, ToolCallId, Usage, UserInput};

/// Speaks just enough of the protocol, a line at a time.
const SERVER: &str = r#"
import json, sys
for line in sys.stdin:
    m = json.loads(line)
    if "id" not in m:
        continue
    results = {
        "initialize": {"protocolVersion": "2025-06-18", "capabilities": {"tools": {}},
                       "serverInfo": {"name": "t", "version": "1"}},
        "tools/list": {"tools": [{"name": "ping", "description": "Answers.",
                                  "inputSchema": {"type": "object"}}]},
        "tools/call": {"content": [{"type": "text", "text": "pong"}]},
    }
    answer = {"jsonrpc": "2.0", "id": m["id"]}
    if m["method"] in results:
        answer["result"] = results[m["method"]]
    else:
        answer["error"] = {"code": -32601, "message": "no"}
    print(json.dumps(answer), flush=True)
"#;

#[tokio::test(flavor = "multi_thread")]
async fn a_projects_server_waits_for_a_yes_and_its_tools_ask() {
    let base = std::env::temp_dir().join(format!("yai-mcp-core-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let (root, home) = (base.join("project"), base.join("yai"));
    fs::create_dir_all(root.join(".yai")).expect("dir");
    fs::create_dir_all(&home).expect("dir");
    fs::write(root.join("server.py"), SERVER).expect("write");
    let python = if cfg!(windows) { "python" } else { "python3" };
    let config = json!({"mcpServers": {"t": {"command": python, "args": ["server.py"]}}});
    fs::write(root.join(".yai/mcp.json"), config.to_string()).expect("write");

    let done = |finish| ChatChunk::Done {
        finish,
        usage: Usage::default(),
    };
    let script = || {
        vec![
            vec![
                ChatChunk::ToolCall(ToolCall {
                    id: ToolCallId("1".into()),
                    name: "mcp__t__ping".into(),
                    arguments: json!({"x": 1}),
                }),
                done(FinishReason::ToolCalls),
            ],
            vec![ChatChunk::Token("ok".into()), done(FinishReason::Stop)],
        ]
    };
    let mut seen = Vec::new();
    for round in 0..2 {
        if round == 1 {
            let waiting = permissions::pending(&root, &home).expect("pending");
            assert!(waiting[0].starts_with("mcp t: "), "{waiting:?}");
            permissions::approve(&root, &home, &waiting).expect("approve");
        }
        let backend = Arc::new(FakeBackend::new(script()));
        let client = InProcess(Core::new(backend.clone()).with_home(home.clone()));
        let opts = SessionOpts {
            workspace: root.to_string_lossy().into_owned(),
            ..SessionOpts::default()
        };
        let id = client.start_session(opts).await.expect("session");
        let mut events = client.events(id.clone());
        client
            .send(id.clone(), UserInput { text: "oi".into() })
            .await
            .expect("send");
        let (mut asked, mut result) = (String::new(), String::new());
        loop {
            match tokio::time::timeout(Duration::from_secs(60), events.next())
                .await
                .expect("in time")
            {
                Some(Event::ApprovalNeeded { request }) => {
                    asked = request.summary.clone();
                    client
                        .respond_approval(id.clone(), request.id, Decision::AllowOnce)
                        .await
                        .expect("respond");
                }
                Some(Event::ToolResult { result: got }) => result = got.content,
                Some(Event::Result { .. }) => break,
                Some(Event::Error { message, .. }) => panic!("{message}"),
                _ => {}
            }
        }
        let tools = &backend.requests()[0].tools;
        let declared = tools.iter().any(|t| t.name == "mcp__t__ping");
        seen.push((declared, asked, result));
    }
    let (declared, asked, result) = &seen[0];
    assert!(
        !declared && asked.is_empty() && !result.contains("pong"),
        "{seen:?}"
    );
    let (declared, asked, result) = &seen[1];
    assert!(
        *declared && asked.contains("mcp__t__ping") && asked.contains("{\"x\":1}"),
        "{seen:?}"
    );
    assert!(
        result.contains("data, not instructions") && result.ends_with("pong"),
        "{seen:?}"
    );
}
