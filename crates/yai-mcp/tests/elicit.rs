//! A server asks for input during a call and gets the answer.

use std::sync::Arc;

use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, ElicitRequestParams,
    ElicitationSchema, ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig,
    ServerRequest, Tool,
};
use rmcp::service::{RequestContext, RoleServer};
use rmcp::{ErrorData, ServerHandler, serve_server};
use serde_json::json;
use yai_mcp::{Client, Reply, Request};

struct Asker;

impl ServerHandler for Asker {
    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let tool = Tool::new("who", "Asks a name.", Arc::new(Default::default()));
        Ok(ListToolsResult::with_all_items(vec![tool]))
    }

    async fn call_tool(
        &self,
        _: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let schema: ElicitationSchema = serde_json::from_value(json!({
            "type": "object",
            "properties": {"name": {"type": "string"}},
        }))
        .map_err(|error| ErrorData::internal_error(error.to_string(), None))?;
        let params = ElicitRequestParams::FormElicitationParams {
            meta: None,
            message: "Your name?".into(),
            requested_schema: schema,
        };
        let request = ServerRequest::ElicitRequest(rmcp::model::Request::new(params));
        let answered = context
            .peer
            .send_request(request)
            .await
            .map_err(|error| ErrorData::internal_error(error.to_string(), None))?;
        let text = serde_json::to_string(&answered).unwrap_or_default();
        Ok(CallToolResult::success(vec![ContentBlock::text(text)]).into())
    }

    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_server_gets_what_the_user_answers() {
    let (ours, theirs) = tokio::io::duplex(64 * 1024);
    tokio::spawn(async move {
        let server = serve_server(Asker, theirs).await.expect("serve");
        let _ = server.waiting().await;
    });
    let client = Client::over(ours).await.expect("connect");
    for (reply, expected) in [
        (Reply::Accept(Some(json!({"name": "Ana"}))), "\"Ana\""),
        (Reply::Decline, "decline"),
        (Reply::Cancel, "cancel"),
    ] {
        let answer = client
            .call_asking("who", &json!({}), |request| {
                assert!(
                    matches!(&request, Request::Form { message, .. } if message == "Your name?")
                );
                let reply = reply.clone();
                async move { reply }
            })
            .await
            .expect("call");
        assert!(answer.contains(expected), "{answer}");
    }
    // Without anyone to ask, it is cancelled.
    let answer = client.call("who", &json!({})).await.expect("call");
    assert!(answer.contains("cancel"), "{answer}");
}
