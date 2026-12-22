//! A connection to one server.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use process_wrap::tokio::CommandWrap;
#[cfg(windows)]
use process_wrap::tokio::JobObject;
#[cfg(unix)]
use process_wrap::tokio::ProcessGroup;
use rmcp::model::{CallToolRequestParams, PaginatedRequestParams};
use rmcp::serve_client;
use rmcp::service::{RoleClient, RunningService};
use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
use rmcp::transport::{IntoTransport, StreamableHttpClientTransport, TokioChildProcess};
use serde_json::Value;
use tokio::sync::mpsc;
use tokio::time::Instant;

use crate::config::ServerConfig;
use crate::elicit::{Handler, Reply, Request};
use crate::http::Http;

const CONNECT: Duration = Duration::from_secs(30);
const CALL: Duration = Duration::from_secs(120);
const TOOLS: usize = 200;
/// Most a server may ask during one call.
const REQUESTS: u8 = 3;

#[derive(Debug, Clone)]
pub struct Tool {
    pub name: String,
    pub description: String,
    pub schema: Value,
}

/// Whether what is sent to `url` stays private on the way.
fn private(url: &str) -> bool {
    let Ok(url) = url.parse::<http::Uri>() else {
        return false;
    };
    url.scheme_str() == Some("https")
        || matches!(url.host(), Some("127.0.0.1" | "localhost" | "[::1]"))
}

pub struct Client {
    service: RunningService<RoleClient, Handler>,
    handler: Handler,
    /// One call at a time, so a request is known to be of that call.
    calling: tokio::sync::Mutex<()>,
}

impl Client {
    /// A program starts in `folder` with `environment` and what the
    /// configuration adds, and nothing else.
    pub async fn connect(
        server: &ServerConfig,
        folder: &Path,
        environment: &[(OsString, OsString)],
    ) -> Result<Self, String> {
        match (&server.command, &server.url) {
            (Some(command), None) => {
                let mut process = tokio::process::Command::new(command);
                process
                    .args(&server.args)
                    .env_clear()
                    .envs(environment.iter().map(|(name, value)| (name, value)))
                    .envs(&server.env)
                    .current_dir(folder)
                    .kill_on_drop(true);
                // With what it starts, as `npx` does, so that all of it ends.
                let mut process = CommandWrap::from(process);
                #[cfg(unix)]
                process.wrap(ProcessGroup::leader());
                #[cfg(windows)]
                process.wrap(JobObject);
                // What it logs would be drawn over the screen.
                let (transport, _) = TokioChildProcess::builder(process)
                    .stderr(Stdio::null())
                    .spawn()
                    .map_err(|error| format!("could not start `{command}`: {error}"))?;
                Self::over(transport).await
            }
            (None, Some(url)) => {
                if !server.headers.is_empty() && !private(url) {
                    return Err("headers are only sent over https".into());
                }
                let mut headers = HashMap::new();
                for (name, value) in &server.headers {
                    let name = http::HeaderName::try_from(name.as_str())
                        .map_err(|error| error.to_string())?;
                    let value = http::HeaderValue::try_from(value.as_str())
                        .map_err(|error| error.to_string())?;
                    headers.insert(name, value);
                }
                let config = StreamableHttpClientTransportConfig::with_uri(url.as_str())
                    .custom_headers(headers);
                Self::over(StreamableHttpClientTransport::with_client(
                    Http::new()?,
                    config,
                ))
                .await
            }
            _ => Err("needs `command` or `url`".into()),
        }
    }

    /// Over any transport, which is how it is tested.
    pub async fn over<T, E, A>(transport: T) -> Result<Self, String>
    where
        T: IntoTransport<RoleClient, E, A> + Send + 'static,
        E: std::error::Error + Send + Sync + 'static,
    {
        let handler = Handler::default();
        let service = tokio::time::timeout(CONNECT, serve_client(handler.clone(), transport))
            .await
            .map_err(|_| "the server took too long to answer".to_owned())?
            .map_err(|error| error.to_string())?;
        Ok(Self {
            service,
            handler,
            calling: tokio::sync::Mutex::new(()),
        })
    }

    pub async fn tools(&self) -> Result<Vec<Tool>, String> {
        // Page by page: a server that never ends is stopped here.
        let pages = async {
            let (mut tools, mut cursor) = (Vec::new(), None);
            loop {
                let params = PaginatedRequestParams::default().with_cursor(cursor);
                let page = self
                    .service
                    .list_tools(Some(params))
                    .await
                    .map_err(|error| error.to_string())?;
                tools.extend(page.tools);
                cursor = page.next_cursor;
                if cursor.is_none() || tools.len() >= TOOLS {
                    return Ok::<_, String>(tools);
                }
            }
        };
        let tools = tokio::time::timeout(CONNECT, pages)
            .await
            .map_err(|_| "the server took too long to list its tools".to_owned())??;
        Ok(tools
            .into_iter()
            .take(TOOLS)
            .map(|tool| Tool {
                name: tool.name.into_owned(),
                description: tool.description.map(Into::into).unwrap_or_default(),
                schema: Value::Object((*tool.input_schema).clone()),
            })
            .collect())
    }

    /// The text the tool answered with; its errors are `Err`.
    /// Whatever the server asks meanwhile is cancelled.
    pub async fn call(&self, tool: &str, arguments: &Value) -> Result<String, String> {
        self.call_asking(tool, arguments, |_| async { Reply::Cancel })
            .await
    }

    /// As `call`, with `ask` answering what the server asks of the user.
    pub async fn call_asking<F, Fut>(
        &self,
        tool: &str,
        arguments: &Value,
        ask: F,
    ) -> Result<String, String>
    where
        F: Fn(Request) -> Fut,
        Fut: Future<Output = Reply>,
    {
        let mut request = CallToolRequestParams::new(tool.to_owned());
        if let Some(arguments) = arguments.as_object() {
            request = request.with_arguments(arguments.clone());
        }
        let _one = self.calling.lock().await;
        let (asker, mut asked) = mpsc::channel(1);
        self.handler.set(Some(asker));
        let call = self.service.call_tool(request);
        tokio::pin!(call);
        // The time the user takes to answer is not the tool's.
        let mut deadline = Instant::now() + CALL;
        let mut requests = 0;
        let mut refused = false;
        let result = loop {
            tokio::select! {
                result = &mut call => break result.map_err(|error| error.to_string()),
                Some((request, reply)) = asked.recv() => {
                    requests += 1;
                    let answer = if refused || requests > REQUESTS {
                        Reply::Cancel
                    } else {
                        ask(request).await
                    };
                    // Once refused, the call asks no more.
                    refused = refused || !matches!(answer, Reply::Accept(_));
                    let _ = reply.send(answer);
                    deadline = Instant::now() + CALL;
                }
                () = tokio::time::sleep_until(deadline) => {
                    break Err("the tool took too long".to_owned());
                }
            }
        };
        self.handler.set(None);
        let result = result?;
        let mut parts: Vec<String> = result
            .content
            .iter()
            .map(|block| match block.as_text() {
                Some(text) => text.text.to_string(),
                None => "[content that is not text]".to_owned(),
            })
            .collect();
        if parts.is_empty()
            && let Some(structured) = &result.structured_content
        {
            parts.push(structured.to_string());
        }
        let text = parts.join("\n");
        match result.is_error {
            Some(true) => Err(text),
            _ => Ok(text),
        }
    }
}
