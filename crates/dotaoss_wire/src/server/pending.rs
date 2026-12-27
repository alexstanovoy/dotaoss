//! Reservations follow completed connections through the simulation's adoption inbox.
//!
//! One lightweight `tokio` actor task owns the per-source [`Places`] table and pending stream
//! slots directly (zero `std::sync::Mutex`, zero `Condvar`). Dropping a [`PendingStream`] sends
//! a lock-free release signal back to the actor so the slot returns immediately once adopted or
//! discarded by the simulation.

use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

use tokio::runtime::Handle;
use tokio::sync::{mpsc, oneshot};

#[cfg(any(test, feature = "test-support"))]
use super::AdmissionDeadlines;
use super::admission_deadlines::{TaskClock, TaskObserver, spawn_tracked};
use super::{FrameStream, NetEvent, Places, ReadEnd, ReservedGroups, SpawnContext};
use crate::MonoTime;
#[cfg(test)]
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
    Adopt {
        id: u64,
        ctx: Box<SpawnContext>,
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
    #[cfg(any(test, feature = "test-support"))]
    Count {
        reply: oneshot::Sender<usize>,
    },
}

struct PendingEntry {
    stream: Option<Box<dyn FrameStream>>,
    groups: ReservedGroups,
    due: MonoTime,
    expire_abort: Option<tokio::task::AbortHandle>,
}

#[derive(Clone)]
enum PendingClock {
    Task(TaskClock),
    #[cfg(test)]
    Virtual(crate::VirtualClock),
}

impl PendingClock {
    fn now(&self) -> MonoTime {
        match self {
            Self::Task(clock) => clock.now(),
            #[cfg(test)]
            Self::Virtual(clock) => clock.now(),
        }
    }

    fn uses_tokio_timers(&self) -> bool {
        matches!(self, Self::Task(_))
    }
}

#[derive(Clone)]
pub struct PendingAdmissions {
    tx: mpsc::UnboundedSender<PendingCmd>,
}

impl PendingAdmissions {
    #[cfg(test)]
    pub(super) fn start_on(handle: &Handle) -> Self {
        Self::start_with_task_clock(handle, TaskClock::Wall, None)
    }

    pub(super) fn start_with_task_clock(
        handle: &Handle,
        clock: TaskClock,
        observer: Option<TaskObserver>,
    ) -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        let actor_tx = tx.clone();
        let timer_handle = handle.clone();
        let timer_observer = observer.clone();
        let _abort = spawn_tracked(
            handle,
            observer.as_ref(),
            run_actor(
                rx,
                actor_tx,
                timer_handle,
                PendingClock::Task(clock),
                timer_observer,
            ),
        );
        Self { tx }
    }

    /// Starts a pending-admission pool attached to `deadlines` (sharing its deterministic clock
    /// and task-panic observer in tests and fuzz targets).
    #[cfg(any(test, feature = "test-support"))]
    pub fn start_with_deadlines(deadlines: &AdmissionDeadlines) -> io::Result<Self> {
        let (handle, _guard) = deadlines.runtime_handle()?;
        Ok(Self::start_with_task_clock(
            &handle,
            deadlines.task_clock(),
            deadlines.task_observer(),
        ))
    }

    #[cfg(test)]
    pub(super) fn start_on_clock(handle: &Handle, clock: Clock) -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        let actor_tx = tx.clone();
        let timer_handle = handle.clone();
        let pending_clock = match clock {
            Clock::Wall => PendingClock::Task(TaskClock::Wall),
            Clock::Virtual(virtual_clock) => PendingClock::Virtual(virtual_clock),
        };
        handle.spawn(run_actor(rx, actor_tx, timer_handle, pending_clock, None));
        Self { tx }
    }

    /// How many connections the pool holds, once it has done all it was told to before.
    #[cfg(any(test, feature = "test-support"))]
    pub async fn active_count(&self) -> usize {
        let (reply, count) = oneshot::channel();
        drop(self.tx.send(PendingCmd::Count { reply }));
        count.await.unwrap_or(0)
    }

    /// Attempts to admit `stream` from `peer` into the bounded pending queue.
    ///
    /// Returns `None` (dropping `stream` immediately) when the global or per-source pending cap
    /// is full or the runtime is shutting down.
    pub(crate) async fn admit(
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
    clock: PendingClock,
    observer: Option<TaskObserver>,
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
        #[cfg(any(test, feature = "test-support"))]
        let mut counts = Vec::new();
        for item in batch {
            match item {
                PendingCmd::Release { id } => {
                    if let Some(entry) = entries.remove(&id) {
                        if let Some(abort) = entry.expire_abort {
                            abort.abort();
                        }
                        places.release(entry.groups);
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
                    #[expect(
                        clippy::iter_over_hash_type,
                        reason = "test-only expiry sweep drops expired streams independently of order"
                    )]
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
                PendingCmd::Adopt { id, ctx } => {
                    let now = clock.now();
                    let live_stream = entries.remove(&id).and_then(|entry| {
                        if let Some(abort) = entry.expire_abort {
                            abort.abort();
                        }
                        places.release(entry.groups);
                        let stream = entry.stream;
                        if now < entry.due {
                            stream
                        } else {
                            drop(stream);
                            None
                        }
                    });
                    if let Some(stream) = live_stream {
                        let events = ctx.events.clone();
                        let player_id = ctx.receiver.id;
                        if stream.spawn_tasks(*ctx).is_err() {
                            #[expect(
                                clippy::let_underscore_must_use,
                                reason = "server event loop may already have exited"
                            )]
                            let _ = events.send(NetEvent::Disconnected(player_id));
                        }
                    } else {
                        let ctx = *ctx;
                        #[expect(
                            clippy::let_underscore_must_use,
                            reason = "server event loop may already have exited"
                        )]
                        let _ = ctx.events.send(ctx.receiver.end(ReadEnd::Gone));
                    }
                }
                PendingCmd::Admit {
                    peer,
                    stream,
                    reply,
                } => admits.push((peer, stream, reply)),
                #[cfg(any(test, feature = "test-support"))]
                PendingCmd::Count { reply } => counts.push(reply),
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
            let expire_abort = clock.uses_tokio_timers().then(|| {
                let expire_tx = actor_tx.clone();
                spawn_tracked(&handle, observer.as_ref(), async move {
                    tokio::time::sleep(PENDING_TIMEOUT).await;
                    #[expect(
                        clippy::let_underscore_must_use,
                        reason = "pending actor may already have shut down"
                    )]
                    let _ = expire_tx.send(PendingCmd::Expire { id });
                })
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
                id: Some(id),
                peer: stream_peer,
                tx: actor_tx.clone(),
            };
            if reply.send(Some(pending)).is_err()
                && let Some(entry) = entries.remove(&id)
            {
                if let Some(abort) = entry.expire_abort {
                    abort.abort();
                }
                places.release(entry.groups);
                drop(entry.stream);
            }
        }
        #[cfg(any(test, feature = "test-support"))]
        for reply in counts {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "caller may have dropped reply receiver"
            )]
            let _ = reply.send(entries.len());
        }
    }
}

struct PendingStream {
    id: Option<u64>,
    peer: Option<IpAddr>,
    tx: mpsc::UnboundedSender<PendingCmd>,
}

impl Drop for PendingStream {
    fn drop(&mut self) {
        if let Some(id) = self.id.take() {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "pending actor may already have shut down during server teardown"
            )]
            let _ = self.tx.send(PendingCmd::Release { id });
        }
    }
}

impl FrameStream for PendingStream {
    fn peer(&self) -> Option<IpAddr> {
        self.peer
    }

    fn spawn_tasks(mut self: Box<Self>, ctx: SpawnContext) -> io::Result<()> {
        let Some(id) = self.id.take() else {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "pending admission already consumed",
            ));
        };
        // Strictly one-way handoff: never block the simulation thread waiting for the I/O thread.
        self.tx
            .send(PendingCmd::Adopt {
                id,
                ctx: Box::new(ctx),
            })
            .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "pending admission expired"))?;
        Ok(())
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
        use crate::server::{
            AdmissionDeadlines, Connection, DEFAULT_MESSAGES_PER_SEC, HELLO_DEADLINE,
            InboundBudget, Linger, LiveConnections, Terms,
        };
        use dotaoss_proto::PlayerId;
        use std::sync::atomic::AtomicU32;
        use std::sync::mpsc as std_mpsc;

        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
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
            let pending = pool
                .admit(
                    None,
                    Box::new(Watched(Arc::clone(&dropped_count), Arc::clone(&dropped))),
                )
                .await
                .expect("admitted");

            vclock.set_elapsed(PENDING_TIMEOUT);
            let (events, incoming) = std_mpsc::channel();
            let inbound = InboundBudget::default();
            let live = LiveConnections::default();
            let world_tick = Arc::new(AtomicU32::new(0));
            let deadlines = AdmissionDeadlines::from_handle(Handle::current());
            let terms = Terms {
                events: &events,
                inbound: &inbound,
                idle_timeout: None,
                messages_per_sec: DEFAULT_MESSAGES_PER_SEC,
                world_tick: &world_tick,
                live: &live,
                linger: &Linger::SERVED,
                build_id: crate::test_config().build_id,
            };
            // One-way adoption returns immediately without blocking the caller; the actor drops
            // the expired stream instead of spawning it and emits `Disconnected`.
            let conn = Connection::spawn(PlayerId(7), pending, &terms, &deadlines, HELLO_DEADLINE)
                .expect("non-blocking handoff succeeds");
            tokio::task::yield_now().await;
            assert!(dropped.load(Ordering::Acquire));
            assert!(matches!(
                incoming.try_recv().expect("disconnected event"),
                NetEvent::Disconnected(PlayerId(7))
            ));
            drop(conn);
        });
    }

    #[test]
    fn pending_admissions_handles_64_distinct_ipv6_48s_and_recovers_on_drop() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("runtime");
        runtime.block_on(async {
            let vclock = VirtualClock::new();
            let pool = PendingAdmissions::start_on_clock(
                &Handle::current(),
                Clock::Virtual(vclock.clone()),
            );
            let mut pending = Vec::new();
            for prefix in 0..MAX_PENDING_CONNECTIONS {
                let ip: IpAddr = format!("2001:db8:{prefix:x}:1::1")
                    .parse()
                    .expect("valid IPv6");
                let entry = pool
                    .admit(
                        Some(ip),
                        Box::new(Watched(
                            Arc::new(AtomicUsize::new(0)),
                            Arc::new(AtomicBool::new(false)),
                        )),
                    )
                    .await
                    .expect("64 distinct IPv6 /48s fill all 128 Places slots");
                pending.push(entry);
            }
            let overflow_ip: IpAddr = "2001:db8:ffff:1::1".parse().expect("valid IPv6");
            assert!(
                pool.admit(
                    Some(overflow_ip),
                    Box::new(Watched(
                        Arc::new(AtomicUsize::new(0)),
                        Arc::new(AtomicBool::new(false)),
                    )),
                )
                .await
                .is_none(),
                "65th distinct IPv6 /48 must be rejected at global cap"
            );
            drop(pending.pop());
            assert!(
                pool.admit(
                    Some(overflow_ip),
                    Box::new(Watched(
                        Arc::new(AtomicUsize::new(0)),
                        Arc::new(AtomicBool::new(false)),
                    )),
                )
                .await
                .is_some(),
                "dropping one pending IPv6 /48 frees both group slots for a fresh /48"
            );
        });
    }
}
