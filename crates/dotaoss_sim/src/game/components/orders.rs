//! What an entity has been told to do, and what it has queued.

use std::collections::VecDeque;

use dotaoss_core::rules::MAX_QUEUED_ORDERS;
use dotaoss_proto::{Angle, EntityId, SlotId, Vec2};

use crate::engine::{Fnv, Specimen, StateHash};
use crate::game::{Entity, PendingCast, ResolvedOrder};

/// The standing order an entity is following.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen)]
#[specimen(low = Idle, high = Attack)]
pub enum UnitOrder {
    /// Stand still. Takes on enemies that come near of its own accord.
    Idle,
    /// Stand still and take on nothing at all: what a stop order leaves
    /// behind.
    Stand,
    /// Stand still, attack what comes into range, never move.
    Hold,
    /// Walk to a position, ignoring enemies.
    Move {
        /// Destination.
        pos: Vec2,
    },
    /// Walk the straight line along an offset from where the order was
    /// taken, without a route, until another order replaces it
    /// (`Order::MoveDirection`).
    Direction {
        /// The offset whose bearing is walked: from the unit to the spot
        /// the order named, never zero.
        by: Vec2,
    },
    /// Walk to a position, taking on enemies met on the way.
    AttackMove {
        /// Destination.
        pos: Vec2,
    },
    /// Attack one entity, following it while it stays visible.
    Attack {
        /// The target.
        target: Entity,
        /// Where the target was last seen by this entity's side.
        last_seen: Vec2,
    },
    /// Walk after one entity, taking on nobody.
    Follow {
        /// The entity being followed.
        target: Entity,
        /// Where it was last seen by this entity's side.
        last_seen: Vec2,
    },
    /// Patrol back and forth between `from` and `to`, engaging enemies along the way.
    Patrol {
        from: Vec2,
        to: Vec2,
        returning: bool,
    },
}

/// A turn a body has not finished.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct Turn {
    pub heading: Angle,
    /// Where its last step left the body. One found facing anywhere else was set that way, and has
    /// no turn left to make.
    pub left_at: Angle,
}

/// The order in hand, a cast waiting on it, and how soon an enemy hero's
/// attack order may draw it again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct Orders {
    pub current: UnitOrder,
    /// For a hero: ticks before its attack order at an enemy hero may draw
    /// lane creeps again. For a tower: ticks before an enemy hero's attack
    /// order may draw it again. Zero when the next one does.
    pub cooldown: u32,
    /// For a tower: ticks before an attack order at an ally of the hero it
    /// shoots may take it off that hero again. Zero when the next one may.
    pub release_cooldown: u32,
    /// For a tower: a hero that just issued an ally-click de-aggro order, to
    /// be placed strictly behind all other valid targets on the next retarget.
    pub demoted: Option<Entity>,
    /// A cast ordered and not yet begun. Any order to the body takes it
    /// away.
    pub pending: Option<PendingCast>,
    /// How far off its aim, in brads, the caster of that cast may be and begin it, settled the
    /// first tick it stood within reach of what it was ordered to cast at ([`dotaoss_core::cast_tolerance`]);
    /// none until then.
    pub pending_tolerance: Option<u16>,
    /// How far off the aim of that cast its caster stood, in brads, before this tick turned it
    /// (the angle the cast's start is judged by); none when the body was not walked.
    pub pending_gap: Option<u16>,
    /// The heading its body is still coming round to. A stop does not end the turn, nor does a
    /// Blink Dagger that takes its user across the map in the middle of it: Dota's facing goes on
    /// at the turn rate until it is there or is given another heading.
    pub turning_to: Option<Turn>,
    /// The last of the immediate casts ordered this tick, which go off beside whatever the
    /// entity is doing. They are the first of the orders in `World::waiting`; one that a stun
    /// catches stays there. A neutral's own cast stands here alone.
    pub immediate: Option<PendingCast>,
}

/// One order waiting its turn in a unit's queue.
#[derive(Clone, Debug, PartialEq, Eq, Specimen)]
pub struct Queued {
    /// The order, in the simulation's handles and internal ability-book coordinates.
    pub order: ResolvedOrder,
    /// The number its seat gave it, to answer a refusal with when it comes
    /// up.
    pub seq: u32,
    /// The seat that gave the order when it differs from the unit's own seat
    /// (a player ordering a controlled hero). Absent when the unit's own seat
    /// gave it.
    pub giver: Option<SlotId>,
    pub layout_epoch: u32,
    /// True when re-queued internally from a stun-interrupted cast windup rather than a new
    /// player command, so a later re-check failure drops silently without a duplicate refusal.
    pub resumed: bool,
}

/// The orders a unit takes up one after another once it is done with the one
/// in hand: Dota's Shift-queue. Holds at most
/// [`MAX_QUEUED_ORDERS`](dotaoss_core::rules::MAX_QUEUED_ORDERS).
#[derive(Clone, Debug, Default, PartialEq, Eq, StateHash, Specimen)]
pub struct OrderQueue {
    /// The next to be taken up first.
    pub waiting: VecDeque<Queued>,
}

impl OrderQueue {
    /// Puts an order last, or answers `false` when the queue is full.
    pub fn push(&mut self, queued: Queued) -> bool {
        let room = !self.is_full();
        if room {
            self.waiting.push_back(queued);
        }
        room
    }

    /// Replaces the entire queue with a single order.
    pub fn replace_with(&mut self, queued: Queued) {
        self.waiting.clear();
        self.waiting.push_back(queued);
    }

    /// Takes the next order out.
    pub fn pop(&mut self) -> Option<Queued> {
        self.waiting.pop_front()
    }

    /// Whether another order would not fit.
    pub fn is_full(&self) -> bool {
        self.waiting.len() >= MAX_QUEUED_ORDERS
    }

    pub fn is_empty(&self) -> bool {
        self.waiting.is_empty()
    }

    /// The orders waiting, the next first.
    pub fn iter(&self) -> impl Iterator<Item = &Queued> {
        self.waiting.iter()
    }

    /// Drops every order that names `target`.
    pub fn drop_aimed_at(&mut self, target: EntityId) {
        self.waiting.retain(|queued| {
            let mut named = false;
            let mut order = queued.order;
            order.visit_ids(&mut |id| named |= *id == target);
            !named
        });
    }
}

impl StateHash for UnitOrder {
    fn state_hash(&self, fnv: &mut Fnv) {
        match self {
            UnitOrder::Idle => fnv.u8(0),
            UnitOrder::Stand => fnv.u8(1),
            UnitOrder::Hold => fnv.u8(2),
            UnitOrder::Move { pos } => {
                fnv.u8(3);
                pos.state_hash(fnv);
            }
            UnitOrder::Direction { by } => {
                fnv.u8(4);
                by.state_hash(fnv);
            }
            UnitOrder::AttackMove { pos } => {
                fnv.u8(5);
                pos.state_hash(fnv);
            }
            UnitOrder::Attack { target, last_seen } => {
                fnv.u8(6);
                target.state_hash(fnv);
                last_seen.state_hash(fnv);
            }
            UnitOrder::Follow { target, last_seen } => {
                fnv.u8(7);
                target.state_hash(fnv);
                last_seen.state_hash(fnv);
            }
            UnitOrder::Patrol {
                from,
                to,
                returning,
            } => {
                fnv.u8(8);
                from.state_hash(fnv);
                to.state_hash(fnv);
                returning.state_hash(fnv);
            }
        }
    }
}
/// Tag for hashing an explicit giver on a queued order.
pub const QUEUED_GIVER_HASH_TAG: u8 = 0xB9;

impl StateHash for Queued {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.order.state_hash(fnv);
        self.seq.state_hash(fnv);
        if let Some(giver) = self.giver {
            fnv.u8(QUEUED_GIVER_HASH_TAG);
            giver.state_hash(fnv);
        }
        if self.layout_epoch != 0 {
            fnv.u8(0x7d);
            self.layout_epoch.state_hash(fnv);
        }
        if self.resumed {
            fnv.u8(0x7e);
        }
    }
}
