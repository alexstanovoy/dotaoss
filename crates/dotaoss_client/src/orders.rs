//! The orders a client gives: what it asked for, what went out on the wire,
//! and what stands after the server's answers.

use dotaoss_proto::{EntityId, ItemSlot, Order, Target, UnitView};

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

/// An order paired with the wire unit selector.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct IssuedOrder {
    /// `None` selects the own hero; `Some` names another unit the seat drives (its courier, a
    /// summon, an illusion or a dominated creep).
    pub unit: Option<EntityId>,
    pub order: Order,
    /// Whether it waits its turn in the unit's queue (Dota's Shift).
    pub queue: bool,
}

impl IssuedOrder {
    /// An order for the seat's own hero.
    pub const fn hero(order: Order) -> IssuedOrder {
        IssuedOrder {
            unit: None,
            order,
            queue: false,
        }
    }

    /// An order for the seat's courier, the unit `id`.
    pub const fn courier(id: EntityId, order: Order) -> IssuedOrder {
        IssuedOrder {
            unit: Some(id),
            order,
            queue: false,
        }
    }

    /// The same order, queued behind what the unit does and has queued.
    pub const fn queued(self) -> IssuedOrder {
        IssuedOrder {
            queue: true,
            ..self
        }
    }

    /// Whether it goes into its unit's queue: given queued, and of the
    /// orders that queue.
    pub const fn waits(&self) -> bool {
        self.queue && dotaoss_core::order_queues(self.order)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
        IssuedOrder {
            unit: self.normalize(issued.unit),
            ..issued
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
            if let Some(standing) = &mut moved.current {
                standing.issued.unit = None;
            }
            if let Some(rb) = &mut moved.rollback
                && let Some(prev) = &mut rb.previous
            {
                prev.issued.unit = None;
            }
            *self.body_mut(None) = moved;
        }
    }

    /// Whether the order repeats the standing one of its body exactly. Only
    /// moves (also in a direction) and attacks stand; anything else is a one-shot.
    pub fn repeats(&self, issued: IssuedOrder) -> bool {
        let issued = self.normalized_order(issued);
        let body = self.body(issued.unit);
        is_standing(issued.order)
            && !issued.queue
            && !body.queued.any()
            && body
                .current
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
        if issued.waits() {
            self.body_mut(issued.unit).queued.push(seq);
        } else if is_standing(issued.order) {
            self.body_mut(issued.unit).transition(
                seq,
                Some(SentBodyOrder {
                    sequence: seq,
                    issued,
                }),
            );
        } else if ends_body {
            self.body_mut(issued.unit).transition(seq, None);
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
            .map(|standing| (standing.sequence, standing.issued))
    }

    /// The orders standing for the hero first, then each explicit unit, omitting
    /// any body with orders queued behind its standing order.
    pub fn standing_orders(&self) -> Vec<IssuedOrder> {
        let hero = self
            .bodies
            .iter()
            .filter(|(key, body)| key.is_none() && !body.queued.any())
            .filter_map(|(_, body)| body.current.map(|standing| standing.issued));
        let rest = self
            .bodies
            .iter()
            .filter(|(key, body)| key.is_some() && !body.queued.any())
            .filter_map(|(_, body)| body.current.map(|standing| standing.issued));
        hero.chain(rest).collect()
    }

    /// The last sequence recorded, standing or not.
    pub const fn last_seq(&self) -> Option<u32> {
        self.last_seq
    }

    /// The ledger as the session's view now holds it: the orders of a dead
    /// or lost body dropped, those at a unit no longer in sight turned to
    /// the place it was last seen.
    pub fn reconciled(&self, session: &ClientSession) -> OrderLedger {
        let mut bodies = self.bodies.clone();
        for (_, body) in &mut bodies {
            body.current = reconcile_standing(body.current, session);
            if let Some(rollback) = &mut body.rollback {
                rollback.previous = reconcile_standing(rollback.previous, session);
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
            previous: self.current,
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

fn reconcile_standing(
    standing: Option<SentBodyOrder>,
    session: &ClientSession,
) -> Option<SentBodyOrder> {
    let mut standing = standing?;
    assert!(is_standing(standing.issued.order));
    standing.issued = reconcile_directive(session, standing.issued)?;
    assert!(is_standing(standing.issued.order));
    Some(standing)
}

/// A standing order as the session's view now holds it: dropped when its
/// body is dead, and when it follows or attacks a unit no longer in sight
/// turned to the place the unit was last seen there, or dropped if that is
/// not known to be its latest place.
pub fn reconcile_directive(
    session: &ClientSession,
    mut issued: IssuedOrder,
) -> Option<IssuedOrder> {
    if !body_alive(session, issued.unit) {
        return None;
    }
    let (Order::Attack { target: aim } | Order::Move { target: aim }) = &mut issued.order else {
        return Some(issued);
    };
    let Target::Unit(target) = *aim else {
        return Some(issued);
    };
    // A truncated view cannot prove a visibility loss: the session owns the
    // complete validated snapshot, sorted by full-generation handle.
    let current = session.current()?;
    if current.unit(target).is_some_and(unit_alive)
        || current
            .loot
            .binary_search_by_key(&target, |loot| loot.id)
            .is_ok()
        || current
            .runes
            .binary_search_by_key(&target, |rune| rune.id)
            .is_ok()
    {
        return Some(issued);
    }
    if current.unit(target).is_some() {
        return None;
    }
    let previous = session.previous()?;
    // Gaps and same-tick deaths can hide a newer server last-seen position.
    if previous.viewer != current.viewer
        || previous.tick.checked_add(1) != Some(current.tick)
        || session.died_since(target, previous.tick)
    {
        return None;
    }
    let observed = previous.unit(target)?;
    *aim = Target::Pos(observed.pos);
    Some(issued)
}

/// Whether the own body an order's selector names stands.
pub fn body_alive(session: &ClientSession, unit: Option<EntityId>) -> bool {
    match unit {
        None => session.own_hero().is_some_and(unit_alive),
        Some(id) => session
            .current()
            .and_then(|view| view.unit(id))
            .is_some_and(|body| {
                session
                    .slot()
                    .is_some_and(|slot| body.team == session.team() && body.owner == Some(slot))
                    && unit_alive(body)
            }),
    }
}

fn unit_alive(unit: &UnitView) -> bool {
    unit.hp > 0
}

const fn is_standing(order: Order) -> bool {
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
    let body = match issued.unit {
        None => session.own_hero(),
        Some(id) => session
            .current()
            .and_then(|view| view.unit(id))
            .filter(|body| {
                session
                    .slot()
                    .is_some_and(|slot| body.team == session.team() && body.owner == Some(slot))
            }),
    };
    let (ability, item) = match (issued.order, body) {
        (Order::Cast { slot, .. }, Some(unit)) => {
            (unit.abilities.get(usize::from(slot.0)).map(|a| a.id), None)
        }
        (Order::Use { slot, .. }, Some(unit)) => {
            let item = if slot == ItemSlot::NEUTRAL {
                unit.neutral.map(|eq| eq.artifact)
            } else {
                item_in(unit, slot).map(|i| i.id)
            };
            (None, item)
        }
        _ => (None, None),
    };
    dotaoss_core::ends_standing_order(issued.order, ability, item)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dotaoss_proto::Vec2;

    #[test]
    fn multi_unit_orders_never_clobber_courier_or_each_other() {
        let courier = EntityId {
            idx: 2,
            generation: 1,
        };
        let summon = EntityId {
            idx: 3,
            generation: 1,
        };
        let clone = EntityId {
            idx: 4,
            generation: 1,
        };

        let hero_move = IssuedOrder::hero(Order::Move {
            target: Target::Pos(Vec2::from_ints(100, 100)),
        });
        let courier_move = IssuedOrder::courier(
            courier,
            Order::Move {
                target: Target::Pos(Vec2::from_ints(200, 200)),
            },
        );
        let summon_atk = IssuedOrder {
            unit: Some(summon),
            order: Order::Attack {
                target: Target::Pos(Vec2::from_ints(300, 300)),
            },
            queue: false,
        };
        let clone_atk = IssuedOrder {
            unit: Some(clone),
            order: Order::Attack {
                target: Target::Pos(Vec2::from_ints(400, 400)),
            },
            queue: false,
        };

        let mut ledger = OrderLedger::default();
        ledger.record(1, hero_move, false).unwrap();
        ledger.record(2, courier_move, false).unwrap();
        ledger.record(3, summon_atk, false).unwrap();
        ledger.record(4, clone_atk, false).unwrap();

        assert_eq!(ledger.standing(None), Some((1, hero_move)));
        assert_eq!(
            ledger.standing(Some(courier)),
            Some((2, courier_move)),
            "summon and clone orders must never clobber courier standing order"
        );
        assert_eq!(ledger.standing(Some(summon)), Some((3, summon_atk)));
        assert_eq!(ledger.standing(Some(clone)), Some((4, clone_atk)));

        assert!(ledger.repeats(courier_move));
        assert!(ledger.repeats(summon_atk));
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
            dotaoss_proto::SlotId(0),
            None,
            crate::SessionOptions::default(),
        )
        .unwrap();
        let mut hero = crate::session::tests::unit_row(1, dotaoss_proto::UnitKind::Hero, 600);
        let tp = dotaoss_proto::ItemView {
            alternate_action: None,
            id: dotaoss_proto::ItemId::TOWN_PORTAL_SCROLL,
            charges: Some(1),
            cooldown_left: 0,
            mute_left: 0,
            mode: None,
            mana_cost: 75,
            range: 0,
            aim: Some(dotaoss_proto::Aim::Building),
            owner: dotaoss_proto::SlotId(0),
            selling: Some(false),
            dispenser: None,
            locked: Some(false),
            disassembly: None,
            rune: None,
            expires_in: None,
            level: 1,
            sell_price: None,
        };
        hero.town_portal = Some(tp);
        let blink = dotaoss_proto::ItemView {
            id: dotaoss_proto::ItemId::BLINK_DAGGER,
            charges: None,
            aim: Some(dotaoss_proto::Aim::Point),
            mana_cost: 0,
            ..tp
        };
        hero.items = vec![None, None, None, None, None, None, Some(blink)];
        hero.neutral = Some(dotaoss_proto::NeutralEquipmentView {
            artifact: dotaoss_proto::ItemId::BLINK_DAGGER,
            enchantment: None,
            cooldown_left: 0,
            mana_cost: Some(0),
            active: false,
        });
        let view = crate::session::tests::view_at(10, vec![hero.clone()]);
        session.ingest_snapshot(view, &mut ()).unwrap();

        let explicit_tp = IssuedOrder {
            unit: Some(hero.id),
            order: Order::Use {
                slot: ItemSlot::TOWN_PORTAL,
                target: Target::None,
            },
            queue: false,
        };
        let mut sent = None;
        {
            let mut seat = session.seated().unwrap();
            let seen = seat.latest();
            seat.issue(explicit_tp, seen, |outgoing| {
                sent = Some(*outgoing);
                Ok::<_, ()>(())
            })
            .unwrap();
        }
        let sent = sent.unwrap();
        assert_eq!(sent.unit, Some(hero.id));
        assert_eq!(sent.order, explicit_tp.order);
        assert_eq!(
            ends_body(&session, explicit_tp),
            ends_body(&session, IssuedOrder::hero(explicit_tp.order))
        );

        let explicit_neutral = IssuedOrder {
            unit: Some(hero.id),
            order: Order::Use {
                slot: ItemSlot::NEUTRAL,
                target: Target::Pos(Vec2::from_ints(500, 500)),
            },
            queue: false,
        };
        assert_eq!(
            ends_body(&session, explicit_neutral),
            ends_body(
                &session,
                IssuedOrder {
                    unit: None,
                    ..explicit_neutral
                }
            ),
            "explicit own hero id must resolve neutral item in ends_body"
        );

        let explicit_swap = IssuedOrder {
            unit: Some(hero.id),
            order: Order::Swap {
                from: ItemSlot(6),
                to: ItemSlot(0),
            },
            queue: false,
        };
        let mut swap = None;
        {
            let mut seat = session.seated().unwrap();
            let seen = seat.latest();
            seat.issue(explicit_swap, seen, |outgoing| {
                swap = Some(*outgoing);
                Ok::<_, ()>(())
            })
            .unwrap();
        }
        let swap = swap.unwrap();
        assert_eq!(swap.unit, Some(hero.id));
        assert_eq!(session.own_hero().unwrap().items[0], None);
        assert_eq!(session.own_hero().unwrap().town_portal, Some(tp));

        session.ingest_events(sent.seen, &[], &mut ()).unwrap();
        hero.items.swap(6, 0);
        hero.items[0].as_mut().unwrap().mute_left = 1;
        hero.town_portal.as_mut().unwrap().cooldown_left = 1;
        session
            .ingest_snapshot(
                crate::session::tests::view_at(sent.seen + 1, vec![hero]),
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
            item_readiness(body, ItemSlot(0), body.items[0].as_ref().unwrap()),
            Verdict::Illegal(RejectReason::NotReady)
        );
    }

    fn walk(to: i32) -> IssuedOrder {
        IssuedOrder::hero(Order::Move {
            target: Target::Pos(Vec2::from_ints(to, to)),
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
}
