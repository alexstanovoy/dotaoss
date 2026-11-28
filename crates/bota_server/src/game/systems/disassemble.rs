//! Taking a build apart and locking items against combining: the orders
//! [`Order::Disassemble`](bota_proto::Order::Disassemble) and
//! [`Order::SetCombineLock`](bota_proto::Order::SetCombineLock), by the rules
//! `bota_core::disassembly` lays out. A hero that lies dead gives them too,
//! for what it carried and for the stash.

use bota_core::{fountain_pos, item_def};
use bota_proto::{ItemId, RejectReason, SlotId};

use crate::game::{Entity, ItemStack, Seat, World, in_stash};

impl World {
    fn owned_recipe_stack(
        &self,
        unit: Entity,
        seat: &Seat,
        at: usize,
    ) -> Result<ItemStack, RejectReason> {
        if at == bota_proto::NEUTRAL_SLOT {
            return Err(RejectReason::ItemRestricted);
        }
        let stack = self.stack_at(unit, seat, at);
        bota_core::owned_item(
            at,
            self.copied_inventory(unit),
            stack.map(Into::into),
            seat.slot,
        )?;
        stack.ok_or(RejectReason::EmptySlot)
    }

    /// Why a seat may not take apart what one of its slots holds, or nothing
    /// when it may. The stash wants the unit in reach of it, as swapping
    /// does; a hero that lies dead is in reach of no shop and needs none.
    pub(crate) fn disassembly_refusal(
        &self,
        unit: Entity,
        seat: &Seat,
        at: usize,
    ) -> Result<(), RejectReason> {
        let stack = self.owned_recipe_stack(unit, seat, at)?;
        let eligible =
            bota_core::disassembly(stack.id, stack.disassemble_until.saturating_sub(self.tick))
                .is_some();
        bota_core::disassembly_refusal(in_stash(at), seat.dead(), self.at_shop(unit), eligible)
    }

    /// Why a seat may not lock what one of its slots holds, or nothing when
    /// it may.
    pub(crate) fn lock_refusal(
        &self,
        unit: Entity,
        seat: &Seat,
        at: usize,
    ) -> Result<(), RejectReason> {
        bota_core::lock_refusal(self.owned_recipe_stack(unit, seat, at)?.id)
    }

    /// Takes the build in a slot apart into its parts, every one locked. The
    /// first goes where the build was, the rest into the bag's free room, and
    /// what has none on the ground where the unit stands (the fountain for a
    /// hero that lies dead).
    pub fn disassemble_item(&mut self, slot: SlotId, unit: Entity, at: usize) -> bool {
        let Some(seat) = self.seats.iter().position(|s| s.slot == slot) else {
            return false;
        };
        if self
            .disassembly_refusal(unit, &self.seats[seat], at)
            .is_err()
        {
            return false;
        }
        self.track_backpack(unit);
        let Some(mut built) = self.stack_at(unit, &self.seats[seat], at) else {
            return false;
        };
        if let Some(passive) = item_def(built.id).and_then(|def| def.attack_break) {
            let rate = self
                .stats
                .get(unit)
                .map_or(bota_core::rules::NOMINAL_BP, |stats| stats.cooldown_rate_bp);
            built.passive_wait = built
                .passive_wait
                .max(bota_core::cooldown_after(passive.ticks, rate));
        }
        let mut parts = self.parts_of_build(&built).into_iter();
        let (Some(first), Some((bag, local))) =
            (parts.next(), self.container_for_slot(unit, seat, at))
        else {
            return false;
        };
        let Some(held) = bag.slot_mut(local) else {
            return false;
        };
        *held = Some(first);
        let mut left = Vec::new();
        for part in parts {
            if !bag.receive(part) {
                left.push(part);
            }
        }
        let spot = match self.pos(unit) {
            Some(spot) => spot,
            None => fountain_pos(self.map, self.seats[seat].team),
        };
        for part in left {
            self.lay_loot(part, spot);
        }
        true
    }

    /// What a build comes apart into: a stack for every part of the recipe it
    /// was built by, locked and retaining the build's waits. Stored charges
    /// go back to eligible parts up to their respective capacities.
    fn parts_of_build(&self, built: &ItemStack) -> Vec<ItemStack> {
        let mut gathered = item_def(built.id)
            .filter(|def| def.cast_charges > 0 || def.death_charge.is_some())
            .map_or(0, |_| built.charges);
        bota_core::parts_of(built.id, built.mode)
            .iter()
            .filter_map(|part| item_def(*part))
            .map(|def| {
                let mut charges = def.charges;
                if def.cast_charges > 0 {
                    charges = gathered.min(def.cast_charges);
                    gathered -= charges;
                } else if def.death_charge.is_some() {
                    charges = std::mem::take(&mut gathered);
                }
                self.part_stack(def.id, def.mode, charges, built)
            })
            .collect()
    }

    /// One part of a build taken apart.
    fn part_stack(
        &self,
        id: ItemId,
        mode: Option<bota_proto::Attribute>,
        charges: u8,
        built: &ItemStack,
    ) -> ItemStack {
        ItemStack {
            passive_wait: built.passive_wait,
            cooldown: built.cooldown,
            mute: built.mute,
            touched: built.touched,
            mode,
            locked: true,
            life: 0,
            backpack: built.backpack,
            ..ItemStack::granted(id, built.owner, built.bought_tick, charges)
        }
    }

    /// Locks what a slot holds against combining, or unlocks it.
    pub fn set_combine_lock(
        &mut self,
        slot: SlotId,
        unit: Entity,
        at: usize,
        locked: bool,
    ) -> bool {
        let Some(seat) = self.seats.iter().position(|s| s.slot == slot) else {
            return false;
        };
        if self.lock_refusal(unit, &self.seats[seat], at).is_err() {
            return false;
        }
        let Some(stack) = self.slot_mut(unit, seat, at) else {
            return false;
        };
        stack.locked = locked;
        true
    }
}
