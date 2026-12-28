//! The PDM's side of the app's threads: a tokio
//! runtime of its own beside the UI, running `pdm-client`. No GPUI.
//!
//! A job is an async block given the [`Client`] (or none, before signing
//! in); what it answers is a closure the UI thread applies to the
//! [`AppState`] on its next tick, so a job's result lands where its
//! command left off, in order, without a reply type per method. The
//! client's notices (events, offline, a head moved on) come the same way.
//! A job made for an earlier connection (the server changed, signed out)
//! is dropped by its generation: what it says is about another server.
//! Jobs that are no connection's (Check, signing in, the keychain, Set Up
//! on This Computer) are [`PdmWorker::spawn_any`]'s: a reconnect
//! never drops them (where it dropped Check's and Sign
//! In's answers), and their answers see for themselves whether they still
//! apply.

use crate::app_state::AppState;
use crate::pdm_link::Link;
use futures::future::BoxFuture;
use std::sync::{Arc, Mutex};

/// What a job hands back to the UI thread.
pub(crate) type Apply = Box<dyn FnOnce(&mut AppState) + Send>;

/// The client while signed in; jobs take it when they start.
pub(crate) type Slot = Arc<Mutex<Option<Arc<Link>>>>;

pub(crate) struct PdmWorker {
    runtime: tokio::runtime::Runtime,
    replies_tx: crossbeam_channel::Sender<(u64, Apply)>,
    replies: crossbeam_channel::Receiver<(u64, Apply)>,
    pub(crate) client: Slot,
    /// Jobs not answered yet: the harness and tests wait for them.
    pub(crate) in_flight: usize,
    /// The server speaks another version of the API: no call goes to it,
    /// each answered as if it could not be reached
    /// (`pdm_version`).
    pub(crate) refused: bool,
    /// Bumped by a new connection; an answer for an older one is dropped.
    pub(crate) generation: u64,
    /// Stops the current connection's listener (dropped by [`Self::reset`]):
    /// it holds its client, and with it the cache's lock, which the next
    /// connection needs.
    listening: Option<tokio::sync::oneshot::Sender<()>>,
}

impl PdmWorker {
    pub(crate) fn new() -> std::io::Result<PdmWorker> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("cad-pdm")
            .enable_all()
            .build()?;
        let (replies_tx, replies) = crossbeam_channel::unbounded();
        Ok(PdmWorker {
            runtime,
            replies_tx,
            replies,
            client: Arc::new(Mutex::new(None)),
            in_flight: 0,
            refused: false,
            generation: 0,
            listening: None,
        })
    }

    /// The client, when signed in and connected once.
    pub(crate) fn client(&self) -> Option<Arc<Link>> {
        self.client.lock().expect("the client").clone()
    }

    /// Runs `job` on the runtime; its answer is applied on a later tick.
    pub(crate) fn spawn(
        &mut self,
        job: impl FnOnce() -> BoxFuture<'static, Apply> + Send + 'static,
    ) {
        let tx = self.replies_tx.clone();
        let generation = self.generation;
        self.in_flight += 1;
        self.runtime.spawn(async move {
            let apply = job().await;
            let _ = tx.send((generation, apply));
        });
    }

    /// Runs `job`, a connection's or not: its answer is applied whatever
    /// connection there is by then, so it checks for itself that it still
    /// applies (the server typed is the one it asked). `job` may tell how
    /// far it is through [`Progress`] meanwhile.
    pub(crate) fn spawn_any(
        &mut self,
        job: impl FnOnce(Progress) -> BoxFuture<'static, Apply> + Send + 'static,
    ) {
        let tx = self.replies_tx.clone();
        let progress = Progress(tx.clone());
        self.in_flight += 1;
        self.runtime.spawn(async move {
            let apply = job(progress).await;
            let _ = tx.send((ANY, apply));
        });
    }

    /// Runs `job` with the client; without one (not signed in, or the
    /// server never reached), `offline` answers at once.
    pub(crate) fn with_client(
        &mut self,
        job: impl FnOnce(Arc<Link>) -> BoxFuture<'static, Apply> + Send + 'static,
        offline: impl FnOnce(&mut AppState) + Send + 'static,
    ) {
        match self.client().filter(|_| !self.refused) {
            Some(c) => self.spawn(move || job(c)),
            None => {
                let generation = self.generation;
                self.in_flight += 1;
                let _ = self.replies_tx.send((generation, Box::new(offline)));
            }
        }
    }

    /// A stream the runtime keeps reading (the client's notices): each
    /// item's answer applied in turn, counted as no job.
    pub(crate) fn listen(&mut self, client: Arc<Link>, each: fn(crate::pdm_link::Notice) -> Apply) {
        let tx = self.replies_tx.clone();
        let generation = self.generation;
        let (stop, mut stopped) = tokio::sync::oneshot::channel::<()>();
        self.listening = Some(stop);
        // what moves, as the client tells it (`pdm_transfers`): the
        // latest each time, never a queue of them
        let mut board = Some(client.transfers());
        self.runtime.spawn(async move {
            // the client's next notice, kept going across the transfers' changes: dropped half-way by one, an event that fetches (a head moving on) would be lost, its fetch left at 0% and the tab on the version before
            let mut next = Box::pin(client.next());
            loop {
                let changed = async {
                    match board.as_mut() {
                        Some(b) => b.changed().await.is_ok(),
                        None => std::future::pending().await,
                    }
                };
                let n = tokio::select! {
                    n = &mut next => {
                        next = Box::pin(client.next());
                        n
                    }
                    ok = changed => {
                        match board.as_mut().filter(|_| ok) {
                            Some(b) => {
                                let t = b.borrow_and_update().clone();
                                let apply: Apply = Box::new(move |s: &mut AppState| {
                                    s.pdm_transfers_told(t)
                                });
                                if tx.send((generation | NOTICE, apply)).is_err() {
                                    break;
                                }
                            }
                            // its board gone: no more to watch
                            None => board = None,
                        }
                        continue;
                    }
                    // another connection: this one's client let go
                    _ = &mut stopped => break,
                };
                // ended by itself: Imbrex Link's program stopped, so the
                // app starts it again. The client in this process ends its
                // notices only after SignedOut, handled as that: told
                // "stopped" too (both in one batch of answers, the same
                // generation), it would reconnect with the refused token
                let Some(n) = n else {
                    if client.is_program() {
                        let ended: Apply = Box::new(move |s: &mut AppState| s.pdm_link_ended());
                        let _ = tx.send((generation | NOTICE, ended));
                    }
                    break;
                };
                // a notice is no job: counted as answered at once
                if tx.send((generation | NOTICE, each(n))).is_err() {
                    break;
                }
            }
        });
    }

    /// [`Self::with_client`] for what the user did to a document (Add,
    /// Commit, a lock, Open): its answer is applied after a reconnect too,
    /// as long as it is the same organisation's, so what it set going
    /// (`committing`, `opening`) never stays set for good and an Add the
    /// server took is never left looking undone.
    pub(crate) fn with_client_kept(
        &mut self,
        job: impl FnOnce(Arc<Link>) -> BoxFuture<'static, Apply> + Send + 'static,
        offline: impl FnOnce(&mut AppState) + Send + 'static,
    ) {
        let Some(c) = self.client().filter(|_| !self.refused) else {
            return self.with_client(
                |_| Box::pin(async { Box::new(|_: &mut AppState| {}) as Apply }),
                offline,
            );
        };
        let org = c.me().org.id;
        self.spawn_any(move |_| {
            let answer = job(c);
            Box::pin(async move {
                let apply = answer.await;
                Box::new(move |s: &mut AppState| {
                    if s.pdm.me.as_ref().map(|m| m.org.id) == Some(org) {
                        apply(s);
                    }
                }) as Apply
            })
        });
    }

    /// The answers that came back, oldest first, with whether each is for
    /// the current connection.
    pub(crate) fn take(&mut self) -> Vec<(bool, Apply)> {
        let mut out = Vec::new();
        while let Ok((generation, apply)) = self.replies.try_recv() {
            if generation & NOTICE == 0 {
                self.in_flight = self.in_flight.saturating_sub(1);
            }
            let current = generation & ANY != 0 || generation & !NOTICE == self.generation;
            out.push((current, apply));
        }
        out
    }

    /// A new connection: what is under way for the old one is dropped when
    /// it answers, and its client let go.
    pub(crate) fn reset(&mut self) {
        self.generation += 1;
        *self.client.lock().expect("the client") = None;
        self.listening = None;
    }
}

/// Marks an answer as a notice's (the top bit of its generation).
const NOTICE: u64 = 1 << 63;
/// Marks an answer as applying whatever the connection
/// ([`PdmWorker::spawn_any`]).
const ANY: u64 = 1 << 62;

/// How far a [`PdmWorker::spawn_any`] job is: each word applied as it
/// comes, before the job's answer.
#[derive(Clone)]
pub(crate) struct Progress(crossbeam_channel::Sender<(u64, Apply)>);

impl Progress {
    pub(crate) fn say(&self, apply: impl FnOnce(&mut AppState) + Send + 'static) {
        let _ = self.0.send((ANY | NOTICE, Box::new(apply)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_for_an_earlier_connection_is_told_apart() {
        let mut w = PdmWorker::new().unwrap();
        w.spawn(|| Box::pin(async { Box::new(|_: &mut AppState| {}) as Apply }));
        // wait for it
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while w.replies.is_empty() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        w.reset();
        let got = w.take();
        assert_eq!(got.len(), 1);
        assert!(!got[0].0, "made before the reset: not this connection's");
        assert_eq!(w.in_flight, 0);
    }

    #[test]
    fn a_job_of_no_connection_outlives_a_reconnect() {
        let mut w = PdmWorker::new().unwrap();
        w.spawn_any(|progress| {
            Box::pin(async move {
                progress.say(|_| {});
                Box::new(|_: &mut AppState| {}) as Apply
            })
        });
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while w.replies.len() < 2 && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        // Check asked, then the keychain's answer reconnected
        w.reset();
        let got = w.take();
        assert_eq!(got.len(), 2, "its progress, then its answer");
        assert!(got.iter().all(|(current, _)| *current));
        assert_eq!(w.in_flight, 0, "progress is no job; the answer was one");
    }

    #[test]
    fn without_a_client_the_offline_answer_comes_at_once() {
        let mut w = PdmWorker::new().unwrap();
        w.with_client(
            |_| Box::pin(async { Box::new(|_: &mut AppState| {}) as Apply }),
            |_| {},
        );
        assert_eq!(w.in_flight, 1);
        let got = w.take();
        assert_eq!(got.len(), 1);
        assert!(got[0].0);
        assert_eq!(w.in_flight, 0);
    }
}
