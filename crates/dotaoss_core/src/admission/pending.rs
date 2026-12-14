//! Bounded in-flight orders issued by a seat and not yet settled or rejected by the server.

use dotaoss_proto::{EntityId, Order, UnitView};

use super::{ScanState, UnknownReason, Verdict};

/// Maximum unconfirmed orders tracked concurrently for one seat.
pub const MAX_PENDING_ORDERS: usize =
    (dotaoss_proto::MAX_ORDER_DELAY_TICKS as usize + 1) * dotaoss_proto::MAX_ORDERS_PER_TICK;

/// One order submitted by a seat that has not yet been settled or rejected by the server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PendingOrder {
    pub seq: u32,
    pub seen: u32,
    pub unit: Option<EntityId>,
    pub order: Order,
    pub queue: bool,
}

/// Bounded in-flight order record kept by a seat session for admission checks.
///
/// Empty instances require zero heap allocations ([`PendingOrders::EMPTY`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PendingOrders {
    orders: Vec<PendingOrder>,
    hero: Option<EntityId>,
}

impl PendingOrders {
    /// Empty, allocation-free pending-order record for stateless snapshot admission queries.
    pub const EMPTY: Self = Self {
        orders: Vec::new(),
        hero: None,
    };

    /// Shared static empty pending-order record (zero allocation).
    #[must_use]
    pub fn empty() -> &'static Self {
        static EMPTY_PENDING: PendingOrders = PendingOrders::EMPTY;
        &EMPTY_PENDING
    }

    /// Creates an empty pending-order tracker.
    #[must_use]
    pub const fn new() -> Self {
        Self::EMPTY
    }

    /// Binds the primary hero handle so `None` and `Some(hero)` selectors match the same body.
    pub fn bind_hero(&mut self, hero: Option<EntityId>) {
        self.hero = hero;
    }

    /// Records an issued order, evicting the oldest entry if the window is full.
    pub fn push(&mut self, order: PendingOrder) {
        if self.orders.len() >= MAX_PENDING_ORDERS {
            self.orders.remove(0);
        }
        self.orders.push(order);
    }

    /// Removes a rejected order by sequence number. Returns `true` if one was removed.
    pub fn reject(&mut self, seq: u32) -> bool {
        let before = self.orders.len();
        self.orders.retain(|pending| pending.seq != seq);
        self.orders.len() != before
    }

    /// Drops every pending order settled at or before `confirmed_seq`.
    pub fn settle_through(&mut self, confirmed_seq: u32) {
        self.orders.retain(|pending| pending.seq > confirmed_seq);
    }

    /// Clears all pending orders (for example, on reconnect).
    pub fn clear(&mut self) {
        self.orders.clear();
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.orders.is_empty()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.orders.len()
    }

    #[must_use]
    pub fn as_slice(&self) -> &[PendingOrder] {
        &self.orders
    }

    pub fn iter(&self) -> core::slice::Iter<'_, PendingOrder> {
        self.orders.iter()
    }

    fn same_body(
        &self,
        selector: Option<EntityId>,
        body_id: EntityId,
        hero: Option<EntityId>,
    ) -> bool {
        let hero = self.hero.or(hero);
        match selector {
            None => hero == Some(body_id),
            Some(id) => id == body_id,
        }
    }

    pub(super) fn pending_glyph(&self) -> Verdict {
        if self.orders.iter().any(|entry| entry.order == Order::Glyph) {
            Verdict::Unknown(UnknownReason::QueueState)
        } else {
            Verdict::Legal
        }
    }

    pub(super) fn pending_buyback(&self) -> Verdict {
        if self
            .orders
            .iter()
            .any(|entry| entry.order == Order::Buyback)
        {
            Verdict::Unknown(UnknownReason::QueueState)
        } else {
            Verdict::Legal
        }
    }

    pub(super) fn pending_scan(&self, scan: Option<ScanState>) -> Verdict {
        if self.orders.is_empty() {
            return Verdict::Legal;
        }
        let Some(side) = scan else {
            return Verdict::Legal;
        };
        let pending_scans = self
            .orders
            .iter()
            .filter(|entry| matches!(entry.order, Order::Scan { .. }))
            .count();
        if pending_scans > 0
            && (pending_scans >= usize::from(side.ledger.charges)
                || side.active_radars.saturating_add(pending_scans)
                    >= dotaoss_proto::MAX_SCAN_RADARS)
        {
            Verdict::Unknown(UnknownReason::QueueState)
        } else {
            Verdict::Legal
        }
    }

    pub(super) fn pending_craft_neutral(&self) -> Verdict {
        if self
            .orders
            .iter()
            .any(|entry| matches!(entry.order, Order::CraftNeutral { .. }))
        {
            Verdict::Unknown(UnknownReason::QueueState)
        } else {
            Verdict::Legal
        }
    }

    pub(super) fn pending_for_body(
        &self,
        body: &UnitView,
        hero: Option<EntityId>,
        order: Order,
        queue: bool,
    ) -> Verdict {
        if self.orders.is_empty() {
            return Verdict::Legal;
        }
        if queue && crate::order_queues(order) {
            let pending_queued = self
                .orders
                .iter()
                .filter(|entry| {
                    entry.queue
                        && crate::order_queues(entry.order)
                        && self.same_body(entry.unit, body.id, hero)
                })
                .count();
            if body.queue.len().saturating_add(pending_queued) >= crate::rules::MAX_QUEUED_ORDERS {
                return Verdict::Unknown(UnknownReason::QueueState);
            }
        }
        let conflict = match order {
            Order::Learn { .. }
            | Order::LearnTalent { .. }
            | Order::LearnAttributeBonus
            | Order::ChooseUpgrade { .. } => self.orders.iter().any(|entry| {
                matches!(
                    entry.order,
                    Order::Learn { .. }
                        | Order::LearnTalent { .. }
                        | Order::LearnAttributeBonus
                        | Order::ChooseUpgrade { .. }
                        | Order::ConsumeEdda { .. }
                        | Order::Buy { .. }
                )
            }),
            Order::Buy { .. }
            | Order::Sell { .. }
            | Order::Swap { .. }
            | Order::SwitchWard { .. }
            | Order::Disassemble { .. }
            | Order::SetCombineLock { .. }
            | Order::EjectFromStash { .. }
            | Order::Put { .. }
            | Order::Take { .. }
            | Order::ConsumeEdda { .. } => self.orders.iter().any(|entry| {
                matches!(
                    entry.order,
                    Order::Buy { .. }
                        | Order::Sell { .. }
                        | Order::Swap { .. }
                        | Order::SwitchWard { .. }
                        | Order::Disassemble { .. }
                        | Order::SetCombineLock { .. }
                        | Order::EjectFromStash { .. }
                        | Order::Put { .. }
                        | Order::Take { .. }
                        | Order::ConsumeEdda { .. }
                        | Order::Buyback
                        | Order::Use { .. }
                )
            }),
            Order::Cast { .. } | Order::Use { .. } => self.orders.iter().any(|entry| {
                self.same_body(entry.unit, body.id, hero)
                    && matches!(
                        entry.order,
                        Order::Cast { .. }
                            | Order::Use { .. }
                            | Order::Swap { .. }
                            | Order::Sell { .. }
                            | Order::Put { .. }
                            | Order::Take { .. }
                            | Order::Disassemble { .. }
                            | Order::ConsumeEdda { .. }
                    )
            }),
            Order::Move { .. }
            | Order::Attack { .. }
            | Order::MoveDirection { .. }
            | Order::Patrol { .. } => self.orders.iter().any(|entry| {
                self.same_body(entry.unit, body.id, hero)
                    && matches!(entry.order, Order::Cast { .. } | Order::Use { .. })
                    && super::readiness::cast_def(
                        body,
                        body.neutral.map(|item| item.artifact),
                        entry.order,
                    )
                    .is_some_and(|def| !def.immediate)
            }),
            _ => false,
        };
        if conflict {
            Verdict::Unknown(UnknownReason::QueueState)
        } else {
            Verdict::Legal
        }
    }
}
