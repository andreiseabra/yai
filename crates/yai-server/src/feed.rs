//! The event stream of the session on the app's screen, handed to the webview.
//! One at a time: opening another drops the one before, and the server stops
//! the turn of a session nobody watches (a question waits).

use std::sync::{Mutex, MutexGuard, PoisonError};

use futures_util::StreamExt;
use tokio::task::AbortHandle;
use yai_core::CoreClient;
use yai_protocol::{Event, SessionId};

use crate::client::Remote;

#[derive(Default)]
struct Open {
    /// Counts the times the page was loaded again.
    generation: u32,
    reading: Option<AbortHandle>,
}

#[derive(Default)]
pub struct Feed(Mutex<Open>);

impl Feed {
    fn lock(&self) -> MutexGuard<'_, Open> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Taken before anything slow: [`Self::watch`] refuses it if the page was
    /// loaded again meanwhile.
    pub fn generation(&self) -> u32 {
        self.lock().generation
    }

    /// Gives `deliver` the events of `id` until it returns false. What is sent
    /// after this returns is not missed.
    pub fn watch(
        &self,
        remote: &Remote,
        id: SessionId,
        generation: u32,
        deliver: impl Fn(Event) -> bool + Send + 'static,
    ) -> bool {
        let mut open = self.lock();
        if open.generation != generation {
            return false;
        }
        let mut events = remote.events(id);
        let task = tokio::spawn(async move {
            while let Some(event) = events.next().await {
                if !deliver(event) {
                    return;
                }
            }
        });
        if let Some(before) = open.reading.replace(task.abort_handle()) {
            before.abort();
        }
        true
    }

    /// The page is gone.
    pub fn close(&self) {
        let mut open = self.lock();
        open.generation += 1;
        if let Some(reading) = open.reading.take() {
            reading.abort();
        }
    }
}
