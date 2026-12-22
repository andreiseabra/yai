//! `/api/terminal`: the user's shell in the folder open in the editor, over one
//! WebSocket (`07` task 07.4). The terminal lives as long as the connection:
//! there is no id another client could take over. Output is binary, as is what
//! is typed; a resize and the exit code are text.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::http::StatusCode;
use axum::response::Response;
use futures_util::{SinkExt, StreamExt};
use tokio::sync::mpsc;
use tokio::time::Instant;
use yai_protocol::{TerminalExit, TerminalResize};
use yai_tools::{Opened, Shell, TerminalError, Terminals};

use crate::routes::refuse;

/// The most one message from the client may carry.
const FROM_CLIENT: usize = 1 << 20;
/// Chunks waiting each way: past that, the shell or the client waits.
const QUEUE: usize = 16;
const POLL: Duration = Duration::from_millis(50);
/// Silence after which the output of an ended shell is taken as complete, and
/// the most it is waited for.
const QUIET: Duration = Duration::from_millis(150);
const DRAIN: Duration = Duration::from_secs(2);
/// A client that is gone is noticed even if the shell prints nothing.
const PING: Duration = Duration::from_secs(5);

/// `workspace=1&cols=80&rows=24`.
fn number(query: &str, name: &str) -> Option<u32> {
    query.split('&').find_map(|pair| {
        let (key, value) = pair.split_once('=')?;
        (key == name).then(|| value.parse().ok()).flatten()
    })
}

pub(crate) fn asked(query: Option<&str>) -> Option<(u32, u16, u16)> {
    let query = query?;
    let size = |name| number(query, name).and_then(|n| u16::try_from(n).ok());
    Some((number(query, "workspace")?, size("cols")?, size("rows")?))
}

/// Starts the shell before answering, so that a refusal has its reason.
pub(crate) async fn open(
    terminals: Arc<Terminals>,
    folder: PathBuf,
    size: (u16, u16),
    upgrade: WebSocketUpgrade,
) -> Response {
    let started =
        tokio::task::spawn_blocking(move || terminals.open(&folder, &Shell::user(), size)).await;
    let opened = match started {
        Ok(Ok(opened)) => opened,
        Ok(Err(error)) => {
            let (status, code) = match error {
                TerminalError::TooMany => (StatusCode::TOO_MANY_REQUESTS, "too_many_terminals"),
                TerminalError::Closed => (StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
                TerminalError::Start(_) => {
                    tracing::error!(%error, "terminal failed");
                    (StatusCode::INTERNAL_SERVER_ERROR, "internal")
                }
            };
            return refuse(status, code, error.to_string());
        }
        Err(error) => {
            tracing::error!(%error, "terminal failed");
            return refuse(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                "the server failed; see its log",
            );
        }
    };
    upgrade
        .max_message_size(FROM_CLIENT)
        .max_frame_size(FROM_CLIENT)
        // Dropped without an upgrade, the terminal is closed all the same.
        .on_upgrade(move |socket| serve(socket, opened))
}

/// A pseudo-terminal only blocks: it is read and written on threads of its own.
fn pipes(
    mut reader: Box<dyn Read + Send>,
    mut writer: Box<dyn Write + Send>,
) -> (mpsc::Sender<Vec<u8>>, mpsc::Receiver<Vec<u8>>) {
    let (printed, output) = mpsc::channel(QUEUE);
    std::thread::spawn(move || {
        let mut chunk = [0; 8192];
        while let Ok(read @ 1..) = reader.read(&mut chunk) {
            // With nobody left, it is still read: Windows waits for that to
            // close the terminal.
            let _ = printed.blocking_send(chunk[..read].to_vec());
        }
    });
    let (input, mut typed) = mpsc::channel::<Vec<u8>>(QUEUE);
    std::thread::spawn(move || {
        while let Some(bytes) = typed.blocking_recv() {
            if writer
                .write_all(&bytes)
                .and_then(|()| writer.flush())
                .is_err()
            {
                return;
            }
        }
    });
    (input, output)
}

async fn serve(socket: WebSocket, (terminal, reader, writer): Opened) {
    let (input, mut output) = pipes(reader, writer);
    let (mut sink, mut stream) = socket.split();
    let terminal = Arc::new(terminal);
    let typing = {
        let terminal = terminal.clone();
        async move {
            while let Some(Ok(message)) = stream.next().await {
                match message {
                    Message::Binary(bytes) => {
                        if input.send(bytes.to_vec()).await.is_err() {
                            break;
                        }
                    }
                    Message::Text(text) => {
                        if let Ok(size) = serde_json::from_str::<TerminalResize>(&text)
                            && let Err(error) = terminal.resize(size.cols, size.rows)
                        {
                            tracing::warn!(%error, "could not resize the terminal");
                        }
                    }
                    Message::Close(_) => break,
                    Message::Ping(_) | Message::Pong(_) => {}
                }
            }
        }
    };
    let printing = async {
        let mut poll = tokio::time::interval(POLL);
        let mut ping = tokio::time::interval(PING);
        // When the shell ended: the exit code, when, and the last output.
        let mut ended: Option<(u32, Instant, Instant)> = None;
        loop {
            tokio::select! {
                chunk = output.recv() => {
                    let Some(chunk) = chunk else { break };
                    if sink.send(Message::Binary(chunk.into())).await.is_err() {
                        return;
                    }
                    if let Some((_, _, last)) = &mut ended {
                        *last = Instant::now();
                    }
                }
                _ = ping.tick() => {
                    if sink.send(Message::Ping(Vec::new().into())).await.is_err() {
                        return;
                    }
                }
                _ = poll.tick() => match ended {
                    None => {
                        ended = terminal.exit_code().map(|code| (code, Instant::now(), Instant::now()));
                    }
                    Some((_, since, last)) => {
                        if last.elapsed() >= QUIET || since.elapsed() >= DRAIN {
                            break;
                        }
                    }
                }
            }
        }
        // The output may end a moment before the shell is collected.
        let mut code = ended.map(|(code, ..)| code);
        for _ in 0..20 {
            code = code.or_else(|| terminal.exit_code());
            if code.is_some() {
                break;
            }
            tokio::time::sleep(POLL).await;
        }
        let exit = TerminalExit {
            code: code.unwrap_or(1),
        };
        if let Ok(text) = serde_json::to_string(&exit) {
            let _ = sink.send(Message::Text(text.into())).await;
        }
        let _ = sink.send(Message::Close(None)).await;
    };
    tokio::select! {
        () = typing => {}
        () = printing => {}
    }
    // Nothing more is sent: the reading thread must not wait for it.
    drop(output);
    // Killing waits for the shell to leave: off the async threads.
    let closed = tokio::task::spawn_blocking(move || terminal.close()).await;
    if let Err(error) = closed {
        tracing::warn!(%error, "could not close the terminal");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_query_names_a_folder_and_a_size() {
        assert_eq!(
            asked(Some("workspace=3&cols=80&rows=24")),
            Some((3, 80, 24))
        );
        assert_eq!(asked(Some("workspace=3&cols=80")), None);
        assert_eq!(asked(Some("workspace=3&cols=99999&rows=2")), None);
        assert_eq!(asked(None), None);
    }
}
