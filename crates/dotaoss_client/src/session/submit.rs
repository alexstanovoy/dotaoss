//! Check one request against a seat's view and commit it only after enqueue.
use core::fmt;

use dotaoss_core::admission::{PendingOrder, Verdict, admit};
use dotaoss_proto::{Order, OutgoingOrder, RejectReason, Tick};

use super::{ClientSession, IssuedOrder};

/// Maximum ticks an order's declared `seen` snapshot may lag behind the session's latest tick.
pub const MAX_SEEN_LAG: u32 = dotaoss_proto::limits::MAX_ORDER_DELAY_TICKS;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IssueError {
    Refused(RejectReason),
    NotSeated,
    NoBaseline,
    Ended,
    FutureSeen { seen: Tick, latest: Tick },
    StaleSeen { seen: Tick, latest: Tick },
    TooManyPending,
    SeqExhausted,
}

impl fmt::Display for IssueError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Refused(reason) => write!(f, "order refused: {reason:?}"),
            Self::NotSeated => f.write_str("cannot issue orders without an assigned seat"),
            Self::NoBaseline => f.write_str("cannot issue orders before the first snapshot"),
            Self::Ended => f.write_str("cannot issue orders after the match ended"),
            Self::FutureSeen { seen, latest } => write!(
                f,
                "order seen tick {} is ahead of latest snapshot tick {}",
                seen.index(),
                latest.index()
            ),
            Self::StaleSeen { seen, latest } => write!(
                f,
                "order seen tick {} lags latest snapshot tick {} by more than {MAX_SEEN_LAG} ticks",
                seen.index(),
                latest.index()
            ),
            Self::TooManyPending => f.write_str("too many unconfirmed orders in flight"),
            Self::SeqExhausted => f.write_str("order sequence numbers are exhausted"),
        }
    }
}

impl std::error::Error for IssueError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubmitError<E> {
    Issue(IssueError),
    Enqueue(E),
}

impl<E: fmt::Display> fmt::Display for SubmitError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Issue(error) => fmt::Display::fmt(error, f),
            Self::Enqueue(error) => write!(f, "failed to enqueue order: {error}"),
        }
    }
}

impl<E: fmt::Debug + fmt::Display> std::error::Error for SubmitError<E> {}

/// A mutable seat with a fixed observation for the duration of the borrow.
pub struct ReadySeat<'a> {
    session: &'a mut ClientSession,
    latest: Tick,
}

impl ClientSession {
    pub fn seated(&mut self) -> Result<ReadySeat<'_>, IssueError> {
        if self.ended.is_some() {
            return Err(IssueError::Ended);
        }
        if self.owner.is_none() {
            return Err(IssueError::NotSeated);
        }
        let latest = Tick::new(self.tick().ok_or(IssueError::NoBaseline)?);
        if self.own_player().is_none() {
            return Err(IssueError::NoBaseline);
        }
        Ok(ReadySeat {
            session: self,
            latest,
        })
    }

    pub(super) fn prepare(&self, order: IssuedOrder, seen: u32) -> Option<OutgoingOrder> {
        Some(OutgoingOrder {
            seq: self.ledger.last_seq().unwrap_or(0).checked_add(1)?,
            unit: order.unit,
            order: order.order,
            seen,
            queue: order.queue,
        })
    }

    pub(super) fn commit(
        &mut self,
        sent: OutgoingOrder,
        order: IssuedOrder,
    ) -> Result<(), IssueError> {
        let OutgoingOrder { seq, seen, .. } = sent;
        self.ledger
            .record(seq, order, crate::ends_body(self, order))
            .map_err(|_| IssueError::SeqExhausted)?;
        self.confirmations.record(seq, seen);
        self.pending
            .bind_hero(self.own_player().and_then(|player| player.unit));
        self.pending.push(PendingOrder {
            seq,
            seen,
            unit: order.unit,
            order: order.order,
            queue: order.queue,
        });
        if matches!(order.order, Order::Use { .. }) && !order.waits() {
            let bodies = self.item_bodies();
            self.item_uses.bind(bodies);
            let source = order.unit.or(bodies[0]);
            if let Some(source) = source {
                self.item_uses.record(seq, seen, order, source);
            }
        }
        if order.unit.is_none()
            && matches!(
                order.order,
                Order::LearnTalent { .. } | Order::LearnAttributeBonus
            )
        {
            self.pending_learning = Some(seq);
        }
        Ok(())
    }
}

impl ReadySeat<'_> {
    /// Latest snapshot tick observed by this seat.
    #[must_use]
    pub const fn latest(&self) -> Tick {
        self.latest
    }

    /// Only a proven refusal prevents issuance. The host settles hidden facts, and
    /// `Verdict::Unknown` preserves its exact [`dotaoss_core::admission::UnknownReason`].
    pub fn check(&self, command: &IssuedOrder) -> Result<Verdict, IssueError> {
        let facts = self
            .session
            .admission_facts()
            .ok_or(IssueError::NoBaseline)?;
        Ok(admit(&facts, command.unit, command.order, command.queue))
    }

    fn validate_seen(&self, seen: Tick) -> Result<(), IssueError> {
        if seen > self.latest {
            return Err(IssueError::FutureSeen {
                seen,
                latest: self.latest,
            });
        }
        if self.latest.index().saturating_sub(seen.index()) > MAX_SEEN_LAG {
            return Err(IssueError::StaleSeen {
                seen,
                latest: self.latest,
            });
        }
        Ok(())
    }

    /// Validates `seen`, checks admission, calls `enqueue` with the numbered order, and
    /// commits it to the session ledger only if `enqueue` succeeds.
    ///
    /// `enqueue` must return an error only if it accepted nothing.
    pub fn issue<E>(
        &mut self,
        command: IssuedOrder,
        seen: Tick,
        enqueue: impl FnOnce(&OutgoingOrder) -> Result<(), E>,
    ) -> Result<u32, SubmitError<E>> {
        self.validate_seen(seen).map_err(SubmitError::Issue)?;
        if let Some(reason) = self.check(&command).map_err(SubmitError::Issue)?.refusal() {
            return Err(SubmitError::Issue(IssueError::Refused(reason)));
        }
        if self.session.confirmations.full() {
            return Err(SubmitError::Issue(IssueError::TooManyPending));
        }
        self.submit_validated(command, seen, enqueue)
    }

    /// Transactional order submission without client-side admission refusal or pending-window
    /// capping, for in-process environments (`dotaoss_gym`), test harnesses, and recorded refeeds
    /// that intentionally exercise server rejection paths or run without live confirmation settlements.
    ///
    /// Still validates `seen` against `(<= latest, lag <= MAX_SEEN_LAG)` and commits only when
    /// `enqueue` returns `Ok(())`.
    pub fn issue_unchecked<E>(
        &mut self,
        command: IssuedOrder,
        seen: Tick,
        enqueue: impl FnOnce(&OutgoingOrder) -> Result<(), E>,
    ) -> Result<u32, SubmitError<E>> {
        self.validate_seen(seen).map_err(SubmitError::Issue)?;
        self.submit_validated(command, seen, enqueue)
    }

    fn submit_validated<E>(
        &mut self,
        command: IssuedOrder,
        seen: Tick,
        enqueue: impl FnOnce(&OutgoingOrder) -> Result<(), E>,
    ) -> Result<u32, SubmitError<E>> {
        let sent = self
            .session
            .prepare(command, seen.index())
            .ok_or(SubmitError::Issue(IssueError::SeqExhausted))?;
        enqueue(&sent).map_err(SubmitError::Enqueue)?;
        self.session
            .commit(sent, command)
            .map_err(SubmitError::Issue)?;
        Ok(sent.seq)
    }
}
