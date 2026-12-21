//! Orders queued behind the one in hand, taken up one after another as
//! Dota's Shift-queue takes them.

use dotaoss_core::rules::MAX_QUEUED_ORDERS;

use crate::game::{
    ActionState, Entity, Errand, Event, Queued, RefusedOrder, UnitOrder, World, wire_id,
};

impl World {
    /// Whether a unit would take a queued order up at once: nothing queued,
    /// and done with the order in hand.
    pub fn free_to_take_up(&self, unit: Entity) -> bool {
        self.queue.get(unit).is_none_or(|queue| queue.is_empty()) && self.order_done(unit)
    }

    /// Whether a unit is done with the order in hand: no cast waiting, going
    /// off, channelled or in its backswing, no order owed it by a cast point, no item or courier errand under
    /// way, and an order that has nothing left to do. A hold, a walk in a direction, and an
    /// attack or a follow while the target stands, are never done.
    pub fn order_done(&self, unit: Entity) -> bool {
        let Some(orders) = self.orders.get(unit) else {
            return true;
        };
        if orders.pending.is_some()
            || orders.immediate.is_some()
            || self
                .waiting
                .get(unit)
                .is_some_and(|waiting| !waiting.is_empty())
        {
            return false;
        }
        let casting = matches!(
            self.action.get(unit).map(|action| action.state),
            Some(ActionState::CastAbility { .. } | ActionState::UseItem { .. })
        );
        if casting
            || self.handling.contains(unit)
            || self
                .errand
                .get(unit)
                .is_some_and(|errand| *errand != Errand::None)
        {
            return false;
        }
        match orders.current {
            UnitOrder::Idle | UnitOrder::Stand => true,
            UnitOrder::Move { pos } => self.walked_to(unit, pos),
            UnitOrder::AttackMove { pos } => {
                self.walked_to(unit, pos) && self.target_of(unit).is_none()
            }
            UnitOrder::Hold
            | UnitOrder::Direction { .. }
            | UnitOrder::Attack { .. }
            | UnitOrder::Follow { .. }
            | UnitOrder::Patrol { .. } => false,
        }
    }

    /// Whether a walker stands at the end of its walk to `pos`: on it, or as
    /// near as the ground lets it come.
    pub(super) fn walked_to(&self, unit: Entity, pos: dotaoss_proto::Vec2) -> bool {
        self.pos(unit) == Some(pos)
            || self
                .route
                .get(unit)
                .is_some_and(|route| route.done && route.goal == Some(pos))
    }

    /// Puts a queued order last in its unit's queue, or refuses it when the
    /// queue is full.
    pub(crate) fn enqueue(
        &mut self,
        unit: Entity,
        giver: dotaoss_proto::SlotId,
        slot: dotaoss_proto::SlotId,
        seq: u32,
        order: &crate::game::ResolvedOrder,
    ) {
        debug_assert!(order.queues());
        let queued = Queued {
            order: *order,
            seq,
            giver: (giver != slot).then_some(giver),
            layout_epoch: self.ability_order_epoch(unit, order),
        };
        let room = match self.queue.get_mut(unit) {
            Some(queue) => queue.push(queued),
            None => {
                let mut queue = crate::game::OrderQueue::default();
                let room = queue.push(queued);
                self.queue.insert(unit, queue);
                room
            }
        };
        if !room {
            self.refused.push(RefusedOrder {
                slot: giver,
                seq,
                reason: dotaoss_proto::RejectReason::QueueFull,
            });
        }
    }

    /// Replaces the unit's pending queue with this single order, leaving its current action intact.
    pub(crate) fn replace_queue(
        &mut self,
        unit: Entity,
        giver: dotaoss_proto::SlotId,
        slot: dotaoss_proto::SlotId,
        seq: u32,
        order: &crate::game::ResolvedOrder,
    ) {
        debug_assert!(order.queues());
        let queued = Queued {
            order: *order,
            seq,
            giver: (giver != slot).then_some(giver),
            layout_epoch: self.ability_order_epoch(unit, order),
        };
        match self.queue.get_mut(unit) {
            Some(queue) => queue.replace_with(queued),
            None => {
                let mut queue = crate::game::OrderQueue::default();
                queue.replace_with(queued);
                self.queue.insert(unit, queue);
            }
        }
    }

    /// Carries out an order a unit takes up from its queue or from behind a cast point,
    /// checked again first: one that no longer holds is refused, once, and not kept. Callers
    /// hold orders back while the unit's controls suspend them, so a stun or a fear that
    /// ends is what lets them through.
    pub(crate) fn take_up(
        &mut self,
        unit: Entity,
        slot: dotaoss_proto::SlotId,
        next: Queued,
        events: &mut Vec<Event>,
    ) {
        let giver = next.giver.unwrap_or(slot);
        let valid = self
            .check_ability_epoch(unit, &next.order, next.layout_epoch)
            .and_then(|()| {
                self.validate_resolved_unit_order(giver, Some(wire_id(unit)), &next.order)
            });
        match valid {
            Ok(()) => self.carry_out(slot, giver, unit, next.order, next.seq, events),
            Err(reason) => self.refused.push(RefusedOrder {
                slot: giver,
                seq: next.seq,
                reason,
            }),
        }
    }

    /// Every unit done with the order in hand takes up the next one it has
    /// queued, checked again first: one that no longer holds is refused and
    /// the one after it taken up, and one done at once lets the next follow
    /// on the same tick. A unit that is stunned, feared or taunted takes up
    /// none: its queue keeps until it is free.
    pub(crate) fn take_up_queues(&mut self, events: &mut Vec<Event>) {
        let entities = self.take_entity_snapshot();
        for unit in entities.iter().copied() {
            for _ in 0..=MAX_QUEUED_ORDERS {
                if self.queue.get(unit).is_none_or(|queue| queue.is_empty())
                    || !self.order_done(unit)
                    || self.action_control(unit).suspends_orders()
                {
                    break;
                }
                let Some(&slot) = self.owner.get(unit) else {
                    self.queue.remove(unit);
                    break;
                };
                let next = self
                    .queue
                    .get_mut(unit)
                    .and_then(|queue| queue.pop())
                    .expect("the queue was just seen to hold an order");
                self.take_up(unit, slot, next, events);
            }
        }
        self.recycle_entity_snapshot(entities);
    }

    /// Whether a unit has orders queued.
    pub fn has_queued(&self, unit: Entity) -> bool {
        self.queue.get(unit).is_some_and(|queue| !queue.is_empty())
    }
}
