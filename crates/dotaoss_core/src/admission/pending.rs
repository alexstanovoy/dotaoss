//! Bounded in-flight orders issued by a seat and not yet settled or rejected by the server.
//!
//! Tracks both connection-scoped `(seq, seen)` settlement correlation and admission conflict
//! detection in one `VecDeque` window. Pending orders can downgrade a snapshot-`Legal` order to
//! `Verdict::Unknown(UnknownReason::QueueState)` when an in-flight order may alter its
//! preconditions, but **never rescue a snapshot-`Illegal` verdict**: `Verdict::Illegal` is always
//! evaluated strictly against the latest observed snapshot.

use std::collections::VecDeque;

use dotaoss_proto::{
    EntityId, Order, OrderSettlement, PlayerId, QueueMode, RecordedOrder, ScanView, SeatOrder,
    Tick, UnitView,
};

use super::{UnknownReason, Verdict};

/// Maximum unconfirmed orders tracked concurrently for one seat: at least a full
/// intentional-delay window at the wire's per-tick budget.
pub const MAX_PENDING_ORDERS: usize =
    (dotaoss_proto::MAX_ORDER_DELAY_TICKS as usize + 1) * dotaoss_proto::MAX_ORDERS_PER_TICK;

/// One order submitted by a seat that has not yet been settled or rejected by the server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingOrder {
    pub seq: u32,
    /// Original ability-bar layout revision observed when this order was created.
    pub layout: Option<u32>,
    pub order: RecordedOrder,
}

impl PendingOrder {
    pub const fn unit(seq: u32, unit: Option<EntityId>, order: Order, queue: QueueMode) -> Self {
        Self {
            seq,
            layout: None,
            order: RecordedOrder::Unit { unit, order, queue },
        }
    }

    pub const fn unit_with_layout(
        seq: u32,
        unit: Option<EntityId>,
        order: Order,
        layout: Option<u32>,
        queue: QueueMode,
    ) -> Self {
        Self {
            seq,
            layout,
            order: RecordedOrder::Unit { unit, order, queue },
        }
    }

    pub const fn seat(seq: u32, order: SeatOrder) -> Self {
        Self {
            seq,
            layout: None,
            order: RecordedOrder::Seat(order),
        }
    }

    pub fn cheat(seq: u32, unit: Option<EntityId>, cheat: dotaoss_proto::Cheat) -> Self {
        Self {
            seq,
            layout: None,
            order: RecordedOrder::cheat(unit, cheat),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    order: PendingOrder,
    seen: Tick,
    /// `false` once rejected by the server; retained in the window so an [`OrderSettlement`]
    /// referencing the rejected sequence still advances [`PendingOrders::confirmed_through`].
    active: bool,
}

/// Bounded in-flight order and settlement window kept by a seat session for admission checks.
///
/// Empty instances require zero heap allocations ([`PendingOrders::empty`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PendingOrders {
    connection: Option<PlayerId>,
    orders: VecDeque<Entry>,
    active_len: usize,
    confirmed_through: u32,
    hero: Option<EntityId>,
}

impl PendingOrders {
    /// Shared static empty pending-order record (zero allocation).
    #[must_use]
    pub fn empty() -> &'static Self {
        static EMPTY_PENDING: PendingOrders = PendingOrders {
            connection: None,
            orders: VecDeque::new(),
            active_len: 0,
            confirmed_through: 0,
            hero: None,
        };
        &EMPTY_PENDING
    }

    /// Binds this window to a server connection. Returns `true` and resets pending orders and
    /// confirmation progress when the connection changed.
    pub fn bind_connection(&mut self, connection: PlayerId) -> bool {
        if self.connection == Some(connection) {
            return false;
        }
        self.connection = Some(connection);
        self.orders.clear();
        self.active_len = 0;
        self.confirmed_through = 0;
        true
    }

    /// Binds the primary hero handle so `None` and `Some(hero)` selectors match the same body.
    pub fn bind_hero(&mut self, hero: Option<EntityId>) {
        self.hero = hero;
    }

    /// Whether the confirmation window has reached [`MAX_PENDING_ORDERS`].
    #[must_use]
    pub fn is_full(&self) -> bool {
        self.orders.len() >= MAX_PENDING_ORDERS
    }

    /// Highest locally issued sequence number settled by an authenticated snapshot.
    #[must_use]
    pub const fn confirmed_through(&self) -> u32 {
        self.confirmed_through
    }

    /// Records an issued order (without a specific `seen` tick), evicting the oldest entry if full.
    pub fn push(&mut self, order: PendingOrder) {
        self.push_at(order, Tick::ZERO);
    }

    /// Records an issued order with the `seen` snapshot tick it declared, evicting the oldest entry
    /// in O(1) if the window is full.
    #[expect(
        clippy::arithmetic_side_effects,
        reason = "active_len <= orders.len() <= MAX_PENDING_ORDERS after evicting when full"
    )]
    pub fn push_at(&mut self, order: PendingOrder, seen: Tick) {
        if self.orders.len() >= MAX_PENDING_ORDERS
            && let Some(evicted) = self.orders.pop_front()
            && evicted.active
        {
            self.active_len = self.active_len.saturating_sub(1);
        }
        self.orders.push_back(Entry {
            order,
            seen,
            active: true,
        });
        self.active_len += 1;
    }

    /// Correlates a snapshot's [`OrderSettlement`] against this connection's recorded `(seq, seen)`
    /// pairs and settles all entries up to the confirmed sequence.
    pub fn settle_snapshot(&mut self, settlement: Option<OrderSettlement>, tick: Tick) -> u32 {
        let Some(settled) = settlement else {
            return self.confirmed_through;
        };
        if settled.connection != self.connection || settled.tick > tick {
            return self.confirmed_through;
        }
        let Some(seen) = settled.seen else {
            return self.confirmed_through;
        };
        if !self
            .orders
            .iter()
            .any(|entry| entry.order.seq == settled.sequence && entry.seen == seen)
        {
            return self.confirmed_through;
        }
        self.settle_through(settled.sequence);
        self.confirmed_through
    }

    /// Drops every pending order settled at or before `confirmed_seq`.
    pub fn settle_through(&mut self, confirmed_seq: u32) {
        self.confirmed_through = self.confirmed_through.max(confirmed_seq);
        while self
            .orders
            .front()
            .is_some_and(|entry| entry.order.seq <= self.confirmed_through)
        {
            if let Some(evicted) = self.orders.pop_front()
                && evicted.active
            {
                self.active_len = self.active_len.saturating_sub(1);
            }
        }
    }

    /// Marks a rejected order inactive for admission conflicts. Returns `true` if one was active.
    pub fn reject(&mut self, seq: u32) -> bool {
        let mut removed = false;
        for entry in &mut self.orders {
            if entry.active && entry.order.seq == seq {
                entry.active = false;
                self.active_len = self.active_len.saturating_sub(1);
                removed = true;
            }
        }
        removed
    }

    /// Clears all pending orders (for example, on reconnect).
    pub fn clear(&mut self) {
        self.orders.clear();
        self.active_len = 0;
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.active_len == 0
    }

    #[must_use]
    pub const fn len(&self) -> usize {
        self.active_len
    }

    pub fn iter(&self) -> impl Iterator<Item = &PendingOrder> {
        self.orders
            .iter()
            .filter(|entry| entry.active)
            .map(|entry| &entry.order)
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
        if self
            .iter()
            .any(|entry| matches!(entry.order, RecordedOrder::Seat(SeatOrder::Glyph)))
        {
            Verdict::Unknown(UnknownReason::QueueState)
        } else {
            Verdict::Legal
        }
    }

    pub(super) fn pending_buyback(&self) -> Verdict {
        if self.iter().any(|entry| {
            matches!(
                entry.order,
                RecordedOrder::Seat(SeatOrder::Buyback)
                    | RecordedOrder::Unit {
                        order: Order::Buy { .. },
                        ..
                    }
            )
        }) {
            Verdict::Unknown(UnknownReason::QueueState)
        } else {
            Verdict::Legal
        }
    }

    pub(super) fn pending_scan(&self, scan: Option<&ScanView>) -> Verdict {
        if self.is_empty() {
            return Verdict::Legal;
        }
        let Some(side) = scan else {
            return Verdict::Legal;
        };
        let pending_scans = self
            .iter()
            .filter(|entry| matches!(entry.order, RecordedOrder::Seat(SeatOrder::Scan { .. })))
            .count();
        if pending_scans > 0
            && (pending_scans >= usize::from(side.charges)
                || side.radars.len().saturating_add(pending_scans)
                    >= dotaoss_proto::MAX_SCAN_RADARS)
        {
            Verdict::Unknown(UnknownReason::QueueState)
        } else {
            Verdict::Legal
        }
    }

    pub(super) fn pending_craft_neutral(&self) -> Verdict {
        if self.iter().any(|entry| {
            matches!(
                entry.order,
                RecordedOrder::Unit {
                    order: Order::CraftNeutral { .. },
                    ..
                }
            )
        }) {
            Verdict::Unknown(UnknownReason::QueueState)
        } else {
            Verdict::Legal
        }
    }

    pub(super) fn pending_for_body(
        &self,
        body: &UnitView,
        hero: Option<EntityId>,
        order: &Order,
        queue: QueueMode,
    ) -> Verdict {
        if self.is_empty() {
            return Verdict::Legal;
        }
        if queue == QueueMode::Append && crate::order_queues(order) {
            let pending_queued = self
                .iter()
                .filter(|entry| {
                    matches!(
                        &entry.order,
                        RecordedOrder::Unit {
                            unit,
                            order: pending_order,
                            queue: pending_queue,
                        } if *pending_queue != QueueMode::Now
                            && crate::order_queues(pending_order)
                            && self.same_body(*unit, body.id, hero)
                    )
                })
                .count();
            if body.queue().len().saturating_add(pending_queued) >= crate::rules::MAX_QUEUED_ORDERS
            {
                return Verdict::Unknown(UnknownReason::QueueState);
            }
        }
        let conflict = self.iter().any(|entry| {
            let same = self.same_body(entry.order.selector(), body.id, hero);
            if body_order_conflicts(order, &entry.order, same) {
                return true;
            }
            same && matches!(
                order,
                Order::Move { .. }
                    | Order::Attack { .. }
                    | Order::MoveDirection { .. }
                    | Order::Patrol { .. }
            ) && matches!(
                &entry.order,
                RecordedOrder::Unit {
                    order: pending_order @ (Order::Cast { .. } | Order::Use { .. }),
                    ..
                } if super::readiness::cast_def(
                    body,
                    body.neutral.and_then(|item| item.artifact),
                    pending_order,
                )
                .is_some_and(|def| !def.immediate)
            )
        });
        if conflict {
            Verdict::Unknown(UnknownReason::QueueState)
        } else {
            Verdict::Legal
        }
    }
}

const fn is_learning_order(order: &Order) -> bool {
    matches!(
        order,
        Order::Learn { .. }
            | Order::LearnTalent { .. }
            | Order::LearnAttributeBonus
            | Order::ChooseUpgrade { .. }
    )
}

const fn is_economy_order(order: &Order) -> bool {
    matches!(
        order,
        Order::Buy { .. }
            | Order::Sell { .. }
            | Order::Swap { .. }
            | Order::SwitchWard { .. }
            | Order::Disassemble { .. }
            | Order::SetCombineLock { .. }
            | Order::Put { .. }
            | Order::Take { .. }
            | Order::ConsumeEdda { .. }
    )
}

const fn is_economy_recorded(order: &RecordedOrder) -> bool {
    match order {
        RecordedOrder::Unit { order, .. } => is_economy_order(order),
        RecordedOrder::Seat(SeatOrder::EjectFromStash { .. }) => true,
        RecordedOrder::Seat(_) | RecordedOrder::Cheat { .. } => false,
    }
}

const fn body_order_conflicts(new: &Order, pending: &RecordedOrder, same_body: bool) -> bool {
    match new {
        Order::CraftNeutral { .. } => matches!(
            pending,
            RecordedOrder::Unit {
                order: Order::CraftNeutral { .. },
                ..
            }
        ),
        _ if is_learning_order(new) => matches!(
            pending,
            RecordedOrder::Unit { order, .. }
                if is_learning_order(order)
                    || matches!(order, Order::ConsumeEdda { .. } | Order::Buy { .. })
        ),
        Order::Buy { .. } => {
            is_economy_recorded(pending)
                || matches!(
                    pending,
                    RecordedOrder::Seat(SeatOrder::Buyback)
                        | RecordedOrder::Unit {
                            order: Order::Use { .. },
                            ..
                        }
                )
                || matches!(pending, RecordedOrder::Unit { order, .. } if is_learning_order(order))
        }
        _ if is_economy_order(new) => {
            is_economy_recorded(pending)
                || matches!(
                    pending,
                    RecordedOrder::Seat(SeatOrder::Buyback)
                        | RecordedOrder::Unit {
                            order: Order::Use { .. } | Order::ChooseUpgrade { .. },
                            ..
                        }
                )
        }
        Order::Cast { .. } | Order::Use { .. } => {
            same_body
                && matches!(
                    pending,
                    RecordedOrder::Unit {
                        order: Order::Cast { .. }
                            | Order::Use { .. }
                            | Order::Buy { .. }
                            | Order::Swap { .. }
                            | Order::Sell { .. }
                            | Order::Put { .. }
                            | Order::Take { .. }
                            | Order::Disassemble { .. }
                            | Order::ConsumeEdda { .. },
                        ..
                    }
                )
        }
        _ => false,
    }
}
