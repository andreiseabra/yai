//! The app's terminals: each one carries a stream of the server to the webview
//! and back, and holds the output the webview has not yet drawn.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tokio::sync::{Semaphore, mpsc};
use tokio::task::AbortHandle;
use yai_protocol::ApiError;

use crate::client::{Remote, TerminalMessage};

/// Output sent and not yet acknowledged: past that, the shell waits.
pub const WINDOW: usize = 1 << 20;
/// What is typed goes in pieces the server takes.
const PIECE: usize = 32 * 1024;

enum Typed {
    Input(Vec<u8>),
    Resize(u16, u16),
}

struct Relay {
    typed: mpsc::UnboundedSender<Typed>,
    credit: Arc<Semaphore>,
    tasks: [AbortHandle; 3],
}

impl Drop for Relay {
    /// Ends the connection, which ends the terminal.
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

#[derive(Default)]
struct Open {
    last: u32,
    /// Counts the times everything was closed.
    generation: u32,
    relays: HashMap<u32, Relay>,
}

#[derive(Default)]
pub struct Relays(Mutex<Open>);

impl Relays {
    fn lock(&self) -> MutexGuard<'_, Open> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Opens a terminal of the folder `workspace`. `deliver` gets its output
    /// until it returns false.
    pub async fn open(
        &self,
        remote: &Remote,
        workspace: u32,
        cols: u16,
        rows: u16,
        deliver: impl Fn(TerminalMessage) -> bool + Send + 'static,
    ) -> Result<u32, ApiError> {
        let generation = self.lock().generation;
        let (sender, mut output) = remote.terminal(workspace, cols, rows).await?;
        let (typed, mut queued) = mpsc::unbounded_channel();
        let credit = Arc::new(Semaphore::new(WINDOW));
        let window = credit.clone();
        let printing = tokio::spawn(async move {
            while let Some(message) = output.next().await {
                if let TerminalMessage::Output(bytes) = &message {
                    let size = u32::try_from(bytes.len().min(WINDOW)).unwrap_or(u32::MAX);
                    // Never closed.
                    let Ok(permit) = window.acquire_many(size).await else {
                        return;
                    };
                    permit.forget();
                }
                if !deliver(message) {
                    return;
                }
            }
        });
        let writing = sender.hang_up();
        let typing = tokio::spawn(async move {
            while let Some(typed) = queued.recv().await {
                match typed {
                    Typed::Input(bytes) => {
                        for piece in bytes.chunks(PIECE) {
                            sender.input(piece.to_vec()).await;
                        }
                    }
                    Typed::Resize(cols, rows) => sender.resize(cols, rows).await,
                }
            }
        });
        let relay = Relay {
            typed,
            credit,
            tasks: [printing.abort_handle(), typing.abort_handle(), writing],
        };
        let mut open = self.lock();
        // Whoever asked is gone: dropping the relay ends the shell.
        if open.generation != generation {
            return Err(ApiError {
                code: "unavailable".into(),
                message: "the window was loaded again".into(),
            });
        }
        open.last += 1;
        let id = open.last;
        open.relays.insert(id, relay);
        Ok(id)
    }

    fn tell(&self, id: u32, typed: Typed) {
        if let Some(relay) = self.lock().relays.get(&id) {
            // A terminal that ended takes no more.
            let _ = relay.typed.send(typed);
        }
    }

    pub fn write(&self, id: u32, bytes: Vec<u8>) {
        self.tell(id, Typed::Input(bytes));
    }

    pub fn resize(&self, id: u32, cols: u16, rows: u16) {
        self.tell(id, Typed::Resize(cols, rows));
    }

    /// `bytes` of output were drawn.
    pub fn ack(&self, id: u32, bytes: usize) {
        if let Some(relay) = self.lock().relays.get(&id) {
            let room = WINDOW.saturating_sub(relay.credit.available_permits());
            relay.credit.add_permits(bytes.min(room));
        }
    }

    pub fn close(&self, id: u32) {
        self.lock().relays.remove(&id);
    }

    pub fn close_all(&self) {
        let mut open = self.lock();
        open.generation += 1;
        open.relays.clear();
    }
}
