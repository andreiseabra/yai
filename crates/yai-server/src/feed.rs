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

/// The one piece of background work that still matters, such as the guess of
/// the next prompt: asking for another, or giving up, drops the one before,
/// and with it its request to the server.
#[derive(Default)]
pub struct Latest(Mutex<(u64, Option<AbortHandle>)>);

impl Latest {
    fn lock(&self) -> MutexGuard<'_, (u64, Option<AbortHandle>)> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Gives up on what runs, and on what was asked for and has not started.
    pub fn cancel(&self) {
        Self::give_up(&mut self.lock());
    }

    fn give_up(latest: &mut (u64, Option<AbortHandle>)) {
        latest.0 += 1;
        if let Some(running) = latest.1.take() {
            running.abort();
        }
    }

    /// Taken before anything slow: [`Self::run`] refuses it if given up since.
    pub fn ticket(&self) -> u64 {
        let mut latest = self.lock();
        Self::give_up(&mut latest);
        latest.0
    }

    /// The result of `work`, or none if it was given up on.
    pub async fn run<T: Send + 'static>(
        &self,
        ticket: u64,
        work: impl Future<Output = T> + Send + 'static,
    ) -> Option<T> {
        let task = {
            let mut latest = self.lock();
            if latest.0 != ticket {
                return None;
            }
            let task = tokio::spawn(work);
            latest.1 = Some(task.abort_handle());
            task
        };
        task.await.ok()
    }
}

#[cfg(test)]
mod latest_tests {
    use std::sync::Arc;
    use std::time::Duration;

    use super::*;

    #[test]
    fn two_callers_never_share_a_ticket() {
        let latest = Latest::default();
        let mut all: Vec<u64> = std::thread::scope(|scope| {
            let take = || (0..20_000).map(|_| latest.ticket()).collect::<Vec<_>>();
            let threads: Vec<_> = (0..4).map(|_| scope.spawn(take)).collect();
            threads
                .into_iter()
                .flat_map(|t| t.join().expect("thread"))
                .collect()
        });
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), 80_000);
    }

    #[tokio::test]
    async fn giving_up_drops_the_work_and_a_stale_ticket_starts_none() {
        let latest = Arc::new(Latest::default());
        let alive = Arc::new(());
        let held = alive.clone();
        let ticket = latest.ticket();
        let running = latest.clone();
        let waiting = tokio::spawn(async move {
            running
                .run(ticket, async move {
                    let _held = held;
                    std::future::pending::<()>().await;
                })
                .await
        });
        while Arc::strong_count(&alive) < 2 {
            tokio::task::yield_now().await;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
        latest.cancel();
        assert_eq!(waiting.await.expect("join"), None);
        assert_eq!(Arc::strong_count(&alive), 1);
        assert_eq!(latest.run(ticket, async { 1 }).await, None);
        let next = latest.ticket();
        assert_eq!(latest.run(next, async { 2 }).await, Some(2));
    }
}
