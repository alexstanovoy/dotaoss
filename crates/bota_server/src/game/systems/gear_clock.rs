//! Item, ability, and modifier clocks outside transaction settlement.

use bota_core::{ModifierKind, NeutralAbility, UseSpec, effect_def, item_def, rules};
use bota_proto::{AbilityId, EffectId, Inflictor, ItemId, UnitKind};

use crate::game::{Entity, Inventory, ItemStack, Modifier, World, in_backpack, in_inventory};

/// Advances a slot's passive charge recharge by one tick. Returns `true` when a charge was gained.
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

#[derive(Default)]
struct GearExpirations {
    items: Vec<(Entity, ItemStack)>,
    spells: Vec<(Entity, NeutralAbility, u8)>,
    consecrated_speed: Vec<(Entity, u8, u32)>,
}

impl World {
    /// Runs down the waits a specialist body without a seat owes, as a seat's run down, and
    /// forgets them once none is left.
    fn tick_body_item_clocks(&mut self, body: Entity) {
        if !self.time_dilation_allows_cd_tick(body) {
            return;
        }
        let Some(clocks) = self.body_item_clocks.get_mut(body) else {
            return;
        };
        clocks.0.retain_mut(|(_, left)| {
            *left = left.saturating_sub(1);
            *left > 0
        });
        if clocks.0.is_empty() {
            self.body_item_clocks.remove(body);
        }
    }

    /// Runs down ability and item cooldowns, inactivity, and timed modifiers,
    /// including the waits of dead heroes.
    pub fn tick_gear(&mut self) {
        let half_rate_tick = (self.tick & 1) == 0;
        for idx in 0..self.seats.len() {
            let allow_clocks = self.seats[idx]
                .unit
                .is_none_or(|unit| self.time_dilation_allows_cd_tick(unit));
            let seat = &mut self.seats[idx];
            if allow_clocks {
                seat.item_clocks.retain_mut(|(_, left)| {
                    *left = left.saturating_sub(1);
                    *left > 0
                });
            }
            for stack in seat.stash.slots.iter_mut().flatten() {
                let paused = item_def(stack.id).is_some_and(|def| def.cooldown_in_inventory);
                if !paused && half_rate_tick {
                    stack.cooldown = stack.cooldown.saturating_sub(1);
                }
            }
            seat.stash.lapse();
        }
        self.lapse_loot();
        let mut expired = GearExpirations::default();
        let entities = self.take_entity_snapshot();
        for entity in entities.iter().copied() {
            self.tick_body_item_clocks(entity);
            self.tick_expiring_item_intervals(entity);
            if self.time_dilation_allows_cd_tick(entity)
                && let Some(book) = self.abilities.get_mut_untracked(entity)
            {
                let mut range_changed = false;
                for slot in &mut book.slots {
                    // Chilling Touch's autocast range is available when its cooldown clears.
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
            self.tick_bag_clocks(entity, &entities, &mut expired);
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
        expired: &mut GearExpirations,
    ) {
        let Some(bag) = self.inventory.get(entity) else {
            return;
        };
        let mut stacks = bag.slots.iter().chain(&bag.town_portal).flatten();
        let at_shop = stacks.any(|stack| stack.mute > 0) && self.at_any_shop(entity);
        let half_rate_tick = (self.tick & 1) == 0;
        let hero_bag = self.has_hero_inventory(entity);
        let alive = self.alive(entity);
        let cd_rate = self
            .stats
            .get(entity)
            .map_or(rules::NOMINAL_BP, |s| s.cooldown_rate_bp);
        let holder = self.owner.get(entity).copied();
        let entity_pos = self.pos(entity);
        let enemy_hero_close = self.near_cooldown_acceleration_enemy(entity, entities);
        let Some(bag) = self.inventory.get_mut_untracked(entity) else {
            return;
        };
        // Cooldowns and recharge progress are visible directly from the bag.
        let mut stats_changed = false;
        let tp_slot = bag.slots.len();
        let stacks = bag.slots.iter_mut().chain(&mut bag.town_portal);
        for (slot, held) in stacks.enumerate() {
            let Some(stack) = held else { continue };
            let charges = stack.charges;
            let muted = stack.mute != 0;
            let def = item_def(stack.id);
            let active_slot = hero_bag && (in_inventory(slot) || slot == tp_slot);
            let paused = def.is_some_and(|def| def.cooldown_in_inventory)
                && !(hero_bag && in_inventory(slot));
            if !paused && (active_slot || half_rate_tick) {
                let extra = proximity_extra_tick(
                    self.tick,
                    enemy_hero_close && in_inventory(slot),
                    holder,
                    stack,
                    def,
                );
                stack.cooldown = stack.cooldown.saturating_sub(1 + extra);
            }
            if hero_bag
                && (in_inventory(slot) || (in_backpack(slot) && half_rate_tick))
                && let Some(def) = def
                && let Some((move_pct, ticks)) = recharge_stack(stack, def, alive, cd_rate, holder)
                && in_inventory(slot)
                && stack.mute == 0
            {
                expired.consecrated_speed.push((entity, move_pct, ticks));
            }
            stack.mute = if at_shop {
                0
            } else {
                stack.mute.saturating_sub(1)
            };
            stats_changed |=
                charges != stack.charges || (muted && stack.mute == 0) || stack.passive_wait == 1;
        }
        stats_changed |= finish_bag_clocks(bag, self.tick, entity, expired, || {
            entity_pos.is_some_and(|pos| self.ground.water(pos))
        });
        if stats_changed {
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
        let holder = self.owner.get(entity).copied();
        let radius = bag
            .slots
            .iter()
            .take(rules::INVENTORY_SLOTS)
            .flatten()
            .filter(|stack| {
                stack.cooldown > 0
                    && stack.mute == 0
                    && !super::gear::item_muted_for_foreign_owner(holder, stack)
            })
            .find_map(|stack| item_def(stack.id)?.proximity_cooldown.map(|p| p.radius));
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
        let pause_dilation =
            !self.faceless_void.chronospheres.is_empty() && self.time_dilation_paused(entity);
        let mut stats_changed = false;
        let mut has_expired = false;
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

    /// Runs down the life of an item lying on the ground, and takes away one that has run out.
    fn lapse_loot(&mut self) {
        let half_rate_tick = self.tick.is_multiple_of(2);
        let lying: Vec<Entity> = self
            .entities
            .iter()
            .filter(|entity| {
                self.loot.get(*entity).is_some_and(|loot| {
                    loot.0.life > 0
                        || loot.0.passive_wait > 0
                        || (half_rate_tick && loot.0.cooldown > 0)
                })
            })
            .collect();
        for entity in lying {
            let gone = self.loot.get_mut(entity).is_some_and(|loot| {
                loot.0.passive_wait = loot.0.passive_wait.saturating_sub(1);
                if half_rate_tick
                    && !item_def(loot.0.id).is_some_and(|def| def.cooldown_in_inventory)
                {
                    loot.0.cooldown = loot.0.cooldown.saturating_sub(1);
                }
                if loot.0.life == 0 {
                    return false;
                }
                loot.0.life -= 1;
                loot.0.life == 0
            });
            if gone {
                self.loot.remove(entity);
                self.despawn(entity);
            }
        }
    }
}

fn finish_bag_clocks(
    bag: &mut Inventory,
    tick: u32,
    entity: Entity,
    expired: &mut GearExpirations,
    in_water: impl FnOnce() -> bool,
) -> bool {
    if let Some(neutral) = bag.neutral.as_mut() {
        tick_neutral_cooldowns(neutral, tick, in_water);
    }
    let before = expired.items.len();
    bag.lapse_with(|stack| expired.items.push((entity, stack)));
    expired.items.len() != before
}

fn proximity_extra_tick(
    tick: u32,
    eligible_slot: bool,
    holder: Option<bota_proto::SlotId>,
    stack: &ItemStack,
    def: Option<&bota_core::ItemDef>,
) -> u32 {
    if !eligible_slot || stack.mute != 0 || super::gear::item_muted_for_foreign_owner(holder, stack)
    {
        return 0;
    }
    def.and_then(|d| d.proximity_cooldown)
        .map_or(0, |p| extra_cooldown_tick(tick, p.accel_pct))
}

fn recharge_stack(
    stack: &mut ItemStack,
    def: &bota_core::ItemDef,
    alive: bool,
    cd_rate: i32,
    holder: Option<bota_proto::SlotId>,
) -> Option<(u8, u32)> {
    if super::gear::item_muted_for_foreign_owner(holder, stack) {
        return None;
    }
    if let UseSpec::HolyLocket(spec) = def.effect {
        if alive && spec.recharge_ticks > 0 {
            tick_slot_charge(stack, def.cast_charges, spec.recharge_ticks);
        }
    } else if let Some(barrier) = def.charge_barrier {
        if alive
            && barrier.recharge_ticks > 0
            && tick_slot_charge(stack, barrier.max_charges, barrier.recharge_ticks)
        {
            return Some((barrier.move_speed_pct, barrier.duration_ticks));
        }
    } else if def.max_charges > 0 && def.charge_restore_ticks > 0 {
        tick_slot_charge(
            stack,
            def.max_charges,
            bota_core::cooldown_after(def.charge_restore_ticks, cd_rate),
        );
    }
    None
}

fn tick_neutral_cooldowns(
    neutral: &mut crate::game::NeutralSlot,
    tick: u32,
    in_water: impl FnOnce() -> bool,
) {
    let water_extra = if neutral.artifact.id == super::neutral_items_rt::MANA_DRAUGHT
        && neutral.artifact.cooldown > 0
        && in_water()
        && let Some(def) = item_def(neutral.artifact.id)
    {
        extra_cooldown_tick(tick, def.value_int("water_acceleration"))
    } else {
        0
    };
    neutral.artifact.cooldown = neutral.artifact.cooldown.saturating_sub(1 + water_extra);
    neutral.enchantment.cooldown = neutral.enchantment.cooldown.saturating_sub(1);
}
