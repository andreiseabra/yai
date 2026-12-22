//! The other side: tools of ours offered to another program over MCP.

use std::sync::Arc;

use futures_util::future::BoxFuture;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, ListToolsResult,
    PaginatedRequestParams, ServerCapabilities, Tool as Definition,
};
use rmcp::service::{RequestContext, RoleServer};
use rmcp::transport::IntoTransport;
use rmcp::{ErrorData, ServerHandler, serve_server};
use serde_json::Value;

use crate::client::Tool;

/// What runs a call: the tool's name and its arguments.
pub type Call =
    Arc<dyn Fn(String, Value) -> BoxFuture<'static, Result<String, String>> + Send + Sync>;

struct Offered {
    tools: Vec<Tool>,
    call: Call,
}

impl ServerHandler for Offered {
    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let tools = self
            .tools
            .iter()
            .map(|tool| {
                let schema = tool.schema.as_object().cloned().unwrap_or_default();
                Definition::new(
                    tool.name.clone(),
                    tool.description.clone(),
                    Arc::new(schema),
                )
            })
            .collect();
        Ok(ListToolsResult::with_all_items(tools))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let arguments = Value::Object(request.arguments.unwrap_or_default());
        let text = |text| vec![ContentBlock::text(text)];
        Ok(
            match (self.call)(request.name.into_owned(), arguments).await {
                Ok(answer) => CallToolResult::success(text(answer)),
                Err(error) => CallToolResult::error(text(error)),
            }
            .into(),
        )
    }

    fn get_info(&self) -> rmcp::model::ServerConfig {
        rmcp::model::ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
    }
}

/// Serves until the other side closes.
pub async fn serve<T, E, A>(tools: Vec<Tool>, call: Call, transport: T) -> Result<(), String>
where
    T: IntoTransport<RoleServer, E, A> + Send + 'static,
    E: std::error::Error + Send + Sync + 'static,
{
    let server = serve_server(Offered { tools, call }, transport)
        .await
        .map_err(|error| error.to_string())?;
    server.waiting().await.map_err(|error| error.to_string())?;
    Ok(())
}

/// Over this program's input and output.
pub async fn serve_stdio(tools: Vec<Tool>, call: Call) -> Result<(), String> {
    serve(tools, call, rmcp::transport::stdio()).await
}
