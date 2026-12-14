//! Only data messages consume this budget. Terminal events always retain their control path.
//!
//! A peer is held to what it sent itself: the messages it has queued and the simulation has not
//! yet heard are bounded per peer, and a peer over that bound is breached. Before the server
//! accepts a peer's Hello ([`Standing::Handshake`]), each connection holds one dedicated slot of
//! its own (bounded by the connection cap) and cannot queue a second message until greeted; thus
//! strangers cannot fill the shared queue and a reconnecting seat holder's Hello is always heard.
//! Once greeted, spectators and referees share `unseated` while seated players draw on `seated`.
//! Waiters on a full shared bucket are served strictly FIFO (no barging by fresh arrivals) up to
//! their wait deadline, so no waiter can starve behind a flood of fresh frames.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use dotaoss_proto::ClientMsg;
use dotaoss_proto::limits::MAX_SEATS;

/// Reserve the worst-case wire payload per message; decoded object overhead is count-bounded too.
/// This is the queue of the peers that hold no seat.
pub const MAX_QUEUED_CLIENT_MESSAGES: usize = (1 << 20) / dotaoss_proto::MAX_CLIENT_PAYLOAD_LEN;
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
#[repr(u8)]
pub enum Standing {
    /// Before the server accepts a Hello: one dedicated slot per connection.
    Handshake = 0,
    /// Greeted without a seat: a spectator or a referee.
    Unseated = 1,
    /// Holds a seat.
    Seated = 2,
}

impl Standing {
    fn from_u8(raw: u8) -> Self {
        match raw {
            0 => Self::Handshake,
            1 => Self::Unseated,
            _ => Self::Seated,
        }
    }
}

#[derive(Default)]
struct Held {
    unseated: usize,
    seated: usize,
    waiters: usize,
    next_ticket: u64,
    unseated_waiters: VecDeque<u64>,
    seated_waiters: VecDeque<u64>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SharedStanding {
    Unseated,
    Seated,
}

impl Held {
    fn shared(&mut self, standing: SharedStanding) -> (&mut usize, usize, &mut VecDeque<u64>) {
        match standing {
            SharedStanding::Unseated => (
                &mut self.unseated,
                MAX_QUEUED_CLIENT_MESSAGES,
                &mut self.unseated_waiters,
            ),
            SharedStanding::Seated => (
                &mut self.seated,
                MAX_QUEUED_SEATED_MESSAGES,
                &mut self.seated_waiters,
            ),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Ticket {
    None,
    Unseated(u64),
    Seated(u64),
}

impl Ticket {
    fn for_standing(standing: SharedStanding, id: u64) -> Self {
        match standing {
            SharedStanding::Unseated => Self::Unseated(id),
            SharedStanding::Seated => Self::Seated(id),
        }
    }

    fn standing(self) -> Option<SharedStanding> {
        match self {
            Self::None => None,
            Self::Unseated(_) => Some(SharedStanding::Unseated),
            Self::Seated(_) => Some(SharedStanding::Seated),
        }
    }

    fn id(self) -> Option<u64> {
        match self {
            Self::None => None,
            Self::Unseated(id) | Self::Seated(id) => Some(id),
        }
    }
}

/// Removes `ticket` from its shared wait queue if present, waking the next waiter if room exists.
fn leave_queue(held: &mut Held, ticket: &mut Ticket, freed: &Condvar) {
    let (standing, id) = match *ticket {
        Ticket::None => return,
        Ticket::Unseated(id) => (SharedStanding::Unseated, id),
        Ticket::Seated(id) => (SharedStanding::Seated, id),
    };
    *ticket = Ticket::None;
    let (count, limit, queue) = held.shared(standing);
    queue.retain(|&queued| queued != id);
    if *count < limit && !queue.is_empty() {
        freed.notify_all();
    }
}

/// Tries to take a slot in `standing`'s shared bucket in strict FIFO order (no barging ahead of
/// earlier waiters). Enqueues a ticket on first wait.
fn try_take_shared(
    held: &mut Held,
    standing: SharedStanding,
    ticket: &mut Ticket,
    freed: &Condvar,
) -> bool {
    if ticket.standing().is_some_and(|prev| prev != standing) {
        leave_queue(held, ticket, freed);
    }
    let next = held.next_ticket;
    let (count, limit, queue) = held.shared(standing);
    match ticket.id() {
        None => {
            if queue.is_empty() && *count < limit {
                *count += 1;
                return true;
            }
            queue.push_back(next);
            held.next_ticket = next + 1;
            *ticket = Ticket::for_standing(standing, next);
            false
        }
        Some(id) => {
            if *count < limit && queue.front() == Some(&id) {
                queue.pop_front();
                *count += 1;
                *ticket = Ticket::None;
                if *count < limit && !queue.is_empty() {
                    freed.notify_all();
                }
                return true;
            }
            false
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
    pub(super) fn with_wait_limit(limit: Duration) -> Self {
        Self(Arc::new(Shares {
            wait_limit: limit,
            ..Default::default()
        }))
    }

    #[cfg(test)]
    pub(super) fn waiters(&self) -> usize {
        self.0.lock().waiters
    }

    #[cfg(test)]
    pub(super) fn held(&self) -> (usize, usize) {
        let held = self.0.lock();
        (held.unseated, held.seated)
    }

    #[cfg(test)]
    pub(super) fn wait_for_waiters(&self, target: usize) {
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
        self.peer_with_wait(wait_limit)
    }

    pub(super) fn peer_with_wait(&self, wait_limit: Duration) -> Arc<PeerBudget> {
        Arc::new(PeerBudget {
            shares: Arc::clone(&self.0),
            queued: AtomicUsize::new(0),
            standing: AtomicU8::new(Standing::Handshake as u8),
            handshake_spent: AtomicBool::new(false),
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
    standing: AtomicU8,
    handshake_spent: AtomicBool,
    closed: AtomicBool,
    wait_limit: Duration,
}

impl PeerBudget {
    fn standing(&self) -> Standing {
        Standing::from_u8(self.standing.load(Ordering::Acquire))
    }

    pub(super) fn awaiting_hello(&self) -> bool {
        self.standing() == Standing::Handshake
    }

    pub(super) fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }

    pub(super) fn is_seated(&self) -> bool {
        self.standing() == Standing::Seated
    }

    /// Promotes a greeted non-seat peer (spectator or referee) from its one-frame handshake slot
    /// onto the shared unseated queue. Never demotes a seated peer.
    pub(super) fn greet(&self) {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "promote only from Handshake; already Unseated or Seated stays unchanged"
        )]
        let _ = self.standing.compare_exchange(
            Standing::Handshake as u8,
            Standing::Unseated as u8,
            Ordering::AcqRel,
            Ordering::Acquire,
        );
        drop(self.shares.lock());
        self.shares.freed.notify_all();
    }

    /// From now on the peer's messages draw on the seats' share. Messages it queued before keep
    /// the share they took.
    pub(super) fn seat(&self) {
        self.standing
            .store(Standing::Seated as u8, Ordering::Release);
        // Taking the lock first means a reader either has not yet checked `standing` and will see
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
        match self.acquire_slot() {
            Ok(standing) => Ok(QueuedClientMessage {
                message,
                _reservation: Reservation {
                    peer: Arc::clone(self),
                    standing,
                },
            }),
            Err(refused) => {
                self.queued.fetch_sub(1, Ordering::AcqRel);
                Err(refused)
            }
        }
    }

    fn acquire_slot(&self) -> Result<Standing, Refused> {
        let deadline = (!self.wait_limit.is_zero()).then(|| Instant::now() + self.wait_limit);
        let mut held = self.shares.lock();
        let mut ticket = Ticket::None;
        loop {
            if self.closed.load(Ordering::Acquire) {
                leave_queue(&mut held, &mut ticket, &self.shares.freed);
                return Err(Refused::Closed);
            }
            let standing = self.standing();
            match standing {
                Standing::Handshake => {
                    leave_queue(&mut held, &mut ticket, &self.shares.freed);
                    if self
                        .handshake_spent
                        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                        .is_ok()
                    {
                        return Ok(Standing::Handshake);
                    }
                }
                Standing::Unseated => {
                    if try_take_shared(
                        &mut held,
                        SharedStanding::Unseated,
                        &mut ticket,
                        &self.shares.freed,
                    ) {
                        return Ok(Standing::Unseated);
                    }
                }
                Standing::Seated => {
                    if try_take_shared(
                        &mut held,
                        SharedStanding::Seated,
                        &mut ticket,
                        &self.shares.freed,
                    ) {
                        return Ok(Standing::Seated);
                    }
                }
            }
            let left = deadline.map_or(Duration::ZERO, |due| {
                due.saturating_duration_since(Instant::now())
            });
            if left.is_zero() {
                leave_queue(&mut held, &mut ticket, &self.shares.freed);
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
        }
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
        let queued_underflow = self
            .peer
            .queued
            .try_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_sub(1))
            .is_err();
        let mut held = self.peer.shares.lock();
        let shared_underflow = match self.standing {
            Standing::Handshake => false,
            Standing::Unseated => match held.unseated.checked_sub(1) {
                Some(next) => {
                    held.unseated = next;
                    false
                }
                None => true,
            },
            Standing::Seated => match held.seated.checked_sub(1) {
                Some(next) => {
                    held.seated = next;
                    false
                }
                None => true,
            },
        };
        drop(held);
        self.peer.shares.freed.notify_all();
        debug_assert!(!queued_underflow, "peer inbound reservation underflow");
        debug_assert!(!shared_underflow, "shared inbound reservation underflow");
    }
}
