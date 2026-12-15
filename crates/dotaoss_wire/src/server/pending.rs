//! Reservations follow completed connections through the simulation's adoption inbox.
//!
//! One lightweight `tokio` actor task owns the per-source [`Places`] table and pending stream
//! slots directly (zero `std::sync::Mutex`, zero `Condvar`). Dropping a [`PendingStream`] sends
//! a lock-free release signal back to the actor so the slot returns immediately once adopted or
//! discarded by the simulation.

use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::mpsc as std_mpsc;
use std::time::Duration;

use tokio::runtime::Handle;
use tokio::sync::{mpsc, oneshot};

use super::{FrameStream, Group, Places, SpawnContext};
use crate::MonoTime;
use crate::time::Clock;

/// Completed TCP/WebSocket connections awaiting adoption; handshakes have a separate pool.
pub const MAX_PENDING_CONNECTIONS: usize = 64;

/// Time completed transports can spend waiting for the simulation to adopt them.
const PENDING_TIMEOUT: Duration = Duration::from_secs(10);

enum PendingCmd {
    Admit {
        peer: Option<IpAddr>,
        stream: Box<dyn FrameStream>,
        reply: oneshot::Sender<Option<PendingStream>>,
    },
    Take {
        id: u64,
        reply: std_mpsc::SyncSender<Option<Box<dyn FrameStream>>>,
    },
    Expire {
        id: u64,
    },
    #[cfg(test)]
    ExpireDue {
        reply: oneshot::Sender<()>,
    },
    Release {
        id: u64,
    },
}

struct PendingEntry {
    stream: Option<Box<dyn FrameStream>>,
    groups: Vec<Group>,
    due: MonoTime,
    expire_abort: Option<tokio::task::AbortHandle>,
}

#[derive(Clone)]
pub(super) struct PendingAdmissions {
    tx: mpsc::UnboundedSender<PendingCmd>,
}

impl PendingAdmissions {
    pub(super) fn start_on(handle: &Handle) -> Self {
        Self::start_on_clock(handle, Clock::Wall)
    }

    pub(super) fn start_on_clock(handle: &Handle, clock: Clock) -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        let actor_tx = tx.clone();
        let timer_handle = handle.clone();
        handle.spawn(run_actor(rx, actor_tx, timer_handle, clock));
        Self { tx }
    }

    /// Attempts to admit `stream` from `peer` into the bounded pending queue.
    ///
    /// Returns `None` (dropping `stream` immediately) when the global or per-source pending cap
    /// is full or the runtime is shutting down.
    pub(super) async fn admit(
        &self,
        peer: Option<IpAddr>,
        stream: Box<dyn FrameStream>,
    ) -> Option<Box<dyn FrameStream>> {
        let (reply_tx, reply_rx) = oneshot::channel();
        if self
            .tx
            .send(PendingCmd::Admit {
                peer,
                stream,
                reply: reply_tx,
            })
            .is_err()
        {
            return None;
        }
        reply_rx
            .await
            .ok()
            .flatten()
            .map(|pending| Box::new(pending) as Box<dyn FrameStream>)
    }

    #[cfg(test)]
    async fn expire_due(&self) {
        let (reply_tx, reply_rx) = oneshot::channel();
        if self
            .tx
            .send(PendingCmd::ExpireDue { reply: reply_tx })
            .is_ok()
        {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "actor drop means all pending sockets were already dropped"
            )]
            let _ = reply_rx.await;
        }
    }
}

async fn run_actor(
    mut rx: mpsc::UnboundedReceiver<PendingCmd>,
    actor_tx: mpsc::UnboundedSender<PendingCmd>,
    handle: Handle,
    clock: Clock,
) {
    let mut places = Places::default();
    let mut entries: HashMap<u64, PendingEntry> = HashMap::new();
    let mut next_id = 0u64;

    while let Some(cmd) = rx.recv().await {
        // Process any queued releases and expiries before admitting new connections so a
        // recently dropped PendingStream immediately frees its slot for newcomers.
        let mut batch = vec![cmd];
        while let Ok(more) = rx.try_recv() {
            batch.push(more);
        }
        let mut admits = Vec::new();
        for item in batch {
            match item {
                PendingCmd::Release { id } => {
                    if let Some(entry) = entries.remove(&id) {
                        if let Some(abort) = entry.expire_abort {
                            abort.abort();
                        }
                        places.release(&entry.groups);
                        drop(entry.stream);
                    }
                }
                PendingCmd::Expire { id } => {
                    if let Some(entry) = entries.get_mut(&id) {
                        // Drop the socket immediately while keeping `entries[id]` (and its
                        // queue slot + source reservation) until the consumer drops `PendingStream`.
                        drop(entry.stream.take());
                    }
                }
                #[cfg(test)]
                PendingCmd::ExpireDue { reply } => {
                    let now = clock.now();
                    for entry in entries.values_mut() {
                        if now >= entry.due {
                            drop(entry.stream.take());
                        }
                    }
                    #[expect(
                        clippy::let_underscore_must_use,
                        reason = "caller may have dropped reply receiver"
                    )]
                    let _ = reply.send(());
                }
                PendingCmd::Take { id, reply } => {
                    let now = clock.now();
                    let taken = entries.get_mut(&id).and_then(|entry| {
                        let stream = entry.stream.take();
                        if now < entry.due {
                            stream
                        } else {
                            drop(stream);
                            None
                        }
                    });
                    #[expect(
                        clippy::let_underscore_must_use,
                        reason = "adoption caller may have dropped its reply channel"
                    )]
                    let _ = reply.send(taken);
                }
                PendingCmd::Admit {
                    peer,
                    stream,
                    reply,
                } => admits.push((peer, stream, reply)),
            }
        }
        for (peer, stream, reply) in admits {
            if entries.len() >= MAX_PENDING_CONNECTIONS {
                drop(stream);
                #[expect(
                    clippy::let_underscore_must_use,
                    reason = "admit caller may have been cancelled"
                )]
                let _ = reply.send(None);
                continue;
            }
            let ip = peer.unwrap_or(Ipv4Addr::UNSPECIFIED.into());
            let Some(groups) = places.try_take(ip) else {
                drop(stream);
                #[expect(
                    clippy::let_underscore_must_use,
                    reason = "admit caller may have been cancelled"
                )]
                let _ = reply.send(None);
                continue;
            };
            let id = next_id;
            next_id = next_id.wrapping_add(1);
            let due = clock.now().saturating_add(PENDING_TIMEOUT);
            let expire_abort = clock.is_wall().then(|| {
                let expire_tx = actor_tx.clone();
                handle
                    .spawn(async move {
                        tokio::time::sleep(PENDING_TIMEOUT).await;
                        #[expect(
                            clippy::let_underscore_must_use,
                            reason = "pending actor may already have shut down"
                        )]
                        let _ = expire_tx.send(PendingCmd::Expire { id });
                    })
                    .abort_handle()
            });
            let stream_peer = stream.peer().or(peer);
            entries.insert(
                id,
                PendingEntry {
                    stream: Some(stream),
                    groups,
                    due,
                    expire_abort,
                },
            );
            let pending = PendingStream {
                id,
                peer: stream_peer,
                tx: actor_tx.clone(),
            };
            if reply.send(Some(pending)).is_err()
                && let Some(entry) = entries.remove(&id)
            {
                if let Some(abort) = entry.expire_abort {
                    abort.abort();
                }
                places.release(&entry.groups);
                drop(entry.stream);
            }
        }
    }
}

struct PendingStream {
    id: u64,
    peer: Option<IpAddr>,
    tx: mpsc::UnboundedSender<PendingCmd>,
}

impl PendingStream {
    fn take(&self) -> io::Result<Box<dyn FrameStream>> {
        let (reply_tx, reply_rx) = std_mpsc::sync_channel(1);
        self.tx
            .send(PendingCmd::Take {
                id: self.id,
                reply: reply_tx,
            })
            .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "pending admission expired"))?;
        match reply_rx.recv() {
            Ok(Some(stream)) => Ok(stream),
            Ok(None) | Err(_) => Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "pending admission expired",
            )),
        }
    }
}

impl Drop for PendingStream {
    fn drop(&mut self) {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "pending actor may already have shut down during server teardown"
        )]
        let _ = self.tx.send(PendingCmd::Release { id: self.id });
    }
}

impl FrameStream for PendingStream {
    fn peer(&self) -> Option<IpAddr> {
        self.peer
    }

    fn spawn_tasks(self: Box<Self>, ctx: SpawnContext) -> io::Result<()> {
        let inner = self.take()?;
        drop(self);
        inner.spawn_tasks(ctx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::VirtualClock;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    struct Watched(Arc<AtomicUsize>, Arc<AtomicBool>);

    impl FrameStream for Watched {
        fn spawn_tasks(self: Box<Self>, _: SpawnContext) -> io::Result<()> {
            panic!("the test drops the pending transport before spawning");
        }
    }

    impl Drop for Watched {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::AcqRel);
            self.1.store(true, Ordering::Release);
        }
    }

    #[test]
    fn pending_transports_expire_while_their_queue_slots_stay_reserved() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("runtime");
        runtime.block_on(async {
            let vclock = VirtualClock::new();
            let pool = PendingAdmissions::start_on_clock(
                &Handle::current(),
                Clock::Virtual(vclock.clone()),
            );
            let dropped_count = Arc::new(AtomicUsize::new(0));
            let dropped = Arc::new(AtomicBool::new(false));
            let mut pending = Vec::new();
            for source in 1..=MAX_PENDING_CONNECTIONS {
                let ip = Some(Ipv4Addr::new(127, 0, 0, source as u8).into());
                let entry = pool
                    .admit(
                        ip,
                        Box::new(Watched(Arc::clone(&dropped_count), Arc::clone(&dropped))),
                    )
                    .await
                    .expect("admitted pending entry");
                pending.push(entry);
            }
            vclock.set_elapsed(PENDING_TIMEOUT - Duration::from_nanos(1));
            pool.expire_due().await;
            assert!(!dropped.load(Ordering::Acquire));

            vclock.set_elapsed(PENDING_TIMEOUT);
            pool.expire_due().await;
            assert_eq!(
                dropped_count.load(Ordering::Acquire),
                MAX_PENDING_CONNECTIONS
            );
            assert!(dropped.load(Ordering::Acquire));

            let fresh = Some(Ipv4Addr::new(127, 0, 0, 200).into());
            assert!(
                pool.admit(
                    fresh,
                    Box::new(Watched(
                        Arc::new(AtomicUsize::new(0)),
                        Arc::new(AtomicBool::new(false)),
                    )),
                )
                .await
                .is_none(),
                "the queue still holds all of its entries"
            );

            drop(pending.pop());
            assert!(
                pool.admit(
                    fresh,
                    Box::new(Watched(
                        Arc::new(AtomicUsize::new(0)),
                        Arc::new(AtomicBool::new(false)),
                    )),
                )
                .await
                .is_some(),
                "consuming one entry returns its slot"
            );
        });
    }

    #[test]
    fn a_pending_transport_cannot_be_adopted_after_its_deadline_even_before_cleanup_runs() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("runtime");
        runtime.block_on(async {
            let vclock = VirtualClock::new();
            let pool = PendingAdmissions::start_on_clock(
                &Handle::current(),
                Clock::Virtual(vclock.clone()),
            );
            let dropped_count = Arc::new(AtomicUsize::new(0));
            let dropped = Arc::new(AtomicBool::new(false));
            let (reply_tx, reply_rx) = oneshot::channel();
            pool.tx
                .send(PendingCmd::Admit {
                    peer: None,
                    stream: Box::new(Watched(Arc::clone(&dropped_count), Arc::clone(&dropped))),
                    reply: reply_tx,
                })
                .expect("send admit");
            let pending = reply_rx.await.expect("reply").expect("admitted");
            vclock.set_elapsed(PENDING_TIMEOUT);
            let (take_tx, take_rx) = std_mpsc::sync_channel(1);
            pool.tx
                .send(PendingCmd::Take {
                    id: pending.id,
                    reply: take_tx,
                })
                .expect("send take");
            tokio::task::yield_now().await;
            assert!(take_rx.try_recv().expect("take reply").is_none());
            assert!(dropped.load(Ordering::Acquire));
        });
    }
}
