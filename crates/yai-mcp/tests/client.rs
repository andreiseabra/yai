//! The client against a server over an in-memory pipe, and `mcp.json`.

use std::fs;
use std::sync::Arc;

use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, ListToolsResult,
    PaginatedRequestParams, Tool,
};
use rmcp::service::{RequestContext, RoleServer};
use rmcp::{ErrorData, ServerHandler, serve_server};
use serde_json::json;
use yai_mcp::{Client, ServerConfig, add, read, remove, tool_name};

struct Sum;

impl ServerHandler for Sum {
    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let schema = json!({"type": "object", "properties": {"a": {"type": "integer"}}});
        let schema = schema.as_object().cloned().unwrap_or_default();
        let tool = Tool::new("sum", "Adds numbers.", Arc::new(schema));
        Ok(ListToolsResult::with_all_items(vec![tool]))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let a = request.arguments.and_then(|m| m.get("a")?.as_i64());
        Ok(match a {
            Some(a) => CallToolResult::success(vec![ContentBlock::text((a + 1).to_string())]),
            None => CallToolResult::error(vec![ContentBlock::text("a is missing")]),
        }
        .into())
    }

    fn get_info(&self) -> rmcp::model::ServerConfig {
        rmcp::model::ServerConfig::new(
            rmcp::model::ServerCapabilities::builder()
                .enable_tools()
                .build(),
        )
    }
}

#[tokio::test]
async fn the_tools_of_a_server_are_listed_and_called() {
    let (ours, theirs) = tokio::io::duplex(64 * 1024);
    tokio::spawn(async move {
        let server = serve_server(Sum, theirs).await.expect("server");
        let _ = server.waiting().await;
    });
    let client = Client::over(ours).await.expect("connect");
    let tools = client.tools().await.expect("tools");
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].name, "sum");
    assert_eq!(client.call("sum", &json!({"a": 2})).await, Ok("3".into()));
    assert_eq!(
        client.call("sum", &json!({})).await,
        Err("a is missing".into())
    );
}

#[test]
fn servers_are_added_read_and_removed() {
    let folder = std::env::temp_dir().join(format!("yai-mcp-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    let file = folder.join("mcp.json");
    assert!(read(&file).expect("none").is_empty());
    let server = ServerConfig {
        command: Some("npx".into()),
        args: vec!["server".into()],
        ..ServerConfig::default()
    };
    add(&file, "files", &server).expect("add");
    assert!(add(&file, "files", &server).is_err());
    assert!(add(&file, "a__b", &server).is_err());
    assert_eq!(read(&file).expect("read")["files"], server);
    assert!(remove(&file, "files").expect("remove"));
    assert!(!remove(&file, "files").expect("gone"));
    fs::write(&file, r#"{"mcpServers":{"x":{}}}"#).expect("write");
    assert!(read(&file).is_err());
    assert_eq!(
        tool_name("files", "read").as_deref(),
        Some("mcp__files__read")
    );
    assert_eq!(tool_name("files", "no spaces"), None);
}

/// Answers each request on its own connection, as a stateless server does.
async fn http_server() -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let url = format!("http://{}/mcp", listener.local_addr().expect("addr"));
    tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.expect("accept");
            tokio::spawn(async move {
                let mut read = Vec::new();
                let mut buffer = [0; 4096];
                let (head, body) = loop {
                    let n = socket.read(&mut buffer).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    read.extend_from_slice(&buffer[..n]);
                    let text = String::from_utf8_lossy(&read).to_string();
                    let Some((head, body)) = text.split_once("\r\n\r\n") else {
                        continue;
                    };
                    let head = head.to_ascii_lowercase();
                    let length: usize = head
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length:")?.trim().parse().ok())
                        .unwrap_or(0);
                    if body.len() >= length {
                        break (head.clone(), body.to_owned());
                    }
                };
                assert!(head.contains("x-key: secret"), "{head}");
                let message: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
                let result = match message["method"].as_str() {
                    Some("initialize") => json!({"protocolVersion": "2025-06-18",
                        "capabilities": {"tools": {}}, "serverInfo": {"name": "t", "version": "1"}}),
                    Some("tools/list") => json!({"tools": [{"name": "ping",
                        "inputSchema": {"type": "object"}}]}),
                    Some("tools/call") => json!({"content": [{"type": "text", "text": "pong"}]}),
                    _ => serde_json::Value::Null,
                };
                let response = if !head.starts_with("post") {
                    "HTTP/1.1 405 Method Not Allowed\r\ncontent-length: 0\r\nconnection: close\r\n\r\n".to_owned()
                } else if message["id"].is_null() {
                    "HTTP/1.1 202 Accepted\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
                        .to_owned()
                } else {
                    let answer = if result.is_null() {
                        json!({"jsonrpc": "2.0", "id": message["id"],
                            "error": {"code": -32601, "message": "no"}})
                    } else {
                        json!({"jsonrpc": "2.0", "id": message["id"], "result": result})
                    }
                    .to_string();
                    format!(
                        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{answer}",
                        answer.len()
                    )
                };
                let _ = socket.write_all(response.as_bytes()).await;
            });
        }
    });
    url
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_over_http_is_spoken_to_with_its_headers() {
    let server = ServerConfig {
        url: Some(http_server().await),
        headers: [("x-key".to_owned(), "secret".to_owned())].into(),
        ..ServerConfig::default()
    };
    let client = Client::connect(&server, &std::env::temp_dir(), &[])
        .await
        .expect("connect");
    assert_eq!(client.tools().await.expect("tools")[0].name, "ping");
    assert_eq!(client.call("ping", &json!({})).await, Ok("pong".into()));
}

#[tokio::test]
async fn our_server_offers_its_tools_to_a_client() {
    let (ours, theirs) = tokio::io::duplex(64 * 1024);
    let tools = vec![yai_mcp::Tool {
        name: "echo".into(),
        description: "Says it back.".into(),
        schema: json!({"type": "object"}),
    }];
    let call: yai_mcp::Call = Arc::new(|name, args| {
        Box::pin(async move {
            match args["fail"].as_bool() {
                Some(true) => Err("no".to_owned()),
                _ => Ok(format!("{name} {args}")),
            }
        })
    });
    tokio::spawn(yai_mcp::serve(tools, call, theirs));
    let client = Client::over(ours).await.expect("connect");
    assert_eq!(client.tools().await.expect("tools")[0].name, "echo");
    assert_eq!(
        client.call("echo", &json!({"a": 1})).await,
        Ok(r#"echo {"a":1}"#.into())
    );
    assert_eq!(
        client.call("echo", &json!({"fail": true})).await,
        Err("no".into())
    );
}

#[test]
fn new_servers_are_written_once_with_how_to_run_them() {
    use yai_mcp::{Kind, create, example};
    let root = std::env::temp_dir().join(format!("yai-mcp-new-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let (rust, prepare) = create(&root, "soma", Kind::Rust).expect("rust");
    assert_eq!(rust.command.as_deref(), Some("cargo"));
    assert!(prepare.is_some_and(|p| p.contains("mcp/soma/Cargo.toml")));
    let manifest = fs::read_to_string(root.join("mcp/soma/Cargo.toml")).expect("manifest");
    assert!(manifest.contains("name = \"soma\""));
    assert!(create(&root, "soma", Kind::Python).is_err());
    create(&root, "ts", Kind::TypeScript).expect("ts");
    create(&root, "py", Kind::Python).expect("py");
    assert!(root.join("mcp/ts/package.json").is_file() && root.join("mcp/py/server.py").is_file());
    #[cfg(unix)]
    {
        let elsewhere = root.join("elsewhere");
        fs::create_dir_all(root.join("p/.yai")).expect("dir");
        fs::create_dir_all(&elsewhere).expect("dir");
        std::os::unix::fs::symlink(&elsewhere, root.join("p/mcp")).expect("link");
        assert!(create(&root.join("p"), "x", Kind::Python).is_err());
        let target = root.join("elsewhere/target");
        fs::write(&target, "mine").expect("write");
        let file = root.join("p/.yai/mcp.json");
        std::os::unix::fs::symlink(&target, &file).expect("link");
        let server = ServerConfig {
            command: Some("x".into()),
            ..ServerConfig::default()
        };
        assert!(add(&file, "x", &server).is_err());
        assert_eq!(fs::read_to_string(&target).expect("read"), "mine");
    }
    let schema = json!({"properties": {"a": {"type": "integer"}, "b": {"enum": ["x"]}}});
    assert_eq!(example(&schema), json!({"a": 1, "b": "x"}));
}
