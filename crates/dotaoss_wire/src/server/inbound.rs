//! Only data messages consume this budget. Terminal events always retain their control path.
//!
//! A peer is held to what it sent itself: the messages it has queued and the simulation has not
//! yet heard are bounded per peer, and a peer over that bound is breached. Before the server
//! accepts a peer's Hello ([`Standing::Handshake`]), each connection holds one dedicated slot of
//! its own (bounded by the connection cap) and cannot queue a second message until greeted; thus
//! strangers cannot fill the shared queue and a reconnecting seat holder's Hello is always heard.
//! Once greeted, spectators and referees share `unseated` while seated players draw on `seated`.
//! Waiters on a full shared bucket are served strictly FIFO via `tokio::sync::Semaphore` (no
//! barging by fresh arrivals) up to their wait deadline, with zero `std::sync::Mutex` or `Condvar`.

use std::future::{Future, poll_fn};
use std::pin::pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::task::Poll;
use std::time::Duration;

use dotaoss_proto::ClientMsg;
use dotaoss_proto::limits::MAX_SEATS;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, watch};

/// Reserve the worst-case wire payload per message; decoded object overhead is count-bounded too.
/// This is the queue of the peers that hold no seat (`1 MiB / MAX_CLIENT_PAYLOAD_LEN = 1024`).
pub const MAX_QUEUED_CLIENT_MESSAGES: usize = 1024;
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
    assert!(MAX_QUEUED_CLIENT_MESSAGES * dotaoss_proto::MAX_CLIENT_PAYLOAD_LEN == (1 << 20));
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

/// Invalid discriminant encountered while decoding [`Standing`] from an atomic byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnknownStanding(pub u8);

impl TryFrom<u8> for Standing {
    type Error = UnknownStanding;

    fn try_from(raw: u8) -> Result<Self, Self::Error> {
        match raw {
            0 => Ok(Self::Handshake),
            1 => Ok(Self::Unseated),
            2 => Ok(Self::Seated),
            other => Err(UnknownStanding(other)),
        }
    }
}

#[cold]
pub(crate) fn log_unknown_standing(invalid: u8) {
    tracing::error!(
        raw = invalid,
        "unknown Standing discriminant; failing closed to Handshake"
    );
}

impl Standing {
    fn from_u8(raw: u8) -> Self {
        match Self::try_from(raw) {
            Ok(standing) => standing,
            Err(UnknownStanding(invalid)) => {
                log_unknown_standing(invalid);
                Self::Handshake
            }
        }
    }

    #[cfg(all(test, kani))]
    pub(crate) fn kani_from_u8(raw: u8) -> Self {
        Self::from_u8(raw)
    }
}

/// The messages every peer of a server holds in the queue, and the readers waiting for room.
struct Shares {
    unseated: Arc<Semaphore>,
    seated: Arc<Semaphore>,
    wait_limit: Duration,
    #[cfg(test)]
    waiters: AtomicUsize,
    #[cfg(test)]
    waiters_watch: watch::Sender<usize>,
}

impl Default for Shares {
    fn default() -> Self {
        Self::with_wait_limit(MAX_INBOUND_WAIT)
    }
}

impl Shares {
    fn with_wait_limit(wait_limit: Duration) -> Self {
        Self {
            unseated: Arc::new(Semaphore::new(MAX_QUEUED_CLIENT_MESSAGES)),
            seated: Arc::new(Semaphore::new(MAX_QUEUED_SEATED_MESSAGES)),
            wait_limit,
            #[cfg(test)]
            waiters: AtomicUsize::new(0),
            #[cfg(test)]
            waiters_watch: watch::channel(0).0,
        }
    }

    #[cfg(test)]
    fn enter_wait(&self) -> WaiterGuard<'_> {
        let next = self.waiters.fetch_add(1, Ordering::AcqRel) + 1;
        self.waiters_watch.send_replace(next);
        WaiterGuard { shares: self }
    }
}

#[cfg(test)]
struct WaiterGuard<'a> {
    shares: &'a Shares,
}

#[cfg(test)]
impl Drop for WaiterGuard<'_> {
    fn drop(&mut self) {
        let prev = self.shares.waiters.fetch_sub(1, Ordering::AcqRel);
        self.shares
            .waiters_watch
            .send_replace(prev.saturating_sub(1));
    }
}

#[derive(Clone, Default)]
pub struct InboundBudget(Arc<Shares>);

impl InboundBudget {
    #[cfg(test)]
    pub(super) fn with_wait_limit(limit: Duration) -> Self {
        Self(Arc::new(Shares::with_wait_limit(limit)))
    }

    #[cfg(test)]
    pub(super) fn waiters(&self) -> usize {
        self.0.waiters.load(Ordering::Acquire)
    }

    #[cfg(test)]
    pub(super) fn held(&self) -> (usize, usize) {
        (
            MAX_QUEUED_CLIENT_MESSAGES.saturating_sub(self.0.unseated.available_permits()),
            MAX_QUEUED_SEATED_MESSAGES.saturating_sub(self.0.seated.available_permits()),
        )
    }

    #[cfg(test)]
    pub(super) fn wait_for_waiters(&self, target: usize) {
        if self.waiters() >= target {
            return;
        }
        let mut rx = self.0.waiters_watch.subscribe();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("test wait runtime");
        runtime.block_on(async {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "test waiter ends if either target is reached or watch closes"
            )]
            let _ = rx.wait_for(|&count| count >= target).await;
        });
    }

    pub(super) fn peer(&self, idle_timeout: Option<Duration>) -> Arc<PeerBudget> {
        let wait_limit =
            idle_timeout.map_or(self.0.wait_limit, |limit| limit.min(self.0.wait_limit));
        self.peer_with_wait(wait_limit)
    }

    pub(super) fn peer_with_wait(&self, wait_limit: Duration) -> Arc<PeerBudget> {
        let (state_tx, _) = watch::channel((Standing::Handshake, false));
        Arc::new(PeerBudget {
            shares: Arc::clone(&self.0),
            queued: AtomicUsize::new(0),
            standing: AtomicU8::new(Standing::Handshake as u8),
            handshake_spent: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            wait_limit,
            state_tx,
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
    state_tx: watch::Sender<(Standing, bool)>,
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
        if self
            .standing
            .compare_exchange(
                Standing::Handshake as u8,
                Standing::Unseated as u8,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok()
        {
            self.state_tx.send_modify(|state| {
                if state.0 == Standing::Handshake {
                    state.0 = Standing::Unseated;
                }
            });
        }
    }

    /// From now on the peer's messages draw on the seats' share. Messages it queued before keep
    /// the share they took.
    pub(super) fn seat(&self) {
        self.standing
            .store(Standing::Seated as u8, Ordering::Release);
        self.state_tx.send_modify(|state| {
            state.0 = Standing::Seated;
        });
    }

    /// Wakes a reader waiting for room and has it give up: the connection is being closed or
    /// dropped.
    pub(super) fn close(&self) {
        if self.closed.swap(true, Ordering::AcqRel) {
            return;
        }
        self.state_tx.send_modify(|state| {
            state.1 = true;
        });
    }

    /// Tries to queue `message` immediately without waiting (for synchronous sans-I/O drivers
    /// and zero-wait checks). Respects strict FIFO fairness: never barges ahead of parked waiters.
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
        match self.try_acquire_slot(self.standing()) {
            Some(permit) => Ok(QueuedClientMessage {
                message,
                _reservation: Reservation {
                    peer: Arc::clone(self),
                    _permit: permit,
                },
            }),
            None => {
                self.queued.fetch_sub(1, Ordering::AcqRel);
                Err(if self.closed.load(Ordering::Acquire) {
                    Refused::Closed
                } else {
                    Refused::TimedOut
                })
            }
        }
    }

    /// Asynchronously queues `message`, waiting in strict FIFO order up to `wait_limit` when the
    /// peer's share is full, and waking immediately on promotion (`greet`/`seat`) or `close`.
    ///
    /// Cancel-safe: if dropped while awaiting a slot, [`QueuedGuard`] immediately returns the
    /// per-peer reservation.
    pub(super) async fn queue_async(
        self: &Arc<Self>,
        message: ClientMsg,
    ) -> Result<QueuedClientMessage, Refused> {
        if self.closed.load(Ordering::Acquire) {
            return Err(Refused::Closed);
        }
        if !reserve(&self.queued, MAX_QUEUED_MESSAGES_PER_PEER) {
            return Err(Refused::PeerBacklog);
        }
        let guard = QueuedGuard::new(&self.queued);
        let permit = self.acquire_slot_async().await?;
        guard.disarm();
        Ok(QueuedClientMessage {
            message,
            _reservation: Reservation {
                peer: Arc::clone(self),
                _permit: permit,
            },
        })
    }

    fn try_acquire_slot(&self, standing: Standing) -> Option<Option<OwnedSemaphorePermit>> {
        match standing {
            Standing::Handshake => self
                .handshake_spent
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                .ok()
                .map(|_| None),
            Standing::Unseated => Arc::clone(&self.shares.unseated)
                .try_acquire_owned()
                .ok()
                .map(Some),
            Standing::Seated => Arc::clone(&self.shares.seated)
                .try_acquire_owned()
                .ok()
                .map(Some),
        }
    }

    async fn acquire_slot_async(&self) -> Result<Option<OwnedSemaphorePermit>, Refused> {
        let deadline = if self.wait_limit.is_zero() {
            None
        } else {
            tokio::time::Instant::now().checked_add(self.wait_limit)
        };
        let mut state_rx = self.state_tx.subscribe();
        loop {
            let (standing, closed) = *state_rx.borrow_and_update();
            if closed || self.closed.load(Ordering::Acquire) {
                return Err(Refused::Closed);
            }
            if let Some(permit) = self.try_acquire_slot(standing) {
                return Ok(permit);
            }
            let Some(due) = deadline else {
                return Err(Refused::TimedOut);
            };
            if tokio::time::Instant::now() >= due {
                return Err(Refused::TimedOut);
            }
            match standing {
                Standing::Handshake => {
                    let outcome = self.wait_handshake(&mut state_rx, due).await;
                    match outcome {
                        WaitOutcome::StateChanged => continue,
                        WaitOutcome::TimedOut => return Err(Refused::TimedOut),
                        WaitOutcome::Closed => return Err(Refused::Closed),
                        WaitOutcome::Permit(permit) => return Ok(Some(permit)),
                    }
                }
                Standing::Unseated | Standing::Seated => {
                    let semaphore = match standing {
                        Standing::Unseated => Arc::clone(&self.shares.unseated),
                        Standing::Seated => Arc::clone(&self.shares.seated),
                        Standing::Handshake => continue,
                    };
                    match self.wait_semaphore(semaphore, &mut state_rx, due).await {
                        WaitOutcome::StateChanged => continue,
                        WaitOutcome::TimedOut => return Err(Refused::TimedOut),
                        WaitOutcome::Closed => return Err(Refused::Closed),
                        WaitOutcome::Permit(permit) => {
                            if self.closed.load(Ordering::Acquire) {
                                drop(permit);
                                return Err(Refused::Closed);
                            }
                            return Ok(Some(permit));
                        }
                    }
                }
            }
        }
    }

    async fn wait_handshake(
        &self,
        state_rx: &mut watch::Receiver<(Standing, bool)>,
        due: tokio::time::Instant,
    ) -> WaitOutcome {
        let mut changed = pin!(state_rx.changed());
        let mut sleep = pin!(tokio::time::sleep_until(due));
        #[cfg(test)]
        let mut guard: Option<WaiterGuard<'_>> = None;
        poll_fn(|cx| {
            if let Poll::Ready(res) = changed.as_mut().poll(cx) {
                return Poll::Ready(match res {
                    Ok(()) => WaitOutcome::StateChanged,
                    Err(_) => WaitOutcome::Closed,
                });
            }
            #[cfg(test)]
            if guard.is_none() {
                guard = Some(self.shares.enter_wait());
            }
            if sleep.as_mut().poll(cx).is_ready() {
                return Poll::Ready(WaitOutcome::TimedOut);
            }
            Poll::Pending
        })
        .await
    }

    async fn wait_semaphore(
        &self,
        semaphore: Arc<Semaphore>,
        state_rx: &mut watch::Receiver<(Standing, bool)>,
        due: tokio::time::Instant,
    ) -> WaitOutcome {
        let mut acquire = pin!(semaphore.acquire_owned());
        let mut changed = pin!(state_rx.changed());
        let mut sleep = pin!(tokio::time::sleep_until(due));
        #[cfg(test)]
        let mut guard: Option<WaiterGuard<'_>> = None;
        poll_fn(|cx| {
            if let Poll::Ready(res) = changed.as_mut().poll(cx) {
                return Poll::Ready(match res {
                    Ok(()) => WaitOutcome::StateChanged,
                    Err(_) => WaitOutcome::Closed,
                });
            }
            if let Poll::Ready(res) = acquire.as_mut().poll(cx) {
                return Poll::Ready(match res {
                    Ok(permit) => WaitOutcome::Permit(permit),
                    Err(_) => WaitOutcome::Closed,
                });
            }
            // Only advertise this waiter AFTER `acquire.poll(cx)` returned `Pending`, proving
            // its FIFO node is registered in `tokio::sync::Semaphore` so no fresh arrival can barge.
            #[cfg(test)]
            if guard.is_none() {
                guard = Some(self.shares.enter_wait());
            }
            if sleep.as_mut().poll(cx).is_ready() {
                return Poll::Ready(WaitOutcome::TimedOut);
            }
            Poll::Pending
        })
        .await
    }
}

/// Releases a peer's reserved inbound count if `queue_async` returns an error or is cancelled.
struct QueuedGuard<'a> {
    counter: &'a AtomicUsize,
    armed: bool,
}

impl<'a> QueuedGuard<'a> {
    fn new(counter: &'a AtomicUsize) -> Self {
        Self {
            counter,
            armed: true,
        }
    }

    fn disarm(mut self) {
        self.armed = false;
    }
}

impl Drop for QueuedGuard<'_> {
    fn drop(&mut self) {
        if self.armed {
            self.counter.fetch_sub(1, Ordering::AcqRel);
        }
    }
}

enum WaitOutcome {
    Permit(OwnedSemaphorePermit),
    StateChanged,
    TimedOut,
    Closed,
}

const fn checked_increment(held: usize, limit: usize) -> Option<usize> {
    if held < limit {
        held.checked_add(1)
    } else {
        None
    }
}

const fn checked_decrement(held: usize) -> Option<usize> {
    held.checked_sub(1)
}

fn reserve(count: &AtomicUsize, limit: usize) -> bool {
    count
        .try_update(Ordering::AcqRel, Ordering::Acquire, |held| {
            checked_increment(held, limit)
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
    _permit: Option<OwnedSemaphorePermit>,
}

impl Drop for Reservation {
    fn drop(&mut self) {
        let queued_underflow = self
            .peer
            .queued
            .try_update(Ordering::AcqRel, Ordering::Acquire, checked_decrement)
            .is_err();
        debug_assert!(!queued_underflow, "peer inbound reservation underflow");
    }
}

/// Pure, lock-free counter core mirroring [`PeerBudget`] + [`Shares`] + [`Reservation`]
/// accounting for bounded model checking (`W9`).
#[cfg(all(test, kani))]
pub(crate) struct InboundCounterCore<const PEERS: usize> {
    unseated: usize,
    seated: usize,
    peer_queued: [usize; PEERS],
    peer_standing: [Standing; PEERS],
    handshake_spent: [bool; PEERS],
}

#[cfg(all(test, kani))]
impl<const PEERS: usize> InboundCounterCore<PEERS> {
    pub(crate) const fn new() -> Self {
        Self {
            unseated: 0,
            seated: 0,
            peer_queued: [0; PEERS],
            peer_standing: [Standing::Handshake; PEERS],
            handshake_spent: [false; PEERS],
        }
    }

    pub(crate) fn greet(&mut self, peer: usize) {
        if let Some(standing) = self.peer_standing.get_mut(peer)
            && *standing == Standing::Handshake
        {
            *standing = Standing::Unseated;
        }
    }

    pub(crate) fn seat(&mut self, peer: usize) {
        if let Some(standing) = self.peer_standing.get_mut(peer) {
            *standing = Standing::Seated;
        }
    }

    /// Reserves a per-peer slot and the standing's shared slot, returning the
    /// [`Standing`] charged on success (which the matching [`Self::release`] carries).
    pub(crate) fn try_reserve(&mut self, peer: usize) -> Option<Standing> {
        let standing = *self.peer_standing.get(peer)?;
        let next_peer =
            checked_increment(*self.peer_queued.get(peer)?, MAX_QUEUED_MESSAGES_PER_PEER)?;
        match standing {
            Standing::Handshake => {
                let spent = self.handshake_spent.get_mut(peer)?;
                if *spent {
                    return None;
                }
                *spent = true;
            }
            Standing::Unseated => {
                self.unseated = checked_increment(self.unseated, MAX_QUEUED_CLIENT_MESSAGES)?;
            }
            Standing::Seated => {
                self.seated = checked_increment(self.seated, MAX_QUEUED_SEATED_MESSAGES)?;
            }
        }
        if let Some(slot) = self.peer_queued.get_mut(peer) {
            *slot = next_peer;
        }
        Some(standing)
    }

    /// Releases a previously reserved `(peer, standing)` pair, returning `None` on underflow.
    pub(crate) fn release(&mut self, peer: usize, charged: Standing) -> Option<()> {
        let next_peer = checked_decrement(*self.peer_queued.get(peer)?)?;
        match charged {
            Standing::Handshake => {}
            Standing::Unseated => {
                self.unseated = checked_decrement(self.unseated)?;
            }
            Standing::Seated => {
                self.seated = checked_decrement(self.seated)?;
            }
        }
        if let Some(slot) = self.peer_queued.get_mut(peer) {
            *slot = next_peer;
        }
        Some(())
    }

    pub(crate) const fn unseated(&self) -> usize {
        self.unseated
    }

    pub(crate) const fn seated(&self) -> usize {
        self.seated
    }

    pub(crate) fn peer_queued(&self, peer: usize) -> usize {
        self.peer_queued.get(peer).copied().unwrap_or(0)
    }
}

#[cfg(test)]
mod standing_tests {
    use super::*;

    #[test]
    fn standing_from_u8_fails_closed_for_unknown_discriminants() {
        assert_eq!(Standing::try_from(0), Ok(Standing::Handshake));
        assert_eq!(Standing::try_from(1), Ok(Standing::Unseated));
        assert_eq!(Standing::try_from(2), Ok(Standing::Seated));
        assert_eq!(Standing::from_u8(0), Standing::Handshake);
        assert_eq!(Standing::from_u8(1), Standing::Unseated);
        assert_eq!(Standing::from_u8(2), Standing::Seated);
        for raw in 3..=u8::MAX {
            assert_eq!(Standing::try_from(raw), Err(UnknownStanding(raw)));
            assert_eq!(
                Standing::from_u8(raw),
                Standing::Handshake,
                "unknown standing discriminant {raw} must fail closed to Handshake, never Seated"
            );
        }
    }
}
