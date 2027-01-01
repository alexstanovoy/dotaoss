//! The orders a client gives: what it asked for, what went out on the wire,
//! and what stands after the server's answers.

use dotaoss_proto::{
    Cheat, EntityId, ItemSlot, Order, QueueMode, RecordedOrder, SeatOrder, UnitView,
};

use crate::session::{ClientSession, SessionError};

/// Upper bound on distinct controlled bodies tracked concurrently per seat.
pub const MAX_CONTROLLED_BODIES: usize = 64;

const _: () = assert!(MAX_CONTROLLED_BODIES <= dotaoss_proto::limits::MAX_ORDERS_PER_TICK);

/// Which of a seat's controlled bodies an order drives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ControlledUnit {
    Hero,
    Courier,
    Unit(EntityId),
}

/// An order issued by a seated client: a unit order, a seat-level order, or a cheat.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum IssuedOrder {
    Unit {
        /// `None` selects the own hero; `Some` names another unit the seat drives (its courier, a
        /// summon, an illusion or a dominated creep).
        unit: Option<EntityId>,
        order: Order,
        /// How it interacts with the unit's current action and pending queue.
        queue: QueueMode,
    },
    Seat(SeatOrder),
    Cheat {
        /// `None` targets the seat's own hero; `Some` targets another unit.
        unit: Option<EntityId>,
        cheat: Box<Cheat>,
    },
}

impl IssuedOrder {
    /// An order for the seat's own hero.
    pub const fn hero(order: Order) -> IssuedOrder {
        IssuedOrder::Unit {
            unit: None,
            order,
            queue: QueueMode::Now,
        }
    }

    /// An order for the seat's courier, the unit `id`.
    pub const fn courier(id: EntityId, order: Order) -> IssuedOrder {
        IssuedOrder::Unit {
            unit: Some(id),
            order,
            queue: QueueMode::Now,
        }
    }

    /// An order for an explicit unit selector (`None` for the seat's own hero).
    pub const fn unit(unit: Option<EntityId>, order: Order) -> IssuedOrder {
        IssuedOrder::Unit {
            unit,
            order,
            queue: QueueMode::Now,
        }
    }

    /// A seat-level order (Glyph, Buyback, Scan, or EjectFromStash).
    pub const fn seat(order: SeatOrder) -> IssuedOrder {
        IssuedOrder::Seat(order)
    }

    /// A cheat command targeting the seat's own hero (or match-wide).
    pub fn cheat(cheat: Cheat) -> IssuedOrder {
        IssuedOrder::Cheat {
            unit: None,
            cheat: Box::new(cheat),
        }
    }

    /// A cheat command targeting an explicit unit (`None` for the seat's own hero).
    pub fn cheat_on(unit: Option<EntityId>, cheat: Cheat) -> IssuedOrder {
        IssuedOrder::Cheat {
            unit,
            cheat: Box::new(cheat),
        }
    }

    /// The same order, queued behind what the unit does and has queued.
    pub fn queued(self) -> IssuedOrder {
        match self {
            IssuedOrder::Unit { unit, order, .. } => IssuedOrder::Unit {
                unit,
                order,
                queue: QueueMode::Append,
            },
            other => other,
        }
    }

    /// The same order, keeping the current action running and replacing the pending queue.
    pub fn replace_queued(self) -> IssuedOrder {
        match self {
            IssuedOrder::Unit { unit, order, .. } => IssuedOrder::Unit {
                unit,
                order,
                queue: QueueMode::ReplaceQueued,
            },
            other => other,
        }
    }

    /// Whether it waits behind the current action: given queued, and of the
    /// orders that queue.
    pub const fn waits(&self) -> bool {
        match self {
            IssuedOrder::Unit { order, queue, .. } => {
                !matches!(queue, QueueMode::Now) && dotaoss_core::order_queues(order)
            }
            IssuedOrder::Seat(_) | IssuedOrder::Cheat { .. } => false,
        }
    }

    /// The unit selector carried by a unit or cheat order (`None` for own hero or seat orders).
    pub const fn unit_selector(&self) -> Option<EntityId> {
        match *self {
            IssuedOrder::Unit { unit, .. } | IssuedOrder::Cheat { unit, .. } => unit,
            IssuedOrder::Seat(_) => None,
        }
    }

    /// Borrows the unit order payload when this is [`IssuedOrder::Unit`].
    pub const fn as_unit(&self) -> Option<(Option<EntityId>, &Order, QueueMode)> {
        match self {
            IssuedOrder::Unit { unit, order, queue } => Some((*unit, order, *queue)),
            IssuedOrder::Seat(_) | IssuedOrder::Cheat { .. } => None,
        }
    }

    /// Borrows the underlying unit [`Order`] when this is [`IssuedOrder::Unit`].
    pub const fn unit_order(&self) -> Option<&Order> {
        match self {
            IssuedOrder::Unit { order, .. } => Some(order),
            IssuedOrder::Seat(_) | IssuedOrder::Cheat { .. } => None,
        }
    }

    /// The queue mode for unit orders (`QueueMode::Now` for seat and cheat orders).
    pub const fn queue_mode(&self) -> QueueMode {
        match self {
            IssuedOrder::Unit { queue, .. } => *queue,
            IssuedOrder::Seat(_) | IssuedOrder::Cheat { .. } => QueueMode::Now,
        }
    }

    /// Borrows the seat order payload when this is [`IssuedOrder::Seat`].
    pub const fn as_seat(&self) -> Option<&SeatOrder> {
        match self {
            IssuedOrder::Seat(order) => Some(order),
            IssuedOrder::Unit { .. } | IssuedOrder::Cheat { .. } => None,
        }
    }

    /// Borrows the cheat payload when this is [`IssuedOrder::Cheat`].
    pub fn as_cheat(&self) -> Option<(Option<EntityId>, &Cheat)> {
        match self {
            IssuedOrder::Cheat { unit, cheat } => Some((*unit, cheat)),
            IssuedOrder::Unit { .. } | IssuedOrder::Seat(_) => None,
        }
    }

    pub fn to_recorded(&self) -> RecordedOrder {
        self.clone().into()
    }
}

impl From<IssuedOrder> for RecordedOrder {
    fn from(issued: IssuedOrder) -> Self {
        match issued {
            IssuedOrder::Unit { unit, order, queue } => Self::Unit { unit, order, queue },
            IssuedOrder::Seat(order) => Self::Seat(order),
            IssuedOrder::Cheat { unit, cheat } => Self::Cheat { unit, cheat },
        }
    }
}

impl From<RecordedOrder> for IssuedOrder {
    fn from(recorded: RecordedOrder) -> Self {
        match recorded {
            RecordedOrder::Unit { unit, order, queue } => Self::Unit { unit, order, queue },
            RecordedOrder::Seat(order) => Self::Seat(order),
            RecordedOrder::Cheat { unit, cheat } => Self::Cheat { unit, cheat },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SentBodyOrder {
    sequence: u32,
    issued: IssuedOrder,
}

/// The queued orders given to a body since its standing order and not refused since, by
/// sequence: the server's queue may hold any of them. It takes them up in the order given, so
/// the oldest are the first gone; only the newest `MAX_QUEUED_ORDERS` are kept, and an older
/// one dropped for room leaves the body queued for good.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct PendingQueued {
    sequences: Vec<u32>,
    dropped_for_room: bool,
}

impl PendingQueued {
    fn push(&mut self, sequence: u32) {
        if self.sequences.len() == dotaoss_core::rules::MAX_QUEUED_ORDERS {
            self.sequences.remove(0);
            self.dropped_for_room = true;
        }
        self.sequences.push(sequence);
    }

    /// Forgets a refused order. Answers whether it was one of these.
    fn refuse(&mut self, sequence: u32) -> bool {
        let before = self.sequences.len();
        self.sequences.retain(|&pending| pending != sequence);
        self.sequences.len() != before
    }

    fn any(&self) -> bool {
        self.dropped_for_room || !self.sequences.is_empty()
    }

    /// Takes back what an order that replaced the queue took out when the server refuses it:
    /// the older orders come first.
    fn restore(&mut self, mut older: Self) {
        older.dropped_for_room |= self.dropped_for_room;
        for sequence in std::mem::take(&mut self.sequences) {
            older.push(sequence);
        }
        *self = older;
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct BodyRollback {
    sequence: u32,
    previous: Option<SentBodyOrder>,
    /// The queue the order replaced.
    queued: PendingQueued,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct BodyOrders {
    current: Option<SentBodyOrder>,
    rollback: Option<BodyRollback>,
    /// Orders queued behind `current` since it was given: the server's queue
    /// then holds more than the ledger knows, so the standing order is
    /// neither left unsent as a repeat nor given again.
    queued: PendingQueued,
}

static EMPTY_BODY_ORDERS: BodyOrders = BodyOrders {
    current: None,
    rollback: None,
    queued: PendingQueued {
        sequences: Vec::new(),
        dropped_for_room: false,
    },
};

/// Bounded per-body record of standing orders, keyed by wire selector (`None` for
/// the primary hero, `Some(id)` for couriers, illusions, clones, and summons), so
/// repeats can be left unsent and rejected orders undone without cross-unit clobbering.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OrderLedger {
    bodies: Vec<(Option<EntityId>, BodyOrders)>,
    hero: Option<EntityId>,
    last_seq: Option<u32>,
}

pub fn upsert_bounded_body<T: Default>(
    bodies: &mut Vec<(Option<EntityId>, T)>,
    selector: Option<EntityId>,
    is_idle: impl Fn(&T) -> bool,
) -> &mut T {
    if let Some(index) = bodies.iter().position(|(key, _)| *key == selector) {
        return &mut bodies[index].1;
    }
    if bodies.len() >= MAX_CONTROLLED_BODIES {
        let idle = bodies
            .iter()
            .position(|(key, body)| key.is_some() && is_idle(body));
        let victim = idle.or_else(|| bodies.iter().position(|(key, _)| key.is_some()));
        if let Some(index) = victim {
            bodies.remove(index);
        }
    }
    let index = bodies.len();
    bodies.push((selector, T::default()));
    &mut bodies[index].1
}

impl OrderLedger {
    fn normalize(&self, unit: Option<EntityId>) -> Option<EntityId> {
        unit.filter(|id| Some(*id) != self.hero)
    }

    fn normalized_order(&self, issued: IssuedOrder) -> IssuedOrder {
        match issued {
            IssuedOrder::Unit { unit, order, queue } => IssuedOrder::Unit {
                unit: self.normalize(unit),
                order,
                queue,
            },
            IssuedOrder::Cheat { unit, cheat } => IssuedOrder::Cheat {
                unit: self.normalize(unit),
                cheat,
            },
            IssuedOrder::Seat(order) => IssuedOrder::Seat(order),
        }
    }

    /// Binds the current primary hero entity so explicit `Some(hero_id)` selectors share
    /// the primary hero's `None` ledger entry.
    pub fn bind_hero(&mut self, hero: Option<EntityId>) {
        self.hero = hero;
        if let Some(id) = hero
            && let Some(idx) = self.bodies.iter().position(|(k, _)| *k == Some(id))
        {
            let (_, mut moved) = self.bodies.remove(idx);
            if let Some(standing) = &mut moved.current
                && let IssuedOrder::Unit { unit, .. } = &mut standing.issued
            {
                *unit = None;
            }
            if let Some(rb) = &mut moved.rollback
                && let Some(prev) = &mut rb.previous
                && let IssuedOrder::Unit { unit, .. } = &mut prev.issued
            {
                *unit = None;
            }
            *self.body_mut(None) = moved;
        }
    }

    /// Whether the order repeats the standing one of its body exactly. Only
    /// moves (also in a direction) and attacks stand; anything else is a one-shot.
    pub fn repeats(&self, issued: IssuedOrder) -> bool {
        let issued = self.normalized_order(issued);
        let IssuedOrder::Unit {
            unit,
            ref order,
            queue,
        } = issued
        else {
            return false;
        };
        let body = self.body(unit);
        is_standing(order)
            && queue == QueueMode::Now
            && !body.queued.any()
            && body
                .current
                .as_ref()
                .is_some_and(|standing| standing.issued == issued)
    }

    /// Records an order after it was sent with a strictly increasing sequence.
    ///
    /// A one-shot that `ends_body` (see [`ends_body`]) clears the standing
    /// order without itself standing.
    pub fn record(
        &mut self,
        seq: u32,
        issued: IssuedOrder,
        ends_body: bool,
    ) -> Result<(), SessionError> {
        if let Some(previous) = self.last_seq
            && seq <= previous
        {
            return Err(SessionError::OrderSequence {
                incoming: seq,
                previous,
            });
        }
        self.last_seq = Some(seq);
        let issued = self.normalized_order(issued);
        let IssuedOrder::Unit {
            unit, ref order, ..
        } = issued
        else {
            return Ok(());
        };
        if issued.waits() {
            self.body_mut(unit).queued.push(seq);
        } else if is_standing(order) {
            self.body_mut(unit).transition(
                seq,
                Some(SentBodyOrder {
                    sequence: seq,
                    issued,
                }),
            );
        } else if ends_body {
            self.body_mut(unit).transition(seq, None);
        }
        Ok(())
    }

    /// Undoes a refused order: the preceding standing order and queue come back when it was a
    /// body's newest, and a refused queued order is no longer one the server may hold.
    pub fn reject(&mut self, seq: u32) -> bool {
        self.bodies.iter_mut().any(|(_, body)| body.reject(seq))
    }

    /// Clears one body's order after the body itself changed.
    pub fn clear(&mut self, unit: Option<EntityId>) {
        let key = self.normalize(unit);
        if let Some((_, body)) = self.bodies.iter_mut().find(|(k, _)| *k == key) {
            *body = BodyOrders::default();
        }
    }

    /// The sequence and order standing for one body.
    pub fn standing(&self, unit: Option<EntityId>) -> Option<(u32, IssuedOrder)> {
        self.body(unit)
            .current
            .as_ref()
            .map(|standing| (standing.sequence, standing.issued.clone()))
    }

    /// The orders standing for the hero first, then each explicit unit, omitting
    /// any body with orders queued behind its standing order.
    pub fn standing_orders(&self) -> Vec<IssuedOrder> {
        let hero = self
            .bodies
            .iter()
            .filter(|(key, body)| key.is_none() && !body.queued.any())
            .filter_map(|(_, body)| {
                body.current
                    .as_ref()
                    .map(|standing| standing.issued.clone())
            });
        let rest = self
            .bodies
            .iter()
            .filter(|(key, body)| key.is_some() && !body.queued.any())
            .filter_map(|(_, body)| {
                body.current
                    .as_ref()
                    .map(|standing| standing.issued.clone())
            });
        hero.chain(rest).collect()
    }

    /// The last sequence recorded, standing or not.
    pub const fn last_seq(&self) -> Option<u32> {
        self.last_seq
    }

    /// Advances the monotonic sequence floor to at least `committed` so a fresh or restarted
    /// session resuming an existing seat never collides with sequences from a prior connection.
    pub fn adopt_min_seq(&mut self, committed: u32) {
        if committed > 0 {
            self.last_seq = Some(self.last_seq.map_or(committed, |prev| prev.max(committed)));
        }
    }

    /// Returns a cloned ledger with each standing directive mapped or dropped through `f`.
    pub fn map_standing(
        &self,
        mut f: impl FnMut(IssuedOrder) -> Option<IssuedOrder>,
    ) -> OrderLedger {
        let mut bodies = self.bodies.clone();
        for (_, body) in &mut bodies {
            body.current = map_standing_entry(body.current.take(), &mut f);
            if let Some(rollback) = &mut body.rollback {
                rollback.previous = map_standing_entry(rollback.previous.take(), &mut f);
            }
        }
        bodies.retain(|(key, body)| {
            key.is_none() || body.current.is_some() || body.rollback.is_some() || body.queued.any()
        });
        OrderLedger {
            bodies,
            hero: self.hero,
            last_seq: self.last_seq,
        }
    }

    fn body(&self, unit: Option<EntityId>) -> &BodyOrders {
        let key = self.normalize(unit);
        self.bodies
            .iter()
            .find(|(k, _)| *k == key)
            .map_or(&EMPTY_BODY_ORDERS, |(_, body)| body)
    }

    fn body_mut(&mut self, unit: Option<EntityId>) -> &mut BodyOrders {
        let key = self.normalize(unit);
        upsert_bounded_body(&mut self.bodies, key, |body| {
            body.current.is_none() && body.rollback.is_none() && !body.queued.any()
        })
    }
}

impl BodyOrders {
    fn transition(&mut self, sequence: u32, current: Option<SentBodyOrder>) {
        self.rollback = Some(BodyRollback {
            sequence,
            previous: self.current.take(),
            queued: std::mem::take(&mut self.queued),
        });
        self.current = current;
    }

    fn reject(&mut self, sequence: u32) -> bool {
        // A queued order refused after a later order replaced the queue is gone from what that
        // order would give back.
        let mut refused = self.queued.refuse(sequence);
        if let Some(rollback) = &mut self.rollback {
            refused |= rollback.queued.refuse(sequence);
        }
        if refused {
            return true;
        }
        let Some(rollback) = self
            .rollback
            .take_if(|rollback| rollback.sequence == sequence)
        else {
            return false;
        };
        self.current = rollback.previous;
        self.queued.restore(rollback.queued);
        true
    }
}

fn map_standing_entry(
    standing: Option<SentBodyOrder>,
    f: &mut impl FnMut(IssuedOrder) -> Option<IssuedOrder>,
) -> Option<SentBodyOrder> {
    let mut standing = standing?;
    assert!(matches!(&standing.issued, IssuedOrder::Unit { order, .. } if is_standing(order)));
    standing.issued = f(standing.issued)?;
    assert!(matches!(&standing.issued, IssuedOrder::Unit { order, .. } if is_standing(order)));
    Some(standing)
}

/// Whether the controlled body an order's selector names stands.
pub fn body_alive(session: &ClientSession, unit: Option<EntityId>) -> bool {
    let Some(facts) = session.admission_facts() else {
        return false;
    };
    match unit {
        None => session
            .own_hero()
            .is_some_and(|body| unit_alive(body) && facts.controls(body)),
        Some(id) => session
            .current()
            .and_then(|view| view.unit(id))
            .is_some_and(|body| unit_alive(body) && facts.controls(body)),
    }
}

fn unit_alive(unit: &UnitView) -> bool {
    unit.hp > 0
}

const fn is_standing(order: &Order) -> bool {
    matches!(
        order,
        Order::Move { .. } | Order::MoveDirection { .. } | Order::Attack { .. }
    )
}

pub(crate) use dotaoss_core::admission::item_in;

/// Whether an order ends its body's standing move or attack by
/// [`dotaoss_core::ends_standing_order`], reading the ability or item in the slot
/// it names off the body as the session last saw it.
pub fn ends_body(session: &ClientSession, issued: IssuedOrder) -> bool {
    let IssuedOrder::Unit { unit, order, .. } = issued else {
        return false;
    };
    let body = match unit {
        None => session.own_hero(),
        Some(id) => session.admission_facts().and_then(|facts| {
            session
                .current()?
                .unit(id)
                .filter(|body| facts.controls(body))
        }),
    };
    let (ability, item) = match (&order, body) {
        (&Order::Cast { slot, .. }, Some(unit)) => (
            unit.abilities.get(usize::from(slot.index())).map(|a| a.id),
            None,
        ),
        (&Order::Use { slot, .. }, Some(unit)) => {
            let item = if slot == ItemSlot::NEUTRAL {
                unit.neutral.and_then(|eq| eq.artifact)
            } else {
                item_in(unit, slot).map(|i| i.id)
            };
            (None, item)
        }
        _ => (None, None),
    };
    dotaoss_core::ends_standing_order(&order, ability, item)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dotaoss_proto::{AttackTarget, NavTarget, SlotId, Target, Vec2};

    #[test]
    fn multi_unit_orders_never_clobber_courier_or_each_other() {
        let courier = EntityId::new(2, 1);
        let summon = EntityId::new(3, 1);
        let clone = EntityId::new(4, 1);

        let hero_move = IssuedOrder::hero(Order::Move {
            target: NavTarget::Pos(Vec2::from_ints(100, 100)),
        });
        let courier_move = IssuedOrder::courier(
            courier,
            Order::Move {
                target: NavTarget::Pos(Vec2::from_ints(200, 200)),
            },
        );
        let summon_atk = IssuedOrder::unit(
            Some(summon),
            Order::Attack {
                target: AttackTarget::Pos(Vec2::from_ints(300, 300)),
            },
        );
        let clone_atk = IssuedOrder::unit(
            Some(clone),
            Order::Attack {
                target: AttackTarget::Pos(Vec2::from_ints(400, 400)),
            },
        );

        let mut ledger = OrderLedger::default();
        ledger.record(1, hero_move.clone(), false).unwrap();
        ledger.record(2, courier_move.clone(), false).unwrap();
        ledger.record(3, summon_atk.clone(), false).unwrap();
        ledger.record(4, clone_atk.clone(), false).unwrap();

        assert_eq!(ledger.standing(None), Some((1, hero_move)));
        assert_eq!(
            ledger.standing(Some(courier)),
            Some((2, courier_move.clone())),
            "summon and clone orders must never clobber courier standing order"
        );
        assert_eq!(ledger.standing(Some(summon)), Some((3, summon_atk.clone())));
        assert_eq!(ledger.standing(Some(clone)), Some((4, clone_atk)));

        assert!(ledger.repeats(courier_move.clone()));
        assert!(ledger.repeats(summon_atk.clone()));
        assert!(ledger.reject(4));
        assert_eq!(ledger.standing(Some(clone)), None);
        assert_eq!(ledger.standing(Some(courier)), Some((2, courier_move)));
        assert_eq!(ledger.standing(Some(summon)), Some((3, summon_atk)));
    }

    #[test]
    fn explicit_hero_item_orders_use_the_same_reported_waits_and_body_as_implicit_orders() {
        use dotaoss_core::admission::{Verdict, item_readiness};
        use dotaoss_proto::RejectReason;
        let mut session = crate::ClientSession::seat(
            crate::MatchStatic::new(&crate::session::tests::test_match_info()).unwrap(),
            SlotId::of::<0>(),
            None,
            crate::SessionOptions::default(),
        )
        .unwrap();
        let mut hero = crate::session::tests::unit_row(1, dotaoss_proto::UnitKind::Hero, 600);
        let tp = dotaoss_proto::ItemView {
            id: dotaoss_proto::ItemId::TOWN_PORTAL_SCROLL,
            level: 1,
            charges: Some(1),
            mode: None,
            aim: Some(dotaoss_proto::Aim::Building),
            owner: SlotId::of::<0>(),
            dispenser: None,
            rune: None,
            expires_in: None,
            on: None,
            own: Some(dotaoss_proto::OwnItemView {
                cooldown: None,
                mute_left: dotaoss_proto::Ticks::ZERO,
                mana_cost: 75,
                range: None,
                recharge_left: dotaoss_proto::Ticks::ZERO,
                selling: false,
                locked: false,
                disassembly: None,
                sell_price: None,
                rune_left: None,
            }),
        };
        hero.town_portal = Some(tp);
        let mut blink = dotaoss_proto::ItemView {
            id: dotaoss_proto::ItemId::BLINK_DAGGER,
            charges: None,
            aim: Some(dotaoss_proto::Aim::Point),
            ..tp
        };
        blink.set_mana_cost(0);
        hero.items = vec![None, None, None, None, None, None, Some(blink)];
        hero.neutral = Some(dotaoss_proto::NeutralEquipmentView {
            artifact: Some(dotaoss_proto::ItemId::BLINK_DAGGER),
            enchantment: None,
            own: Some(dotaoss_proto::OwnNeutralView {
                cooldown: None,
                mana_cost: 0,
                range: None,
                on: None,
                crafted_tier: None,
            }),
        });
        let view = crate::session::tests::view_at(10, vec![hero.clone()]);
        session
            .ingest_tick(crate::session::tests::side_record(view), &mut ())
            .unwrap();

        let tp_order = Order::Use {
            slot: ItemSlot::TOWN_PORTAL,
            target: Target::None,
        };
        let explicit_tp = IssuedOrder::unit(Some(hero.id), tp_order);
        let mut sent = None;
        {
            let mut seat = session.seated().unwrap();
            let seen = seat.latest();
            seat.issue(explicit_tp.clone(), seen, |outgoing| {
                sent = Some(outgoing.clone());
                Ok::<_, ()>(())
            })
            .unwrap();
        }
        let sent = sent.unwrap();
        assert_eq!(sent.order, RecordedOrder::from(explicit_tp.clone()));
        assert_eq!(
            ends_body(&session, explicit_tp),
            ends_body(&session, IssuedOrder::hero(tp_order))
        );

        let neutral_order = Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::Pos(Vec2::from_ints(500, 500)),
        };
        let explicit_neutral = IssuedOrder::unit(Some(hero.id), neutral_order);
        assert_eq!(
            ends_body(&session, explicit_neutral),
            ends_body(&session, IssuedOrder::hero(neutral_order)),
            "explicit own hero id must resolve neutral item in ends_body"
        );

        let explicit_swap = IssuedOrder::unit(
            Some(hero.id),
            Order::Swap {
                from: ItemSlot::of::<6>(),
                to: ItemSlot::of::<0>(),
            },
        );
        let mut swap = None;
        {
            let mut seat = session.seated().unwrap();
            let seen = seat.latest();
            seat.issue(explicit_swap.clone(), seen, |outgoing| {
                swap = Some(outgoing.clone());
                Ok::<_, ()>(())
            })
            .unwrap();
        }
        let swap = swap.unwrap();
        assert_eq!(swap.order, RecordedOrder::from(explicit_swap));
        assert_eq!(session.own_hero().unwrap().items[0], None);
        assert_eq!(session.own_hero().unwrap().town_portal, Some(tp));

        hero.items.swap(6, 0);
        hero.items[0]
            .as_mut()
            .unwrap()
            .set_mute_left(dotaoss_proto::Ticks::new(1));
        hero.town_portal
            .as_mut()
            .unwrap()
            .set_cooldown_left(dotaoss_proto::Ticks::new(1));
        session
            .ingest_tick(
                crate::session::tests::side_record(crate::session::tests::view_at(
                    sent.seen.index() + 1,
                    vec![hero],
                )),
                &mut (),
            )
            .unwrap();
        let body = session.own_hero().unwrap();
        assert_eq!(
            item_readiness(
                body,
                ItemSlot::TOWN_PORTAL,
                body.town_portal.as_ref().unwrap()
            ),
            Verdict::Illegal(RejectReason::OnCooldown)
        );
        assert_eq!(
            item_readiness(body, ItemSlot::of::<0>(), body.items[0].as_ref().unwrap()),
            Verdict::Illegal(RejectReason::NotReady)
        );
    }

    fn walk(to: i32) -> IssuedOrder {
        IssuedOrder::hero(Order::Move {
            target: NavTarget::Pos(Vec2::from_ints(to, to)),
        })
    }

    #[test]
    fn a_refused_queued_order_leaves_the_standing_move_to_be_given_again() {
        let mut ledger = OrderLedger::default();
        ledger.record(1, walk(100), false).unwrap();
        ledger.record(2, walk(200).queued(), false).unwrap();
        assert!(
            ledger.standing_orders().is_empty() && !ledger.repeats(walk(100)),
            "the server's queue holds more than the ledger knows"
        );
        assert!(ledger.reject(2));
        assert_eq!(ledger.standing_orders(), [walk(100)]);
        assert!(ledger.repeats(walk(100)));
    }

    #[test]
    fn a_body_stays_queued_until_every_queued_order_is_refused() {
        let mut ledger = OrderLedger::default();
        ledger.record(1, walk(100), false).unwrap();
        ledger.record(2, walk(200).queued(), false).unwrap();
        ledger.record(3, walk(300).queued(), false).unwrap();
        assert!(ledger.reject(2));
        assert!(ledger.standing_orders().is_empty());
        assert!(ledger.reject(3));
        assert_eq!(ledger.standing_orders(), [walk(100)]);
        assert!(!ledger.reject(3), "an answer counts once");
    }

    #[test]
    fn a_refused_order_that_replaced_the_queue_gives_it_back_with_the_standing_move() {
        let mut ledger = OrderLedger::default();
        ledger.record(1, walk(100), false).unwrap();
        ledger.record(2, walk(200).queued(), false).unwrap();
        ledger.record(3, walk(300), false).unwrap();
        assert_eq!(ledger.standing_orders(), [walk(300)]);
        assert!(ledger.reject(3));
        assert!(
            ledger.standing_orders().is_empty(),
            "the queue the refused order never cleared stands behind the first move"
        );
        assert!(ledger.reject(2));
        assert_eq!(ledger.standing_orders(), [walk(100)]);
    }

    #[test]
    fn a_queued_order_refused_after_a_later_order_replaced_the_queue_is_not_given_back() {
        let mut ledger = OrderLedger::default();
        ledger.record(1, walk(100), false).unwrap();
        ledger.record(2, walk(200).queued(), false).unwrap();
        ledger.record(3, walk(300), false).unwrap();
        assert!(ledger.reject(2));
        assert!(ledger.reject(3));
        assert_eq!(ledger.standing_orders(), [walk(100)]);
    }

    #[test]
    fn more_queued_orders_than_the_server_holds_leave_the_body_queued_for_good() {
        let mut ledger = OrderLedger::default();
        ledger.record(1, walk(100), false).unwrap();
        let last = 1 + dotaoss_core::rules::MAX_QUEUED_ORDERS as u32 + 1;
        for seq in 2..=last {
            ledger.record(seq, walk(200).queued(), false).unwrap();
        }
        // The oldest was dropped for room: it is still in the server's queue, first in line.
        for seq in 3..=last {
            assert!(ledger.reject(seq));
        }
        assert!(!ledger.reject(2), "its answer has nothing to undo");
        assert!(ledger.standing_orders().is_empty());
        ledger.record(last + 1, walk(300), false).unwrap();
        assert_eq!(
            ledger.standing_orders(),
            [walk(300)],
            "an unqueued order empties the queue"
        );
    }

    #[test]
    fn body_alive_and_ends_body_follow_facts_controls() {
        use crate::session::tests::{side_record, test_match_info, unit_row, view_at};
        use crate::{MatchStatic, SessionOptions};
        use dotaoss_proto::{AbilityId, AbilitySlot, AbilityView, UnitKind};

        let statics = MatchStatic::new(&test_match_info()).unwrap();
        let mut seat =
            ClientSession::seat(statics, SlotId::of::<0>(), None, SessionOptions::default())
                .unwrap();
        let hero = unit_row(1, UnitKind::Hero, 600);
        let mut withheld = unit_row(2, UnitKind::Summon, 300);
        withheld.owner = Some(SlotId::of::<0>());
        withheld.set_controllable_by(Some(0));
        let mut shared = unit_row(3, UnitKind::Summon, 300);
        shared.owner = None;
        shared.set_controllable_by(Some(1));
        shared.abilities = vec![AbilityView {
            id: AbilityId::ROT,
            level: Some(1),
            max_level: 4,
            aim: dotaoss_proto::Aim::Own,
            passive: false,
            on: false,
            own: Some(dotaoss_proto::OwnAbilityView {
                enabled: true,
                ..dotaoss_proto::OwnAbilityView::default()
            }),
        }];
        let withheld_id = withheld.id;
        let shared_id = shared.id;
        seat.ingest_tick(
            side_record(view_at(1, vec![hero, withheld, shared])),
            &mut (),
        )
        .unwrap();

        assert!(
            !body_alive(&seat, Some(withheld_id)),
            "owned uncontrollable summon must not count as a controllable live body"
        );
        assert!(
            body_alive(&seat, Some(shared_id)),
            "shared-control summon must count as a controllable live body"
        );
        assert!(
            !ends_body(
                &seat,
                IssuedOrder::unit(
                    Some(shared_id),
                    Order::Cast {
                        slot: AbilitySlot::of::<0>(),
                        target: Target::None,
                    },
                )
            ),
            "ends_body must resolve a shared-control unit via Facts::controls"
        );
    }
}
