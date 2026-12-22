//! The HTTP side of the streamable transport, over the client Yai already has.
//! No redirects are followed, so the headers go only where they were meant to.

use std::collections::HashMap;
use std::sync::Arc;

use futures_util::StreamExt;
use futures_util::stream::BoxStream;
use http::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE};
use http::{HeaderName, HeaderValue, Method, Request, Response, StatusCode};
use http_body_util::{BodyExt, Full, Limited};
use hyper::body::{Bytes, Incoming};
use hyper_rustls::{HttpsConnector, HttpsConnectorBuilder};
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;
use rmcp::model::{ClientJsonRpcMessage, ServerJsonRpcMessage};
use rmcp::transport::streamable_http_client::{
    StreamableHttpClient, StreamableHttpError, StreamableHttpPostResponse,
};
use sse_stream::{Error as SseError, Sse, SseStream};

const SESSION: &str = "mcp-session-id";
const LAST_EVENT: &str = "last-event-id";
const JSON: &str = "application/json";
const EVENTS: &str = "text/event-stream";
/// Of an answer that is not a stream.
const BODY: usize = 4 * 1024 * 1024;
/// Of all of one stream.
const STREAM: usize = 16 * 1024 * 1024;

type Headers = HashMap<HeaderName, HeaderValue>;
type Failed = StreamableHttpError<std::io::Error>;

#[derive(Clone)]
pub struct Http(Client<HttpsConnector<HttpConnector>, Full<Bytes>>);

fn failed(error: impl std::fmt::Display) -> Failed {
    StreamableHttpError::Client(std::io::Error::other(error.to_string()))
}

impl Http {
    pub fn new() -> Result<Self, String> {
        #[expect(deprecated, reason = "the same choice as the model client makes")]
        let provider = rustls::crypto::ring::default_provider();
        let connector = HttpsConnectorBuilder::new()
            .with_provider_and_platform_verifier(provider)
            .map_err(|error| error.to_string())?
            .https_or_http()
            .enable_http1()
            .build();
        Ok(Self(Client::builder(TokioExecutor::new()).build(connector)))
    }

    async fn send(
        &self,
        method: Method,
        uri: &str,
        set: &[(&str, Option<&str>)],
        token: Option<String>,
        headers: Headers,
        body: Vec<u8>,
    ) -> Result<Response<Incoming>, Failed> {
        let mut request = Request::builder().method(method).uri(uri);
        for (name, value) in set {
            if let Some(value) = value {
                request = request.header(*name, *value);
            }
        }
        if let Some(token) = token {
            request = request.header(AUTHORIZATION, format!("Bearer {token}"));
        }
        for (name, value) in headers {
            request = request.header(name, value);
        }
        let request = request.body(Full::new(Bytes::from(body))).map_err(failed)?;
        self.0.request(request).await.map_err(failed)
    }
}

fn kind(response: &Response<Incoming>) -> String {
    let value = response.headers().get(CONTENT_TYPE);
    value
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_ascii_lowercase()
}

fn events(response: Response<Incoming>) -> BoxStream<'static, Result<Sse, SseError>> {
    let body = Limited::new(response.into_body(), STREAM).map_err(std::io::Error::other);
    SseStream::new(body).boxed()
}

impl StreamableHttpClient for Http {
    type Error = std::io::Error;

    async fn post_message(
        &self,
        uri: Arc<str>,
        message: ClientJsonRpcMessage,
        session_id: Option<Arc<str>>,
        auth_header: Option<String>,
        custom_headers: Headers,
    ) -> Result<StreamableHttpPostResponse, Failed> {
        let body = serde_json::to_vec(&message)?;
        let accept = format!("{JSON}, {EVENTS}");
        let set = [
            (ACCEPT.as_str(), Some(accept.as_str())),
            (CONTENT_TYPE.as_str(), Some(JSON)),
            (SESSION, session_id.as_deref()),
        ];
        let response = self
            .send(Method::POST, &uri, &set, auth_header, custom_headers, body)
            .await?;
        let status = response.status();
        if status == StatusCode::NOT_FOUND && session_id.is_some() {
            return Err(StreamableHttpError::SessionExpired);
        }
        if matches!(status, StatusCode::ACCEPTED | StatusCode::NO_CONTENT) {
            return Ok(StreamableHttpPostResponse::Accepted);
        }
        let session = response
            .headers()
            .get(SESSION)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let kind = kind(&response);
        if status.is_success() && kind.starts_with(EVENTS) {
            return Ok(StreamableHttpPostResponse::Sse(events(response), session));
        }
        let body = Limited::new(response.into_body(), BODY)
            .collect()
            .await
            .map_err(failed)?
            .to_bytes();
        // An error status may still carry the protocol's own error.
        match serde_json::from_slice::<ServerJsonRpcMessage>(&body) {
            Ok(message) if kind.starts_with(JSON) => {
                Ok(StreamableHttpPostResponse::Json(message, session))
            }
            _ => Err(failed(format!("the server answered {status}"))),
        }
    }

    async fn delete_session(
        &self,
        uri: Arc<str>,
        session_id: Arc<str>,
        auth_header: Option<String>,
        custom_headers: Headers,
    ) -> Result<(), Failed> {
        let set = [(SESSION, Some(&*session_id))];
        let response = self
            .send(
                Method::DELETE,
                &uri,
                &set,
                auth_header,
                custom_headers,
                Vec::new(),
            )
            .await?;
        match response.status() {
            status if status.is_success() => Ok(()),
            StatusCode::METHOD_NOT_ALLOWED => {
                Err(StreamableHttpError::ServerDoesNotSupportDeleteSession)
            }
            status => Err(failed(format!("the server answered {status}"))),
        }
    }

    async fn get_stream(
        &self,
        uri: Arc<str>,
        session_id: Option<Arc<str>>,
        last_event_id: Option<String>,
        auth_header: Option<String>,
        custom_headers: Headers,
    ) -> Result<BoxStream<'static, Result<Sse, SseError>>, Failed> {
        let set = [
            (ACCEPT.as_str(), Some(EVENTS)),
            (SESSION, session_id.as_deref()),
            (LAST_EVENT, last_event_id.as_deref()),
        ];
        let response = self
            .send(
                Method::GET,
                &uri,
                &set,
                auth_header,
                custom_headers,
                Vec::new(),
            )
            .await?;
        match response.status() {
            StatusCode::METHOD_NOT_ALLOWED => Err(StreamableHttpError::ServerDoesNotSupportSse),
            StatusCode::NOT_FOUND if session_id.is_some() => {
                Err(StreamableHttpError::SessionExpired)
            }
            status if status.is_success() && kind(&response).starts_with(EVENTS) => {
                Ok(events(response))
            }
            status => Err(failed(format!("the server answered {status}"))),
        }
    }
}
