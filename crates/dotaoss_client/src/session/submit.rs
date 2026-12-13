//! Check one request against a seat's view and commit it only after enqueue.
use dotaoss_core::admission;
use dotaoss_proto::{Order, OutgoingOrder, RejectReason};

use super::{ClientSession, IssuedOrder, Verdict};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IssueError {
    Refused(RejectReason),
    NotSeated,
    NoBaseline,
    Ended,
    TooManyPending,
    SeqExhausted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubmitError<E> {
    Issue(IssueError),
    Enqueue(E),
}

/// A mutable seat with a fixed observation for the duration of the borrow.
pub struct ReadySeat<'a> {
    session: &'a mut ClientSession,
    seen: u32,
}

impl ClientSession {
    pub fn seated(&mut self) -> Result<ReadySeat<'_>, IssueError> {
        if self.ended.is_some() {
            return Err(IssueError::Ended);
        }
        if self.owner.is_none() {
            return Err(IssueError::NotSeated);
        }
        let seen = self.tick().ok_or(IssueError::NoBaseline)?;
        Ok(ReadySeat {
            session: self,
            seen,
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

    pub(super) fn commit(&mut self, sent: OutgoingOrder, order: IssuedOrder) {
        let OutgoingOrder { seq, seen, .. } = sent;
        self.ledger
            .record(seq, order, crate::ends_body(self, order))
            .expect("exclusive seat borrow preserves the next ledger sequence");
        self.confirmations.record(seq, seen);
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
    }
}

impl ReadySeat<'_> {
    /// Only a proven refusal prevents issuance. The host settles hidden facts.
    pub fn check(&self, command: &IssuedOrder) -> admission::Verdict {
        let context = self
            .session
            .order_context()
            .expect("a validated seat has a player row");
        let verdict = match command.order {
            Order::Scan { .. } => crate::order_legality::scan_legality(
                self.session.scan(self.session.team()).as_ref(),
            ),
            _ => context.check(command.unit, command.order, command.queue),
        };
        match verdict {
            Verdict::Legal => admission::Verdict::Legal,
            Verdict::Illegal(reason) => admission::Verdict::Illegal(reason),
            Verdict::Unknown(_) => admission::Verdict::Unknown,
        }
    }

    /// `enqueue` must return an error only if it accepted nothing.
    pub fn issue<E>(
        &mut self,
        command: IssuedOrder,
        enqueue: impl FnOnce(&OutgoingOrder) -> Result<(), E>,
    ) -> Result<u32, SubmitError<E>> {
        if let Some(reason) = self.check(&command).refusal() {
            return Err(SubmitError::Issue(IssueError::Refused(reason)));
        }
        if self.session.confirmations.full() {
            return Err(SubmitError::Issue(IssueError::TooManyPending));
        }
        let sent = self
            .session
            .prepare(command, self.seen)
            .ok_or(SubmitError::Issue(IssueError::SeqExhausted))?;
        enqueue(&sent).map_err(SubmitError::Enqueue)?;
        self.session.commit(sent, command);
        Ok(sent.seq)
    }
}
