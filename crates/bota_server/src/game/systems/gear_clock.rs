//! Item, ability, and modifier clocks outside transaction settlement.

use bota_core::{
    ItemDef, ItemShareability, ModifierKind, NeutralAbility, UseSpec, effect_def, item_def,
    item_wait_key, rules,
};
use bota_proto::{AbilityId, EffectId, Inflictor, ItemId, SlotId, UnitKind};

use crate::game::{Entity, Inventory, ItemStack, Modifier, World, in_inventory};

#[derive(Clone, Copy, PartialEq, Eq)]
enum CooldownContainer {
    HeroBag,
    CourierBag,
    Stash,
    Ground,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CooldownRate {
    Paused,
    Half,
    Full,
}

impl CooldownRate {
    const fn step(self, half: bool) -> u32 {
        match self {
            Self::Full => 1,
            Self::Half => half as u32,
            Self::Paused => 0,
        }
    }
}

/// Unified Dota 7.42a cooldown/charge tick rate across hero bags, couriers, stash, and ground.
fn cooldown_rate(
    container: CooldownContainer,
    slot: usize,
    holder: Option<SlotId>,
    muted: bool,
    stack: &ItemStack,
) -> CooldownRate {
    let def = item_def(stack.id);
    if def.is_some_and(|d| d.cooldown_in_inventory) {
        return if container == CooldownContainer::HeroBag && in_inventory(slot) {
            CooldownRate::Full
        } else {
            CooldownRate::Paused
        };
    }
    if stack.id == ItemId::TOWN_PORTAL_SCROLL {
        return CooldownRate::Full;
    }
    match container {
        CooldownContainer::HeroBag if in_inventory(slot) || slot == rules::TOWN_PORTAL_SLOT => {
            if muted {
                CooldownRate::Half
            } else {
                CooldownRate::Full
            }
        }
        CooldownContainer::CourierBag if in_inventory(slot) => {
            let owned = stack.owner == SlotId(u8::MAX) || holder == Some(stack.owner);
            let shared =
                !muted && def.is_some_and(|d| d.shareability() == ItemShareability::FullyShareable);
            if owned || shared {
                CooldownRate::Full
            } else {
                CooldownRate::Half
            }
        }
        _ => CooldownRate::Half,
    }
}

fn tick_slot_charge(stack: &mut ItemStack, max_charges: u8, period: u32) -> bool {
    let period = period.clamp(1, u32::from(u16::MAX)) as u16;
    if stack.charges >= max_charges {
        stack.recharge_left = 0;
        return false;
    }
    if stack.recharge_left == 0 {
        stack.recharge_left = period;
    }
    stack.recharge_left -= 1;
    if stack.recharge_left == 0 {
        stack.charges = stack.charges.saturating_add(1).min(max_charges);
        if stack.charges < max_charges {
            stack.recharge_left = period;
        }
        return true;
    }
    false
}

fn extra_cooldown_tick(tick: u32, accel_pct: i32) -> u32 {
    let accel = u64::from(accel_pct.max(0) as u32);
    let now = u64::from(tick) * accel / 100;
    let prev = u64::from(tick.saturating_sub(1)) * accel / 100;
    now.saturating_sub(prev) as u32
}

fn tick_clocks_with_pause(clocks: &mut Vec<(ItemId, u32)>, paused: impl Fn(ItemId) -> bool) {
    clocks.retain_mut(|(key, left)| {
        if !paused(*key) {
            *left = left.saturating_sub(1);
        }
        *left > 0
    });
}

fn tick_charge_restore(stack: &mut ItemStack, def: &ItemDef, cd_rate: i32) {
    if def.max_charges > 0 && def.charge_restore_ticks > 0 {
        tick_slot_charge(
            stack,
            def.max_charges,
            bota_core::cooldown_after(def.charge_restore_ticks, cd_rate),
        );
    }
}

#[derive(Default)]
struct GearExpirations {
    items: Vec<(Entity, ItemStack)>,
    spells: Vec<(Entity, NeutralAbility, u8)>,
    consecrated_speed: Vec<(Entity, u8, u32)>,
}

impl World {
    fn pauses_item_clock(
        &self,
        bag: Option<&Inventory>,
        extra_bags: [Option<&Inventory>; 2],
        key: ItemId,
    ) -> bool {
        if !item_def(key).is_some_and(|d| d.cooldown_in_inventory) {
            return false;
        }
        let matches = |s: &ItemStack| item_wait_key(s.id) == key;
        if bag.is_some_and(|b| {
            b.slots
                .iter()
                .take(rules::INVENTORY_SLOTS)
                .flatten()
                .any(matches)
        }) {
            return false;
        }
        bag.is_some_and(|b| {
            b.slots
                .iter()
                .skip(rules::INVENTORY_SLOTS)
                .flatten()
                .any(matches)
        }) || extra_bags
            .into_iter()
            .flatten()
            .any(|b| b.slots.iter().flatten().any(matches))
    }

    /// Runs down ability and item cooldowns, inactivity, and timed modifiers,
    /// including the waits of dead heroes.
    pub fn tick_gear(&mut self) {
        let half = (self.tick & 1) == 0;
        for seat_idx in 0..self.seats.len() {
            let mut clocks = std::mem::take(&mut self.seats[seat_idx].item_clocks);
            let seat = &self.seats[seat_idx];
            let hero_bag = seat.unit.and_then(|u| self.inventory.get(u));
            let courier_bag = seat.courier.and_then(|c| self.inventory.get(c));
            tick_clocks_with_pause(&mut clocks, |k| {
                self.pauses_item_clock(hero_bag, [Some(&seat.stash), courier_bag], k)
            });
            let cd_rate = seat
                .unit
                .and_then(|u| self.stats.get(u))
                .map_or(rules::NOMINAL_BP, |s| s.cooldown_rate_bp);
            let seat = &mut self.seats[seat_idx];
            seat.item_clocks = clocks;
            for (slot, stack) in seat
                .stash
                .slots
                .iter_mut()
                .enumerate()
                .filter_map(|(i, s)| Some((i, s.as_mut()?)))
            {
                let step = cooldown_rate(
                    CooldownContainer::Stash,
                    slot,
                    Some(seat.slot),
                    false,
                    stack,
                )
                .step(half);
                if step > 0 {
                    stack.cooldown = stack.cooldown.saturating_sub(step);
                    if let Some(def) = item_def(stack.id) {
                        tick_charge_restore(stack, def, cd_rate);
                    }
                }
            }
            seat.stash.lapse();
        }
        let mut expired = GearExpirations::default();
        let entities = self.take_entity_snapshot();
        self.lapse_loot(&entities, half);
        for entity in entities.iter().copied() {
            if !self.entities.contains(entity) {
                continue;
            }
            if let Some(mut clocks) = self.body_item_clocks.remove(entity) {
                let bag = self.inventory.get(entity);
                tick_clocks_with_pause(&mut clocks.0, |k| {
                    self.pauses_item_clock(bag, [None, None], k)
                });
                if !clocks.0.is_empty() {
                    self.body_item_clocks.insert(entity, clocks);
                }
            }
            self.tick_expiring_item_intervals(entity);
            if self.time_dilation_allows_cd_tick(entity)
                && let Some(book) = self.abilities.get_mut_untracked(entity)
            {
                let mut range_changed = false;
                for slot in &mut book.slots {
                    range_changed |= slot.id == AbilityId::CHILLING_TOUCH
                        && slot.auto_cast
                        && slot.level > 0
                        && slot.cooldown == 1;
                    slot.cooldown = slot.cooldown.saturating_sub(1);
                }
                if range_changed {
                    self.abilities.mark_changed(entity);
                }
            }
            self.tick_bag_clocks(entity, &entities, half, &mut expired);
            self.tick_modifier_clocks(entity, &mut expired);
        }
        self.recycle_entity_snapshot(entities);
        for (entity, move_pct, duration_ticks) in expired.consecrated_speed {
            self.put_modifier(
                entity,
                Modifier::new(
                    ModifierKind::ConsecratedSpeed { move_pct },
                    Some(entity),
                    Some(Inflictor::Item(ItemId::CONSECRATED_WRAPS)),
                    Some(duration_ticks),
                ),
            );
        }
        for (entity, ability, level) in expired.spells {
            self.finish_delayed_spell(entity, ability, level);
        }
        for (entity, stack) in expired.items {
            self.recover_expired_item(entity, stack.id);
        }
        self.tick_teleports();
    }

    fn tick_bag_clocks(
        &mut self,
        entity: Entity,
        entities: &[Entity],
        half: bool,
        expired: &mut GearExpirations,
    ) {
        let Some(bag) = self.inventory.get(entity) else {
            return;
        };
        let at_shop = bag
            .slots
            .iter()
            .chain(&bag.town_portal)
            .flatten()
            .any(|stack| stack.mute > 0)
            && self.at_any_shop(entity);
        let hero_bag = self.has_hero_inventory(entity);
        let container = if hero_bag {
            CooldownContainer::HeroBag
        } else {
            CooldownContainer::CourierBag
        };
        let alive = self.alive(entity);
        let cd_rate = self
            .stats
            .get(entity)
            .map_or(rules::NOMINAL_BP, |s| s.cooldown_rate_bp);
        let (holder, holder_team) = (
            self.owner.get(entity).copied(),
            self.team.get(entity).copied(),
        );
        let in_water = self.pos(entity).is_some_and(|pos| self.in_water(pos));
        let enemy_close = self.near_cooldown_acceleration_enemy(entity, entities);
        let seats = &self.seats;
        let Some(bag) = self.inventory.get_mut_untracked(entity) else {
            return;
        };
        let (mut stats_changed, tp_slot) = (false, bag.slots.len());
        for (slot, held) in bag.slots.iter_mut().chain(&mut bag.town_portal).enumerate() {
            let Some(stack) = held else { continue };
            let cslot = if slot == tp_slot {
                rules::TOWN_PORTAL_SLOT
            } else {
                slot
            };
            let (charges, muted) = (stack.charges, stack.mute != 0);
            let foreign = super::gear::stack_muted_for(holder, holder_team, seats, stack);
            let def = item_def(stack.id);
            let step = cooldown_rate(container, cslot, holder, foreign, stack).step(half);
            if step > 0 {
                let extra = if hero_bag && enemy_close && in_inventory(cslot) && !muted && !foreign
                {
                    def.and_then(|d| d.proximity_cooldown)
                        .map_or(0, |p| extra_cooldown_tick(self.tick, p.accel_pct))
                } else {
                    0
                };
                stack.cooldown = stack.cooldown.saturating_sub(step + extra);
                if let Some(def) = def
                    && !foreign
                    && let Some((pct, ticks)) =
                        recharge_stack(stack, def, hero_bag && alive, cd_rate)
                    && in_inventory(cslot)
                    && !muted
                {
                    expired.consecrated_speed.push((entity, pct, ticks));
                }
            }
            stack.damage_mute = stack.damage_mute.saturating_sub(1);
            stack.mute = if at_shop {
                0
            } else {
                stack.mute.saturating_sub(1)
            };
            stats_changed |=
                charges != stack.charges || (muted && stack.mute == 0) || stack.passive_wait == 1;
        }
        if let Some(neutral) = bag.neutral.as_mut() {
            let water_extra = if neutral.artifact.id == super::item_runtime::neutral::MANA_DRAUGHT
                && neutral.artifact.cooldown > 0
                && in_water
                && let Some(def) = item_def(neutral.artifact.id)
            {
                extra_cooldown_tick(self.tick, def.value_int("water_acceleration"))
            } else {
                0
            };
            neutral.artifact.cooldown = neutral.artifact.cooldown.saturating_sub(1 + water_extra);
            neutral.artifact.damage_mute = neutral.artifact.damage_mute.saturating_sub(1);
            neutral.enchantment.damage_mute = neutral.enchantment.damage_mute.saturating_sub(1);
            neutral.enchantment.cooldown = neutral.enchantment.cooldown.saturating_sub(1);
        }
        let before = expired.items.len();
        bag.lapse_with(|stack| expired.items.push((entity, stack)));
        if stats_changed || expired.items.len() != before {
            self.inventory.mark_changed(entity);
        }
    }

    fn near_cooldown_acceleration_enemy(&self, entity: Entity, entities: &[Entity]) -> bool {
        let Some(((at, side), bag)) = self
            .pos(entity)
            .zip(self.team.get(entity))
            .zip(self.inventory.get(entity))
        else {
            return false;
        };
        let radius = bag
            .slots
            .iter()
            .take(rules::INVENTORY_SLOTS)
            .flatten()
            .filter(|s| s.cooldown > 0 && s.mute == 0 && !self.item_muted_for(entity, s))
            .find_map(|s| item_def(s.id)?.proximity_cooldown.map(|p| p.radius));
        radius.is_some_and(|radius| {
            let reach = rules::units(radius);
            entities.iter().copied().any(|other| {
                other != entity
                    && self.alive(other)
                    && self.kind.get(other) == Some(&UnitKind::Hero)
                    && self.team.get(other).is_some_and(|team| team != side)
                    && self.pos(other).is_some_and(|p| p.within(at, reach))
            })
        })
    }

    fn tick_modifier_clocks(&mut self, entity: Entity, expired: &mut GearExpirations) {
        let mut lapsed = false;
        let pause_dilation = self.time_dilation_paused(entity);
        let (mut stats_changed, mut has_expired) = (false, false);
        if let Some(on_it) = self.modifiers.get_mut_untracked(entity) {
            for held in &mut on_it.0 {
                if pause_dilation && held.kind.effect_id() == EffectId::TIME_DILATION_SLOW {
                    continue;
                }
                held.ticks_left = held.ticks_left.map(|left| left.saturating_sub(1));
                stats_changed |= held.ticks_left.is_some() && held.clock_affects_stats();
                if held.ticks_left == Some(0) {
                    if let ModifierKind::DelayedSpell { ability, level } = held.kind {
                        expired.spells.push((entity, ability, level));
                    }
                    lapsed |=
                        effect_def(held.kind.effect_id()).is_some_and(|def| def.ends_its_wearer);
                }
            }
            has_expired = on_it.0.iter().any(|held| held.ticks_left == Some(0));
        }
        if stats_changed || has_expired {
            self.modifiers.mark_changed(entity);
        }
        if has_expired {
            self.remove_modifiers_where(entity, crate::game::RemovalReason::Expired, |held| {
                held.ticks_left == Some(0)
            });
        }
        if lapsed {
            self.lapsed_lives.push(entity);
        }
    }

    /// Runs down the life and cooldowns of ground loot using the tick's shared entity snapshot.
    fn lapse_loot(&mut self, entities: &[Entity], half: bool) {
        for &entity in entities {
            let Some(loot) = self.loot.get_mut(entity) else {
                continue;
            };
            loot.0.passive_wait = loot.0.passive_wait.saturating_sub(1);
            loot.0.damage_mute = loot.0.damage_mute.saturating_sub(1);
            let step = cooldown_rate(CooldownContainer::Ground, 0, None, false, &loot.0).step(half);
            if step > 0 {
                loot.0.cooldown = loot.0.cooldown.saturating_sub(step);
            }
            if loot.0.life > 0 {
                loot.0.life -= 1;
                if loot.0.life == 0 {
                    self.loot.remove(entity);
                    self.despawn(entity);
                }
            }
        }
    }
}

fn recharge_stack(
    stack: &mut ItemStack,
    def: &ItemDef,
    hero_alive: bool,
    cd_rate: i32,
) -> Option<(u8, u32)> {
    if let UseSpec::HolyLocket(spec) = def.effect {
        if hero_alive && spec.recharge_ticks > 0 {
            tick_slot_charge(stack, def.cast_charges, spec.recharge_ticks);
        }
    } else if let Some(barrier) = def.charge_barrier {
        if hero_alive
            && barrier.recharge_ticks > 0
            && tick_slot_charge(stack, barrier.max_charges, barrier.recharge_ticks)
        {
            return Some((barrier.move_speed_pct, barrier.duration_ticks));
        }
    } else {
        tick_charge_restore(stack, def, cd_rate);
    }
    None
}
