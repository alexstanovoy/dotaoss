//! What an order names, found in the world: the body its seat drives, the unit its side sees, the slot of the book it means.

use dotaoss_core::control::Act;
use dotaoss_proto::{RejectReason, SlotId};

use super::token::ItemRef;
use crate::game::delay::AbilityOrderStamp;
use crate::game::{BookSlot, Command, Entity, ResolvedOrder, Seat, World, WorldOrder, wire_id};

impl World {
    /// Resolves the active body a seat's order drives, rejecting a missing or substituted hero
    /// with `HeroDead` and any unowned, scripted-illusion, or substituted named unit with
    /// `NotYourUnit`.
    pub fn resolve_order_body(
        &self,
        slot: SlotId,
        named: Option<dotaoss_proto::EntityId>,
    ) -> Result<Entity, RejectReason> {
        let seat = self.seat(slot).ok_or(RejectReason::HeroDead)?;
        let Some(named) = named else {
            return seat
                .unit
                .filter(|&unit| !self.specialist_substituted(unit))
                .ok_or(RejectReason::HeroDead);
        };
        let unit = self.of_wire(named).ok_or(RejectReason::NotYourUnit)?;
        (!self.is_scripted_illusion(unit)
            && !self.specialist_substituted(unit)
            && !self.is_player_uncontrollable(unit)
            && (self.owner_seat_of(unit) == Some(slot)
                || (self.cheats && self.demo_shared.contains(unit) && !seat.created)
                || self.controlled_seat(slot, named).is_some()))
        .then_some(unit)
        .ok_or(RejectReason::NotYourUnit)
    }

    /// The unit an order is for, if the seat drives it. Naming nobody means
    /// the seat's own hero.
    pub fn driven_by(
        &self,
        slot: SlotId,
        named: Option<dotaoss_proto::EntityId>,
    ) -> Option<Entity> {
        self.resolve_order_body(slot, named).ok()
    }

    /// Whether an order is for a seat's hero while it lies dead: naming
    /// nobody, or naming the hero itself.
    pub fn for_dead_hero(&self, slot: SlotId, named: Option<dotaoss_proto::EntityId>) -> bool {
        self.seat(slot).is_some_and(|seat| {
            seat.dead() && named.is_none_or(|named| seat.unit.map(wire_id) == Some(named))
        })
    }

    pub fn stamp_ability_order(
        &self,
        cmd: &Command,
        seen: Option<u32>,
    ) -> Result<Option<AbilityOrderStamp>, RejectReason> {
        let WorldOrder::Unit(unit_order) = &cmd.order else {
            return Ok(None);
        };
        let Some(hud_slot) = unit_order.ability_slot() else {
            return Ok(None);
        };
        let seat = self.acting_seat(cmd.slot, cmd.unit, &cmd.order);
        let Some(unit) = self.driven_by(seat, cmd.unit) else {
            return Ok(None);
        };
        let epoch = self.ability_order_epoch(unit, unit_order);
        if let (Some(book), Some(seen)) = (self.abilities.get(unit), seen) {
            let rebound = epoch != 0 && (seen < book.changed_layout_at() || seen > self.tick);
            // A bar laid out on the fly moves without an edit of the book: a
            // cast press on a button whose displayed spell changed since `seen`
            // would land on another spell, whereas non-cast slot orders (Learn,
            // ToggleAuto, ConsumeEdda) still target the slot's owning ability
            // unless that owning slot itself moved.
            let slot_changed_at = if matches!(unit_order, ResolvedOrder::Cast { .. }) {
                book.shown_slot_at(usize::from(hud_slot.index()))
            } else {
                book.shown_owner_slot_at(usize::from(hud_slot.index()))
            };
            let moved = seen < slot_changed_at;
            if rebound || moved {
                // The existing wire reason covers a slot whose old binding is gone.
                return Err(RejectReason::EmptySlot);
            }
        }
        Ok(Some(AbilityOrderStamp { unit, epoch }))
    }

    pub fn check_ability_stamp(
        &self,
        order: &WorldOrder,
        stamp: Option<AbilityOrderStamp>,
    ) -> Result<(), RejectReason> {
        if let Some(AbilityOrderStamp { unit, epoch }) = stamp {
            if !self.entities.contains(unit) {
                return Err(RejectReason::NotYourUnit);
            }
            self.check_ability_world_epoch(unit, order, epoch)?;
        }
        Ok(())
    }

    fn ability_order_unit(
        &self,
        slot: SlotId,
        named: Option<dotaoss_proto::EntityId>,
        order: &WorldOrder,
    ) -> Option<Entity> {
        let is_ability = match order {
            WorldOrder::Unit(order) => order.ability_slot().is_some(),
            WorldOrder::Cheat(cheat) => {
                matches!(cheat.as_ref(), dotaoss_proto::Cheat::LearnAbility { .. })
            }
            WorldOrder::Seat(_) => false,
        };
        if !is_ability {
            return None;
        }
        let seat = self.acting_seat(slot, named, order);
        let is_learn = matches!(order, WorldOrder::Unit(order) if order.act() == Act::Learn);
        if self.for_dead_hero(seat, named) && is_learn {
            self.seat(seat).and_then(|seat| seat.unit)
        } else {
            self.driven_by(seat, named)
        }
    }

    pub fn resolve_order_slots(
        &self,
        slot: SlotId,
        named: Option<dotaoss_proto::EntityId>,
        order: WorldOrder,
    ) -> Result<WorldOrder, RejectReason> {
        let Some(unit) = self.ability_order_unit(slot, named, &order) else {
            return Ok(order);
        };
        self.map_world_ability_order(unit, order, true)
            .ok_or(RejectReason::EmptySlot)
    }

    pub fn view_order_slots(
        &self,
        slot: SlotId,
        named: Option<dotaoss_proto::EntityId>,
        order: WorldOrder,
    ) -> Option<WorldOrder> {
        let unit = self.ability_order_unit(slot, named, &order)?;
        self.map_world_ability_order(unit, order, false)
    }

    /// The unit an order of a seat is for, in the simulation's handles, or
    /// nothing for an order that needs no body: on one tick, a later
    /// unqueued order replaces the earlier ones of the same key.
    pub fn order_key(
        &self,
        slot: SlotId,
        named: Option<dotaoss_proto::EntityId>,
        order: &WorldOrder,
    ) -> Option<dotaoss_proto::EntityId> {
        if matches!(
            order,
            WorldOrder::Seat(_) | WorldOrder::Unit(ResolvedOrder::CraftNeutral { .. })
        ) {
            return None;
        }
        self.driven_by(self.acting_seat(slot, named, order), named)
            .map(wire_id)
    }

    /// The entity a seat names on the wire, while its side's view shows it:
    /// whatever a side was shown it may name, and nothing else.
    pub fn seen_by(
        &self,
        seat: &Seat,
        named: dotaoss_proto::EntityId,
    ) -> Result<Entity, RejectReason> {
        let entity = self.of_wire(named).ok_or(RejectReason::UnknownTarget)?;
        if !self.shows_unit(seat.team, entity) {
            return Err(RejectReason::UnknownTarget);
        }
        Ok(entity)
    }

    /// The item a seat has in one of the slots of a unit's bag or of its stash.
    pub fn item_ref(&self, unit: Entity, seat: &Seat, at: usize) -> Result<ItemRef, RejectReason> {
        self.stack_at(unit, seat, at)
            .ok_or(RejectReason::EmptySlot)?;
        Ok(ItemRef {
            seat: self.place_of(seat)?,
            holder: unit,
            at,
        })
    }

    /// The place of a seat among those of the match.
    pub fn place_of(&self, seat: &Seat) -> Result<usize, RejectReason> {
        self.seats
            .iter()
            .position(|held| held.slot == seat.slot)
            .ok_or(RejectReason::HeroDead)
    }

    /// The ability a unit has in a slot.
    pub fn slot_ability(
        &self,
        unit: Entity,
        slot: BookSlot,
    ) -> Result<crate::game::AbilityState, RejectReason> {
        self.ability_state(unit, slot)
            .ok_or(RejectReason::EmptySlot)
    }
}
