//! Only data messages consume this budget. Terminal events always retain their control path.
//!
//! A peer is held to what it sent itself: the messages it has queued and the simulation has not
//! yet heard are bounded per peer, and a peer over that bound is breached. The queue all peers
//! share is bounded too, but running out of it is nobody's fault: the reader that finds it full
//! waits (the socket backs up behind it) until the simulation frees room, and never disconnects
//! the peer. The room is split by standing so that peers which cost nothing to open (strangers
//! and spectators) cannot take what seated players need: a seat's messages draw on a share only
//! seats use.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use bota_proto::ClientMsg;
use bota_proto::limits::MAX_SEATS;

/// Reserve the worst-case wire payload per message; decoded object overhead is count-bounded too.
/// This is the queue of the peers that hold no seat.
pub const MAX_QUEUED_CLIENT_MESSAGES: usize = (1 << 20) / bota_proto::MAX_CLIENT_PAYLOAD_LEN;
pub const MAX_QUEUED_MESSAGES_PER_PEER: usize = 64;
/// Headroom in the seats' share for kicked or reconnecting seats whose prior connection still
/// holds unconsumed messages in the channel while the replacement takes the seat.
pub const SEAT_TURNOVER_HEADROOM: usize = MAX_SEATS;
/// The queue of the seated peers: every seat can fill its own bound at once, plus turnover
/// headroom so a replacement seat never waits on a kicked connection's residual backlog.
pub const MAX_QUEUED_SEATED_MESSAGES: usize =
    (MAX_SEATS + SEAT_TURNOVER_HEADROOM) * MAX_QUEUED_MESSAGES_PER_PEER;
/// Longest a reader may wait for room in its share of the queue before disconnecting cleanly,
/// even when the connection's idle timeout is disabled or longer.
pub const MAX_INBOUND_WAIT: Duration = Duration::from_secs(30);
const _: () = {
    assert!(MAX_QUEUED_CLIENT_MESSAGES >= MAX_QUEUED_MESSAGES_PER_PEER);
    assert!(MAX_QUEUED_SEATED_MESSAGES >= (MAX_SEATS + 1) * MAX_QUEUED_MESSAGES_PER_PEER);
};

/// Which share of the queue a peer's messages draw on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// No seat: a stranger that has not said Hello, a spectator, a referee.
    Unseated,
    /// Holds a seat.
    Seated,
}

#[derive(Default)]
struct Held {
    unseated: usize,
    seated: usize,
    waiters: usize,
}

impl Held {
    fn of(&mut self, standing: Standing) -> (&mut usize, usize) {
        match standing {
            Standing::Unseated => (&mut self.unseated, MAX_QUEUED_CLIENT_MESSAGES),
            Standing::Seated => (&mut self.seated, MAX_QUEUED_SEATED_MESSAGES),
        }
    }
}

/// The messages every peer of a server holds in the queue, and the readers waiting for room.
struct Shares {
    held: Mutex<Held>,
    freed: Condvar,
    wait_limit: Duration,
    #[cfg(test)]
    parked: Condvar,
}

impl Default for Shares {
    fn default() -> Self {
        Self {
            held: Mutex::default(),
            freed: Condvar::new(),
            wait_limit: MAX_INBOUND_WAIT,
            #[cfg(test)]
            parked: Condvar::new(),
        }
    }
}

impl Shares {
    fn lock(&self) -> MutexGuard<'_, Held> {
        // The counts are valid between any two statements, so a panic elsewhere leaves them so.
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[derive(Clone, Default)]
pub struct InboundBudget(Arc<Shares>);

impl InboundBudget {
    #[cfg(test)]
    pub(crate) fn with_wait_limit(limit: Duration) -> Self {
        Self(Arc::new(Shares {
            wait_limit: limit,
            ..Default::default()
        }))
    }

    #[cfg(test)]
    pub(crate) fn waiters(&self) -> usize {
        self.0.lock().waiters
    }

    #[cfg(test)]
    pub(crate) fn held(&self) -> (usize, usize) {
        let held = self.0.lock();
        (held.unseated, held.seated)
    }

    #[cfg(test)]
    pub(crate) fn wait_for_waiters(&self, target: usize) {
        let mut held = self.0.lock();
        while held.waiters < target {
            held = self
                .0
                .parked
                .wait(held)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    pub(super) fn peer(&self, idle_timeout: Option<Duration>) -> Arc<PeerBudget> {
        let wait_limit =
            idle_timeout.map_or(self.0.wait_limit, |limit| limit.min(self.0.wait_limit));
        Arc::new(PeerBudget {
            shares: Arc::clone(&self.0),
            queued: AtomicUsize::new(0),
            seated: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            wait_limit,
        })
    }
}

/// Why a message was not queued.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Refused {
    /// The peer holds [`MAX_QUEUED_MESSAGES_PER_PEER`] messages the simulation has not heard.
    PeerBacklog,
    /// The connection was closed while its message waited for room.
    Closed,
    /// The wait for room in the shared queue ran past its deadline.
    TimedOut,
}

pub(super) struct PeerBudget {
    shares: Arc<Shares>,
    queued: AtomicUsize,
    seated: AtomicBool,
    closed: AtomicBool,
    wait_limit: Duration,
}

impl PeerBudget {
    fn standing(&self) -> Standing {
        if self.seated.load(Ordering::Acquire) {
            Standing::Seated
        } else {
            Standing::Unseated
        }
    }

    /// From now on the peer's messages draw on the seats' share. Messages it queued before keep
    /// the share they took.
    pub(super) fn seat(&self) {
        self.seated.store(true, Ordering::Release);
        // Taking the lock first means a reader either has not yet checked `seated` and will see
        // it, or is already waiting on `freed` and is woken to switch to the seats' share.
        drop(self.shares.lock());
        self.shares.freed.notify_all();
    }

    /// Wakes a reader waiting for room and has it give up: the connection is being closed or
    /// dropped.
    pub(super) fn close(&self) {
        if self.closed.swap(true, Ordering::AcqRel) {
            return;
        }
        // Taking the lock first means the waiter either has not yet checked the flag and will see
        // it, or is already waiting and is woken.
        drop(self.shares.lock());
        self.shares.freed.notify_all();
    }

    /// Queues `message`, waiting up to `wait_limit` for room when the peer's share is full.
    pub(super) fn queue(
        self: &Arc<Self>,
        message: ClientMsg,
    ) -> Result<QueuedClientMessage, Refused> {
        if self.closed.load(Ordering::Acquire) {
            return Err(Refused::Closed);
        }
        if !reserve(&self.queued, MAX_QUEUED_MESSAGES_PER_PEER) {
            return Err(Refused::PeerBacklog);
        }
        let deadline = Instant::now() + self.wait_limit;
        let mut held = self.shares.lock();
        let standing = loop {
            if self.closed.load(Ordering::Acquire) {
                drop(held);
                self.queued.fetch_sub(1, Ordering::AcqRel);
                return Err(Refused::Closed);
            }
            let standing = self.standing();
            let (count, limit) = held.of(standing);
            if *count < limit {
                *count += 1;
                break standing;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                drop(held);
                self.queued.fetch_sub(1, Ordering::AcqRel);
                return Err(Refused::TimedOut);
            }
            held.waiters += 1;
            #[cfg(test)]
            self.shares.parked.notify_all();
            let (guard, _) = self
                .shares
                .freed
                .wait_timeout(held, left)
                .unwrap_or_else(PoisonError::into_inner);
            held = guard;
            held.waiters -= 1;
        };
        drop(held);
        Ok(QueuedClientMessage {
            message,
            _reservation: Reservation {
                peer: Arc::clone(self),
                standing,
            },
        })
    }
}

fn reserve(count: &AtomicUsize, limit: usize) -> bool {
    count
        .try_update(Ordering::AcqRel, Ordering::Acquire, |held| {
            (held < limit).then_some(held + 1)
        })
        .is_ok()
}

/// Its reservation follows the event until the simulation consumes or drops it.
pub struct QueuedClientMessage {
    message: ClientMsg,
    _reservation: Reservation,
}

impl QueuedClientMessage {
    #[must_use]
    pub fn into_message(self) -> ClientMsg {
        self.message
    }
}

struct Reservation {
    peer: Arc<PeerBudget>,
    standing: Standing,
}

impl Drop for Reservation {
    fn drop(&mut self) {
        assert!(self.peer.queued.fetch_sub(1, Ordering::AcqRel) > 0);
        let mut held = self.peer.shares.lock();
        let (count, _) = held.of(self.standing);
        assert!(*count > 0);
        *count -= 1;
        drop(held);
        self.peer.shares.freed.notify_all();
    }
}
