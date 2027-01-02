//! Retained order refusal facts for a seat: correlated server rejections and immediate
//! local admission refusals, kept in one bounded per-seat record.
use std::collections::VecDeque;

use dotaoss_client_sdk::IssuedOrder;
use dotaoss_core::admission::MAX_PENDING_ORDERS;
use dotaoss_proto::{EntityId, Order, RejectReason, SlotId, Tick};

use crate::view::BotOrder;

/// Maximum recent refused orders retained per seat.
pub const MAX_RECENT_REFUSALS: usize = dotaoss_proto::limits::MAX_ORDERS_PER_TICK;

/// Whether a bot order was refused by a local admission check or by the server.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RefusedBy {
    Check,
    Server,
}

/// One refused bot order, naming the seat, acting body, order, reason, origin, and ticks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Refusal {
    pub seat: SlotId,
    pub body: Option<EntityId>,
    pub order: BotOrder,
    pub reason: RejectReason,
    pub by: RefusedBy,
    pub given: Tick,
    pub told: Tick,
}

/// One refused order from either a local admission check or a server rejection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrderRefusal {
    pub slot: SlotId,
    pub source: Option<EntityId>,
    /// `Some(seq)` when rejected by the server; `None` when refused locally before send.
    pub sequence: Option<u32>,
    pub issued_at: u32,
    pub order: IssuedOrder,
    pub reason: RejectReason,
}

/// A received refusal, correlated with the locally numbered request it rejected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemUseRefusal {
    pub sequence: u32,
    pub source: EntityId,
    pub issued_at: u32,
    pub order: Order,
    pub reason: RejectReason,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Request {
    sequence: u32,
    source: EntityId,
    issued_at: u32,
    order: Order,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SentOrder {
    sequence: u32,
    slot: SlotId,
    source: Option<EntityId>,
    issued_at: u32,
    order: IssuedOrder,
}

/// Bounded refusal bookkeeping for one seat; replacing a hero or courier body clears its item-use slot.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct ItemUses {
    bodies: [Option<EntityId>; 2],
    requests: [Option<Request>; 2],
    refused: [Option<ItemUseRefusal>; 2],
    sent: VecDeque<SentOrder>,
    recent: Vec<OrderRefusal>,
    typed: Vec<Refusal>,
    typed_total: u64,
}

impl ItemUses {
    pub fn bind(&mut self, bodies: [Option<EntityId>; 2]) {
        for (index, body) in bodies.into_iter().enumerate() {
            if self.bodies[index] != body {
                self.bodies[index] = body;
                self.requests[index] = None;
                self.refused[index] = None;
            }
        }
    }

    pub fn prune_settled(&mut self, confirmed_through: u32) {
        while self
            .sent
            .front()
            .is_some_and(|entry| entry.sequence <= confirmed_through)
        {
            self.sent.pop_front();
        }
    }

    fn resolve_source(order: &IssuedOrder, hero: Option<EntityId>) -> Option<EntityId> {
        match order {
            IssuedOrder::Unit { unit, .. } | IssuedOrder::Cheat { unit, .. } => unit.or(hero),
            IssuedOrder::Seat(_) => hero,
        }
    }

    fn push_refusal(&mut self, refusal: OrderRefusal, told: Tick) {
        if let Ok(order) = BotOrder::try_from(&refusal.order) {
            if self.typed.len() >= MAX_RECENT_REFUSALS {
                self.typed.remove(0);
            }
            self.typed_total = self.typed_total.saturating_add(1);
            self.typed.push(Refusal {
                seat: refusal.slot,
                body: refusal.source,
                order,
                reason: refusal.reason,
                by: if refusal.sequence.is_some() {
                    RefusedBy::Server
                } else {
                    RefusedBy::Check
                },
                given: Tick::new(refusal.issued_at),
                told,
            });
        }
        if self.recent.len() >= MAX_RECENT_REFUSALS {
            self.recent.remove(0);
        }
        self.recent.push(refusal);
    }

    pub fn record_sent(
        &mut self,
        slot: SlotId,
        sequence: u32,
        seen: u32,
        issued: IssuedOrder,
        bodies: [Option<EntityId>; 2],
    ) {
        self.bind(bodies);
        let source = Self::resolve_source(&issued, bodies[0]);
        if self.sent.len() >= MAX_PENDING_ORDERS {
            self.sent.pop_front();
        }
        self.sent.push_back(SentOrder {
            sequence,
            slot,
            source,
            issued_at: seen,
            order: issued.clone(),
        });
        if let IssuedOrder::Unit {
            order: order @ Order::Use { .. },
            ..
        } = &issued
            && !issued.waits()
            && let Some(source) = source
            && let Some(index) = self.bodies.iter().position(|&body| body == Some(source))
        {
            self.requests[index] = Some(Request {
                sequence,
                source,
                issued_at: seen,
                order: *order,
            });
            self.refused[index] = None;
        }
    }

    pub fn record_local(
        &mut self,
        slot: SlotId,
        seen: u32,
        issued: IssuedOrder,
        reason: RejectReason,
        bodies: [Option<EntityId>; 2],
    ) {
        self.bind(bodies);
        let source = Self::resolve_source(&issued, bodies[0]);
        self.push_refusal(
            OrderRefusal {
                slot,
                source,
                sequence: None,
                issued_at: seen,
                order: issued,
                reason,
            },
            Tick::new(seen),
        );
    }

    pub fn reject(&mut self, sequence: u32, reason: RejectReason, told: Tick) {
        for (index, request) in self.requests.iter().enumerate() {
            if let Some(request) = request
                && request.sequence == sequence
                && self.refused[index].is_none()
            {
                self.refused[index] = Some(ItemUseRefusal {
                    sequence,
                    source: request.source,
                    issued_at: request.issued_at,
                    order: request.order,
                    reason,
                });
            }
        }
        if let Some(pos) = self
            .sent
            .iter()
            .position(|entry| entry.sequence == sequence)
            && let Some(entry) = self.sent.remove(pos)
        {
            self.push_refusal(
                OrderRefusal {
                    slot: entry.slot,
                    source: entry.source,
                    sequence: Some(sequence),
                    issued_at: entry.issued_at,
                    order: entry.order,
                    reason,
                },
                told,
            );
        }
    }

    pub fn refusals(&self) -> [Option<ItemUseRefusal>; 2] {
        self.refused.clone()
    }

    pub fn all_refusals(&self) -> &[OrderRefusal] {
        &self.recent
    }

    pub fn typed_refusals(&self) -> &[Refusal] {
        &self.typed
    }

    pub const fn typed_refusals_total(&self) -> u64 {
        self.typed_total
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dotaoss_proto::{ItemId, ItemSlot, Target};
    fn source(index: u32) -> EntityId {
        EntityId::new(index, 0)
    }
    fn issued(unit: Option<EntityId>) -> IssuedOrder {
        IssuedOrder::unit(
            unit,
            Order::Use {
                slot: ItemSlot::of::<0>(),
                target: Target::None,
            },
        )
    }
    #[test]
    fn only_the_correlated_request_can_be_refused_and_a_new_body_replaces_old_facts() {
        let mut uses = ItemUses::default();
        let slot = SlotId::of::<0>();
        let hero = source(7);
        let courier = source(8);
        let bodies = [Some(hero), Some(courier)];
        uses.record_sent(slot, 10, 20, issued(None), bodies);
        uses.record_sent(slot, 11, 20, issued(Some(courier)), bodies);
        uses.reject(9, RejectReason::Disabled, Tick::new(20));
        assert_eq!(uses.refusals(), [None, None]);
        assert!(uses.all_refusals().is_empty());
        uses.reject(10, RejectReason::OnCooldown, Tick::new(21));
        assert_eq!(
            uses.refusals()[0].as_ref().unwrap().reason,
            RejectReason::OnCooldown
        );
        assert_eq!(uses.refusals()[1], None);
        assert_eq!(uses.all_refusals().len(), 1);
        assert_eq!(uses.all_refusals()[0].sequence, Some(10));
        assert_eq!(uses.typed_refusals().len(), 1);
        assert_eq!(uses.typed_refusals()[0].by, RefusedBy::Server);
        assert_eq!(uses.typed_refusals()[0].told, Tick::new(21));
        uses.record_sent(slot, 12, 21, issued(None), bodies);
        uses.reject(10, RejectReason::EmptySlot, Tick::new(22));
        assert_eq!(uses.refusals(), [None, None]);
        uses.reject(11, RejectReason::Disabled, Tick::new(22));
        assert_eq!(uses.refusals()[1].as_ref().unwrap().source, courier);
        let replacement = EntityId::new(courier.index(), 1);
        uses.record_sent(
            slot,
            13,
            21,
            issued(Some(replacement)),
            [Some(hero), Some(replacement)],
        );
        uses.reject(11, RejectReason::Disabled, Tick::new(23));
        assert_eq!(uses.refusals(), [None, None]);
    }

    #[test]
    fn local_and_server_non_item_refusals_are_recorded_in_order() {
        let mut uses = ItemUses::default();
        let slot = SlotId::of::<2>();
        let hero = source(4);
        let bodies = [Some(hero), None];
        let buy = IssuedOrder::hero(Order::Buy {
            item: ItemId::BLINK_DAGGER,
        });
        uses.record_local(slot, 15, buy.clone(), RejectReason::NotEnoughGold, bodies);
        uses.record_sent(slot, 3, 16, buy.clone(), bodies);
        uses.reject(3, RejectReason::OutOfStock, Tick::new(17));
        assert_eq!(uses.all_refusals().len(), 2);
        assert_eq!(uses.typed_refusals().len(), 2);
        assert_eq!(uses.typed_refusals()[0].by, RefusedBy::Check);
        assert_eq!(uses.typed_refusals()[0].given, Tick::new(15));
        assert_eq!(uses.typed_refusals()[0].told, Tick::new(15));
        assert_eq!(uses.typed_refusals()[1].by, RefusedBy::Server);
        assert_eq!(uses.typed_refusals()[1].given, Tick::new(16));
        assert_eq!(uses.typed_refusals()[1].told, Tick::new(17));
        assert_eq!(
            uses.all_refusals()[0],
            OrderRefusal {
                slot,
                source: Some(hero),
                sequence: None,
                issued_at: 15,
                order: buy.clone(),
                reason: RejectReason::NotEnoughGold,
            }
        );
        assert_eq!(
            uses.all_refusals()[1],
            OrderRefusal {
                slot,
                source: Some(hero),
                sequence: Some(3),
                issued_at: 16,
                order: buy,
                reason: RejectReason::OutOfStock,
            }
        );
    }
}
