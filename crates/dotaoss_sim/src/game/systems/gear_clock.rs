//! Item, ability, and modifier clocks outside transaction settlement.

use dotaoss_core::{
    ItemDef, ItemShareability, ModifierKind, NeutralAbility, UseSpec, effect_def, item_def,
    item_wait_key, rules,
};
use dotaoss_proto::{AbilityId, EffectId, Inflictor, ItemId, SlotId};

use crate::game::{Entity, Inventory, ItemStack, Modifier, RemovalReason, World, in_inventory};

/// Item mends whose duration counts the regeneration samples the target gets.
fn paid_by_regeneration(kind: ModifierKind) -> bool {
    matches!(
        kind,
        ModifierKind::Mending {
            effect: EffectId::MENDING
                | EffectId::POLLIWOG_CHARM_BUFF
                | EffectId::FORAGERS_HEALTH
                | EffectId::TANGO_HEAL
                | EffectId::BALMHOOK_PROTECTION,
            ..
        } | ModifierKind::Clarity { .. }
            | ModifierKind::BottleRegeneration { .. }
    )
}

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
            let owned = stack.owner == SlotId::UNOWNED || holder == Some(stack.owner);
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
    } else {
        stack.recharge_left = stack.recharge_left.min(period);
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

fn tick_item_clocks(clocks: &mut Vec<(ItemId, u32)>, steps: impl Fn(ItemId) -> u32) {
    clocks.retain_mut(|(key, left)| {
        *left = left.saturating_sub(steps(*key));
        *left > 0
    });
}

fn tick_charge_restore(stack: &mut ItemStack, def: &ItemDef, cd_rate: i32) {
    if def.max_charges > 0 && def.charge_restore_ticks > 0 {
        tick_slot_charge(
            stack,
            def.max_charges,
            dotaoss_core::cooldown_after(def.charge_restore_ticks, cd_rate),
        );
    }
}

struct ToggleUpkeep {
    held: Modifier,
    mana_per_second: dotaoss_proto::Fixed,
    can_remain: bool,
}

impl ToggleUpkeep {
    fn of(world: &World, entity: Entity, held: &Modifier) -> Option<Self> {
        use dotaoss_core::heroes::winter_wyvern::data::WINTER_WYVERN_ARCTIC_BURN_V;
        if held.ticks_left.is_some() {
            return None;
        }
        let (mana_per_second, available) = match (held.inflictor, held.kind.effect_id()) {
            (Some(Inflictor::Ability(AbilityId::ARCTIC_BURN)), EffectId::ARCTIC_BURN_FLIGHT) => (
                dotaoss_proto::Fixed::from_int(world.lv_int(
                    entity,
                    &WINTER_WYVERN_ARCTIC_BURN_V.mana_cost_scepter,
                    0,
                )),
                world.has_scepter(entity),
            ),
            (Some(Inflictor::Ability(ability)), EffectId::HARPY_TAKE_OFF)
                if let Some(NeutralAbility::TakeOff) = NeutralAbility::of(ability)
                    && let dotaoss_core::Spell::Cast {
                        act: dotaoss_core::Act::TakeOff { mana_per_sec, .. },
                        ..
                    } = *NeutralAbility::TakeOff.spell() =>
            {
                let max_mana = world
                    .stats
                    .get(entity)
                    .map_or(dotaoss_proto::Fixed::ZERO, |s| s.max_mana);
                (
                    max_mana.mul_ratio(mana_per_sec, 100),
                    world.carried_level(entity, ability) > 0,
                )
            }
            _ => return None,
        };
        Some(Self {
            held: *held,
            mana_per_second,
            can_remain: available && world.alive(entity),
        })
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
        let entities = self.take_entity_snapshot();
        for seat_idx in 0..self.seats.len() {
            let mut clocks = std::mem::take(&mut self.seats[seat_idx].item_clocks);
            let seat = &self.seats[seat_idx];
            let hero_bag = seat.unit.and_then(|u| self.inventory.get(u));
            let courier_bag = seat.courier.and_then(|c| self.inventory.get(c));
            tick_item_clocks(&mut clocks, |key| {
                if self.pauses_item_clock(hero_bag, [Some(&seat.stash), courier_bag], key) {
                    return 0;
                }
                1 + seat
                    .unit
                    .map_or(0, |hero| self.item_clock_extra_step(hero, key, &entities))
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
        self.lapse_loot(&entities, half);
        for entity in entities.iter().copied() {
            if !self.entities.contains(entity) {
                continue;
            }
            if let Some(mut clocks) = self.body_item_clocks.remove(entity) {
                let bag = self.inventory.get(entity);
                tick_item_clocks(&mut clocks.0, |key| {
                    if self.pauses_item_clock(bag, [None, None], key) {
                        return 0;
                    }
                    1 + self.item_clock_extra_step(entity, key, &entities)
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
            self.tick_toggle_upkeep(entity);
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
        let mut extras = [0; rules::INVENTORY_SLOTS];
        if hero_bag {
            for (index, stack) in self.active_item_stacks(entity) {
                if stack.cooldown > 0 {
                    extras[index] =
                        self.stack_clock_extra_step(entity, stack.id, self.tick, entities);
                }
            }
        }
        let neutral_extra = bag.neutral.as_ref().map_or(0, |neutral| {
            if neutral.artifact.cooldown == 0 {
                return 0;
            }
            self.stack_clock_extra_step(entity, neutral.artifact.id, self.tick, entities)
        });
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
                let extra = extras.get(cslot).copied().unwrap_or_default();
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
            stack.mute = if at_shop {
                0
            } else {
                stack.mute.saturating_sub(1)
            };
            stats_changed |=
                charges != stack.charges || (muted && stack.mute == 0) || stack.passive_wait == 1;
        }
        if let Some(neutral) = bag.neutral.as_mut() {
            neutral.artifact.cooldown = neutral.artifact.cooldown.saturating_sub(1 + neutral_extra);
            neutral.enchantment.cooldown = neutral.enchantment.cooldown.saturating_sub(1);
        }
        let before = expired.items.len();
        bag.lapse_with(|stack| expired.items.push((entity, stack)));
        if stats_changed || expired.items.len() != before {
            self.inventory.mark_changed(entity);
        }
    }

    /// The wait a kind of item is owed runs as fast as the fastest carried item of the kind: that
    /// item shows the longer of the two. A slower one of them keeps its own cooldown.
    fn item_clock_extra_step(&self, entity: Entity, key: ItemId, entities: &[Entity]) -> u32 {
        let artifact = self
            .inventory
            .get(entity)
            .and_then(|bag| bag.neutral.as_ref())
            .map(|neutral| neutral.artifact.id);
        self.active_item_stacks(entity)
            .map(|(_, stack)| stack.id)
            .chain(artifact)
            .filter(|&item| item_wait_key(item) == key)
            .map(|item| self.stack_clock_extra_step(entity, item, self.tick, entities))
            .max()
            .unwrap_or(0)
    }

    /// What `entity`'s surroundings take off the cooldown of one item it works with at `tick`, past
    /// the tick itself.
    pub fn stack_clock_extra_step(
        &self,
        entity: Entity,
        item: ItemId,
        tick: u32,
        entities: &[Entity],
    ) -> u32 {
        use super::item_runtime::neutral::MANA_DRAUGHT;
        let Some(def) = item_def(item) else {
            return 0;
        };
        let acceleration = if let Some(proximity) = def.proximity_cooldown
            && self.near_cooldown_acceleration_enemy(
                entity,
                proximity.radius,
                entities.iter().copied(),
            ) {
            proximity.accel_pct
        } else if item == MANA_DRAUGHT && self.pos(entity).is_some_and(|pos| self.in_water(pos)) {
            def.value_int("water_acceleration")
        } else {
            return 0;
        };
        extra_cooldown_tick(tick, acceleration)
    }

    /// What the enemies now beside `entity` take off the cooldown of `item` over the next `steps`
    /// ticks, past the ticks themselves.
    pub fn hastened_by_enemies(&self, entity: Entity, item: ItemId, steps: u32) -> u32 {
        let Some(proximity) = item_def(item).and_then(|def| def.proximity_cooldown) else {
            return 0;
        };
        if !self.near_cooldown_acceleration_enemy(entity, proximity.radius, self.entities.iter()) {
            return 0;
        }
        (0..steps)
            .map(|ahead| extra_cooldown_tick(self.tick + ahead, proximity.accel_pct))
            .sum()
    }

    fn near_cooldown_acceleration_enemy(
        &self,
        entity: Entity,
        radius: i32,
        mut entities: impl Iterator<Item = Entity>,
    ) -> bool {
        let Some((at, side)) = self.pos(entity).zip(self.team.get(entity)) else {
            return false;
        };
        let reach = rules::units(radius);
        entities.any(|other| {
            other != entity
                && self.alive(other)
                && self.is_hero_or_creep_hero(other)
                && self.team.get(other).is_some_and(|team| team != side)
                && self.stats.get(other).is_some_and(|stats| !stats.hides)
                && self.pos(other).is_some_and(|p| p.within(at, reach))
                && !self.mischief_disguises(Some(*side), other)
        })
    }

    fn tick_toggle_upkeep(&mut self, entity: Entity) {
        let mut toggles = Vec::new();
        if let Some(mods) = self.modifiers.get(entity) {
            for held in mods.active() {
                if let Some(toggle) = ToggleUpkeep::of(self, entity, held) {
                    toggles.push(toggle);
                }
            }
        }
        for toggle in toggles {
            let mut ends = !toggle.can_remain;
            if !ends && toggle.mana_per_second > dotaoss_proto::Fixed::ZERO {
                let step = dotaoss_core::per_tick(toggle.mana_per_second);
                ends = self.mana.get(entity).is_none_or(|pool| pool.mana <= step);
                self.spend_mana(entity, step);
            }
            if ends {
                self.remove_modifiers_where(entity, crate::game::RemovalReason::Expired, |held| {
                    *held == toggle.held
                });
            }
        }
    }

    fn modifier_clock_paused(
        held: &crate::game::Modifier,
        pause_dilation: bool,
        disrupted: bool,
    ) -> bool {
        paid_by_regeneration(held.kind)
            || (pause_dilation
                && matches!(
                    held.kind.effect_id(),
                    EffectId::TIME_DILATION_SLOW | EffectId::TIME_DILATION_SELFBUFF
                ))
            || (disrupted
                && held
                    .flags
                    .has(crate::game::ModifierFlags::PAUSES_WHILE_DISRUPTED))
    }

    fn note_post_walk_disable_expiry(
        &mut self,
        entity: Entity,
        pause_dilation: bool,
        disrupted: bool,
    ) {
        let Some(on_it) = self.modifiers.get(entity) else {
            return;
        };
        let cache = on_it.state_cache();
        if !cache
            .held
            .intersects(dotaoss_core::State::STUNNED | dotaoss_core::State::ROOTED)
        {
            return;
        }
        let (mut expired_stun, mut expired_root) = (false, false);
        for held in on_it.working(cache.debuff_immune) {
            if held.ticks_left != Some(1)
                || !held
                    .flags
                    .has(crate::game::ModifierFlags::APPLIED_AFTER_WALK)
                || Self::modifier_clock_paused(held, pause_dilation, disrupted)
            {
                continue;
            }
            let states = held.held_states();
            if states.contains(dotaoss_core::State::STUNNED)
                && !matches!(
                    held.kind,
                    ModifierKind::Cyclone { movable_speed, .. } if movable_speed > 0
                )
            {
                expired_stun = true;
            }
            if states.contains(dotaoss_core::State::ROOTED) {
                expired_root = true;
            }
        }
        if expired_stun || expired_root {
            match self
                .walk_hold_on_expiry
                .binary_search_by_key(&entity, |&(e, _)| e)
            {
                Ok(idx) => self.walk_hold_on_expiry[idx].1 |= expired_stun,
                Err(idx) => self.walk_hold_on_expiry.insert(idx, (entity, expired_stun)),
            }
        }
    }

    fn tick_modifier_clocks(&mut self, entity: Entity, expired: &mut GearExpirations) {
        let mut lapsed = false;
        let pause_dilation = self.time_dilation_paused(entity);
        let disrupted = self.has_effect(entity, EffectId::SHADOW_DEMON_DISRUPTION);
        self.note_post_walk_disable_expiry(entity, pause_dilation, disrupted);
        let (mut stats_changed, mut has_expired) = (false, false);
        if let Some(on_it) = self.modifiers.get_mut_untracked(entity) {
            for held in on_it.iter_mut() {
                if Self::modifier_clock_paused(held, pause_dilation, disrupted) {
                    continue;
                }
                held.ticks_left = crate::game::OptTicks::from_option(
                    held.ticks_left.map(|left| left.saturating_sub(1)),
                );
                stats_changed |= held.ticks_left.is_some() && held.clock_affects_stats();
                if held.ticks_left == Some(0) {
                    if let ModifierKind::DelayedSpell { ability, level } = held.kind {
                        expired.spells.push((entity, ability, level));
                    }
                    lapsed |=
                        effect_def(held.kind.effect_id()).is_some_and(|def| def.ends_its_wearer);
                }
            }
            has_expired = on_it.iter().any(|held| held.ticks_left == Some(0));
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

    /// Spend a tick of timed restoration after its regeneration sample was paid.
    /// New uses in the action phase begin sampling on the next tick.
    pub fn tick_regeneration_clocks(&mut self, entities: &[Entity]) {
        for &entity in entities {
            let Some(on_it) = self.modifiers.get_mut_untracked(entity) else {
                continue;
            };
            let mut expired = false;
            for held in on_it.iter_mut() {
                if paid_by_regeneration(held.kind)
                    && let Some(left) = held.ticks_left.get()
                {
                    let next = left.saturating_sub(1);
                    held.ticks_left = crate::game::OptTicks::some(next);
                    expired |= next == 0;
                }
            }
            if expired {
                self.remove_modifiers_where(entity, RemovalReason::Expired, |held| {
                    paid_by_regeneration(held.kind) && held.ticks_left == Some(0)
                });
                self.ensure_stats(entity);
            }
        }
    }

    /// Runs down the life and cooldowns of ground loot using the tick's shared entity snapshot.
    fn lapse_loot(&mut self, entities: &[Entity], half: bool) {
        for &entity in entities {
            let Some(loot) = self.loot.get_mut(entity) else {
                continue;
            };
            loot.0.passive_wait = loot.0.passive_wait.saturating_sub(1);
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
            tick_slot_charge(
                stack,
                def.cast_charges,
                dotaoss_core::cooldown_after(spec.recharge_ticks, cd_rate),
            );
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
