//! Jumps of a unit's position: every instant in which a unit is put somewhere rather than walked
//! or carried there, told as [`dotaoss_proto::EventKind::PositionDiscontinuity`].
//!
//! The simulation writes a position in two ways and no third. A step of movement (a walk, a push,
//! a dash, a charge, however long its step) is [`Transform::step_to`]. Anything that sets a unit
//! down at once goes through [`World::place_unit`] (or, for a relocation that must find clear
//! ground first, `relocate_unit`), which names the cause. The jump is therefore told by the rule
//! that makes it, never found by measuring how far a unit moved. A test of the game's sources
//! refuses any other write of a position.
//!
//! A jump is told when the tick is over ([`World::flush_jumps`]), so that who sees the unit
//! where it stands is what the tick's sight says of it.

use dotaoss_core::visibility::jump_visibility;
use dotaoss_proto::{Inflictor, RelocationCause, Team, Vec2};

use crate::game::{Entity, Event, EventVisibility, World, wire_id};

/// A jump made and not yet told.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PendingJump {
    unit: Entity,
    from: Vec2,
    to: Vec2,
    cause: RelocationCause,
    inflictor: Option<Inflictor>,
    seen_before: EventVisibility,
}

impl World {
    /// Sets `unit` down at `to` at once, whatever stands between, and tells the jump with its
    /// `cause`. What it does besides (its walk, its orders, the bodies and the sight) is the
    /// caller's, as it was when the caller wrote the position itself.
    pub(crate) fn place_unit(&mut self, unit: Entity, to: Vec2, cause: RelocationCause) {
        let from = self.pos(unit);
        let seen_before = self.who_sees_actor_action(unit);
        if let Some(at) = self.transform.get_mut(unit) {
            at.set_down(to);
        }
        if let Some(from) = from {
            self.tell_jump(unit, from, seen_before, cause);
        }
    }

    /// Notes that `unit`, which stood at `from` and now stands elsewhere, was put there by `cause`.
    /// `seen_before` is who saw it stand at `from`, as [`World::who_sees_actor_action`] told
    /// before the move. Nothing but a unit is told of: no projectile, marker or zone.
    pub(crate) fn tell_jump(
        &mut self,
        unit: Entity,
        from: Vec2,
        seen_before: EventVisibility,
        cause: RelocationCause,
    ) {
        if self.stats.get(unit).is_none() {
            return;
        }
        let Some(to) = self.pos(unit).filter(|&to| to != from) else {
            return;
        };
        self.jump_pending.push(PendingJump {
            unit,
            from,
            to,
            cause,
            inflictor: self.acting,
            seen_before,
        });
    }

    /// Tells every jump of the tick to the sides that saw its ends, in the order they were made.
    pub(crate) fn flush_jumps(&mut self, events: &mut Vec<Event>) {
        let pending = std::mem::take(&mut self.jump_pending);
        for jump in &pending {
            if !self.entities.contains(jump.unit) {
                continue;
            }
            let seen_after = self.who_sees_actor_action(jump.unit);
            let side = self.team.get(jump.unit).copied();
            let [radiant, dire] = [Team::Radiant, Team::Dire].map(|team| {
                jump_visibility(
                    side == Some(team),
                    jump.seen_before.tells(team),
                    seen_after.tells(team),
                )
            });
            events.push(Event::Jump {
                entity: wire_id(jump.unit),
                from: jump.from,
                to: jump.to,
                cause: jump.cause,
                inflictor: jump.inflictor,
                visible_to: EventVisibility::of(radiant.deliver, dire.deliver),
                from_told_to: EventVisibility::of(radiant.from, dire.from),
                to_told_to: EventVisibility::of(radiant.to, dire.to),
            });
        }
        self.jump_pending = pending;
        self.jump_pending.clear();
    }

    /// Runs `act` as the ability or item `inflictor` takes effect, so that a jump it makes is told
    /// with what caused it.
    pub(crate) fn acting_as<R>(
        &mut self,
        inflictor: Inflictor,
        act: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let outer = self.acting.replace(inflictor);
        let result = act(self);
        self.acting = outer;
        result
    }
}
