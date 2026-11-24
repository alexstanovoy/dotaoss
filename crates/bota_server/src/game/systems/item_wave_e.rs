//! Item Wave E server mechanics: Manta Style, Armlet of Mordiggian, Berserker's Sabatons,
//! Aeon Disk, Hand of Midas, Helm of the Dominator / Overlord, Boots of Travel 1 & 2,
//! Meteor Hammer, Starforge, Mjollnir Static Charge, and Divine Rapier.

use bota_core::{
    GoldRange, ItemPotency, ModifierKind, effect_def, item_def, kind_def, point_ahead, rules,
};
use bota_proto::{
    Angle, DamageKind, Fixed, Inflictor, ItemId, SlotId, Target, Team, UnitKind, Vec2,
};

use crate::game::{
    AeonProcCount, Bounty, ChannelingMeteor, Entity, GoldPool, Illusion, ItemStack, Landed,
    MantaIllusion, MantaSplit, MidasRecharge, Modifier, PendingMeteor, Purpose, UnitOrder, World,
    wire_id,
};

/// Armlet / Berserker's Sabatons strength ramp duration: `0.6s` = `18` ticks at 30 Hz.
pub(crate) const UNHOLY_RAMP_TICKS: u8 = 18;
/// Hand of Midas total XP multiplier in Dota 7.42: `2.1x` (`+110%` on top of normal death XP).
const MIDAS_BONUS_XP_PCT: i32 = 110;
/// Minimum non-removal damage instance that can trigger Mjollnir Static Charge.
const STATIC_CHARGE_MIN_DAMAGE: i32 = 5;

#[inline]
fn dist_sq(a: Vec2, b: Vec2) -> i64 {
    let (dx, dy) = (
        i64::from(a.x.raw) - i64::from(b.x.raw),
        i64::from(a.y.raw) - i64::from(b.y.raw),
    );
    dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy))
}

/// Ramped bonus strength from `ModifierKind::UnholyStrength` for `item` at `ramp_ticks`.
pub(crate) fn unholy_strength_bonus_str(item: ItemId, ramp_ticks: u8) -> Fixed {
    let max_str = item_def(item).map_or(0, |def| def.value_int("unholy_bonus_strength"));
    Fixed::from_ratio(
        max_str * i32::from(ramp_ticks.min(UNHOLY_RAMP_TICKS)),
        i32::from(UNHOLY_RAMP_TICKS),
    )
}

/// Whether a Rapier stack is muted for `holder` (original buyer's teammate, before an enemy
/// ever picked it up to turn it Free).
pub(crate) fn rapier_muted_for(holder: Option<SlotId>, stack: &ItemStack) -> bool {
    stack.id == ItemId::RAPIER
        && stack.owner != SlotId(u8::MAX)
        && holder.is_some_and(|slot| slot != stack.owner)
}

impl World {
    // ── Manta Style ──────────────────────────────────────────────────────────

    pub(crate) fn is_manta_hidden(&self, unit: Entity) -> bool {
        self.wears(unit, ModifierKind::MantaPhase)
    }

    pub(crate) fn begin_manta(&mut self, hero: Entity) -> bool {
        if !self.alive(hero) || self.hero.get(hero).is_none() {
            return false;
        }
        let Some(def) = item_def(ItemId::MANTA) else {
            return false;
        };
        let invuln_ticks = def.value_ticks("invuln_duration").max(1);
        // Basic dispel + disjoint incoming tracking projectiles.
        self.dispel(
            hero,
            crate::game::Dispel::Debuffs,
            crate::game::DispelPower::Basic,
        );
        self.disjoint_tracking_projectiles(hero);
        self.call_off_aims_at(hero);
        self.set_order(hero, UnitOrder::Stand);
        // Despawn previous Manta illusions owned by this hero.
        let mut old = Vec::new();
        self.item_wave_e.manta_illusions.retain(|entry| {
            if entry.owner == hero {
                old.push(entry.illusion);
                false
            } else {
                self.entities.contains(entry.illusion)
            }
        });
        for ill in old {
            self.despawn(ill);
        }
        self.put_modifier(
            hero,
            Modifier::new(
                ModifierKind::MantaPhase,
                Some(hero),
                Some(Inflictor::Item(ItemId::MANTA)),
                Some(invuln_ticks),
            ),
        );
        self.item_wave_e
            .manta_splits
            .retain(|split| split.hero != hero);
        self.item_wave_e.manta_splits.push(MantaSplit {
            hero,
            land_tick: self.tick + invuln_ticks,
        });
        self.refresh_stats_of(hero);
        true
    }

    fn finish_manta_split(&mut self, hero: Entity) {
        if !self.alive(hero) {
            return;
        }
        let (Some(def), Some(team), Some(slot), Some(kind), Some(from)) = (
            item_def(ItemId::MANTA),
            self.team.get(hero).copied(),
            self.owner.get(hero).copied(),
            self.hero.get(hero).copied(),
            self.transform.get(hero).copied(),
        ) else {
            return;
        };
        let count = def.value_int("images_count").clamp(1, 4) as usize;
        let duration_ticks = def.value_ticks("illusion_duration").max(1);
        let potency_pct = def.value_int("illusion_effectiveness").clamp(0, 100) as u8;
        let ranged = self
            .stats
            .get(hero)
            .is_some_and(|stats| stats.projectile_speed.is_some());
        let dealt_pct = if ranged {
            100 + def.value_int("images_do_damage_percent_ranged")
        } else {
            100 + def.value_int("images_do_damage_percent_melee")
        }
        .max(0);
        let taken_pct = (100 + def.value_int("images_take_damage_percent")).max(100);
        let dealt_bp = dealt_pct * rules::NOMINAL_BP / 100;
        let taken_bp = taken_pct * rules::NOMINAL_BP / 100;
        let reach = self
            .hull
            .get(hero)
            .map_or(Fixed::ZERO, |hull| hull.collision)
            * Fixed::from_int(count as i32 + 2);
        let level = self
            .level
            .get(hero)
            .copied()
            .unwrap_or(crate::game::Level(1));
        for nth in 0..count {
            let facing = Angle {
                brads: from
                    .facing
                    .brads
                    .wrapping_add(((nth + 1) * 65_536 / (count + 1)) as u16),
            };
            let mut at = point_ahead(from.pos, facing, reach);
            if !self.clearance.stands_clear(at) {
                at = from.pos;
            }
            let illusion = self.spawn_hero(team, at, slot, kind);
            let book = self.abilities.get(hero).cloned();
            let mut bag = self.inventory.get(hero).cloned();
            for stack in bag.iter_mut().flat_map(|bag| bag.every_stack_mut()) {
                stack.rune = None;
            }
            self.level.insert(illusion, level);
            if let Some(book) = book {
                self.abilities.insert(illusion, book);
            }
            if let Some(bag) = bag {
                self.inventory.insert(illusion, bag);
            }
            let kept: Vec<Modifier> = self
                .modifiers
                .get(hero)
                .into_iter()
                .flat_map(|on_it| on_it.active().copied())
                .filter(|held| {
                    effect_def(held.kind.effect_id()).is_some_and(|d| d.kept_through_death)
                })
                .collect();
            for held in kept {
                self.put_modifier(illusion, held);
            }
            if let Some(transform) = self.transform.get_mut(illusion) {
                transform.facing = from.facing;
            }
            self.set_order(illusion, UnitOrder::Stand);
            self.illusion.insert(
                illusion,
                Illusion {
                    of: hero,
                    made: self.tick,
                    dealt_bp,
                    taken_bp,
                    item_potency: ItemPotency::from_percent(potency_pct),
                },
            );
            let price = 2 * i32::from(level.0);
            self.bounty.insert(
                illusion,
                Bounty {
                    gold: GoldRange::exactly(price),
                    bonus: 0,
                    team: 0,
                    xp: price,
                },
            );
            self.put_modifier(
                illusion,
                Modifier::new(
                    ModifierKind::Illusion,
                    Some(hero),
                    Some(Inflictor::Item(ItemId::MANTA)),
                    Some(duration_ticks),
                ),
            );
            self.item_wave_e.manta_illusions.push(MantaIllusion {
                owner: hero,
                illusion,
            });
        }
        self.call_off_aims_at(hero);
        self.settle();
    }

    // ── Armlet of Mordiggian & Berserker's Sabatons ──────────────────────────

    pub(crate) fn toggle_unholy_strength(
        &mut self,
        user: Entity,
        slot: usize,
        item: ItemId,
    ) -> bool {
        if !self.alive(user) {
            return false;
        }
        let existing = self.modifiers.get(user).and_then(|on_it| {
            on_it.active().find_map(|held| match held.kind {
                ModifierKind::UnholyStrength {
                    item: held_item,
                    ramp_ticks,
                    ..
                } => Some((held_item, ramp_ticks)),
                _ => None,
            })
        });
        if let Some((held_item, ramp_ticks)) = existing {
            if let Some(on_it) = self.modifiers.get_mut(user) {
                on_it
                    .0
                    .retain(|h| !matches!(h.kind, ModifierKind::UnholyStrength { .. }));
            }
            if let Some(stack) = self
                .inventory
                .get_mut(user)
                .and_then(|bag| bag.usable_stack_mut(slot))
            {
                stack.active = false;
            }
            let str_lost = unholy_strength_bonus_str(held_item, ramp_ticks);
            let hp_lost = Fixed::from_int(bota_core::strength_health(str_lost));
            let hp_before = self.health.get(user).map_or(Fixed::ONE, |h| h.hp);
            self.refresh_stats_of(user);
            if let Some(pool) = self.health.get_mut(user) {
                let max_hp = self.stats.get(user).map_or(Fixed::ONE, |s| s.max_hp);
                pool.hp = (hp_before - hp_lost).max(Fixed::ONE).min(max_hp);
            }
            return true;
        }
        if let Some(stack) = self
            .inventory
            .get_mut(user)
            .and_then(|bag| bag.usable_stack_mut(slot))
        {
            stack.active = true;
        }
        self.put_modifier(
            user,
            Modifier::new(
                ModifierKind::UnholyStrength {
                    item,
                    ramp_ticks: 0,
                    since: self.tick,
                },
                Some(user),
                Some(Inflictor::Item(item)),
                None,
            ),
        );
        self.refresh_stats_of(user);
        true
    }

    pub(crate) fn unholy_strength_off_on_death(&mut self, entity: Entity) {
        if let Some(on_it) = self.modifiers.get_mut(entity) {
            on_it
                .0
                .retain(|h| !matches!(h.kind, ModifierKind::UnholyStrength { .. }));
        }
        if let Some(bag) = self.inventory.get_mut(entity) {
            for stack in bag.every_stack_mut() {
                if matches!(stack.id, ItemId::ARMLET | ItemId::BERSERKERS_SABATONS) {
                    stack.active = false;
                }
            }
        }
    }

    fn tick_unholy_strength(&mut self) {
        let bearers: Vec<(Entity, ItemId, u8)> = self
            .entities
            .iter()
            .filter_map(|entity| {
                self.modifiers.get(entity)?.active().find_map(|held| {
                    if let ModifierKind::UnholyStrength {
                        item, ramp_ticks, ..
                    } = held.kind
                    {
                        Some((entity, item, ramp_ticks))
                    } else {
                        None
                    }
                })
            })
            .collect();
        for (entity, item, ramp_ticks) in bearers {
            let still_held = self.alive(entity)
                && self.inventory.get(entity).is_some_and(|bag| {
                    bag.slots
                        .iter()
                        .take(rules::INVENTORY_SLOTS)
                        .flatten()
                        .any(|s| s.id == item && s.mute == 0)
                });
            if !still_held {
                if let Some(on_it) = self.modifiers.get_mut(entity) {
                    on_it
                        .0
                        .retain(|h| !matches!(h.kind, ModifierKind::UnholyStrength { .. }));
                }
                continue;
            }
            if ramp_ticks < UNHOLY_RAMP_TICKS {
                let prev_str = unholy_strength_bonus_str(item, ramp_ticks);
                let next_ramp = ramp_ticks + 1;
                let next_str = unholy_strength_bonus_str(item, next_ramp);
                let delta_hp = Fixed::from_int(
                    bota_core::strength_health(next_str) - bota_core::strength_health(prev_str),
                );
                if let Some(on_it) = self.modifiers.get_mut(entity) {
                    for held in &mut on_it.0 {
                        if let ModifierKind::UnholyStrength {
                            ramp_ticks: ref mut r,
                            ..
                        } = held.kind
                        {
                            *r = next_ramp;
                        }
                    }
                }
                let hp_before = self.health.get(entity).map_or(Fixed::ONE, |h| h.hp);
                self.refresh_stats_of(entity);
                if let Some(pool) = self.health.get_mut(entity) {
                    let max_hp = self.stats.get(entity).map_or(Fixed::ONE, |s| s.max_hp);
                    pool.hp = (hp_before + delta_hp).min(max_hp).max(Fixed::ONE);
                }
            }
            // Non-lethal HP removal drain (45 HP/s = 1.5 HP/tick at 30 Hz).
            let drain_per_sec =
                item_def(item).map_or(45, |def| def.value_int("unholy_health_drain_per_second"));
            if drain_per_sec > 0
                && let Some(pool) = self.health.get_mut(entity)
            {
                let drain = Fixed::from_ratio(drain_per_sec, rules::TICKS_PER_SECOND as i32);
                pool.hp = (pool.hp - drain).max(Fixed::ONE);
            }
        }
    }

    // ── Aeon Disk ────────────────────────────────────────────────────────────

    pub(crate) fn trigger_aeon_disk(&mut self, hero: Entity) {
        if !self.alive(hero) {
            return;
        }
        let Some(def) = item_def(ItemId::AEON_DISK) else {
            return;
        };
        self.dispel(
            hero,
            crate::game::Dispel::Debuffs,
            crate::game::DispelPower::Strong,
        );
        let buff_ticks = def.value_ticks("buff_duration").max(1);
        self.put_modifier(
            hero,
            Modifier::new(
                ModifierKind::ComboBreaker,
                Some(hero),
                Some(Inflictor::Item(ItemId::AEON_DISK)),
                Some(buff_ticks),
            ),
        );
        let proc_idx = if let Some(seat) = self.seat_of(hero) {
            let slot = self.seats[seat].slot;
            if let Some(entry) = self
                .item_wave_e
                .aeon_procs
                .iter_mut()
                .find(|e| e.slot == slot)
            {
                let current = entry.procs;
                entry.procs = entry.procs.saturating_add(1).min(3);
                usize::from(current)
            } else {
                self.item_wave_e
                    .aeon_procs
                    .push(AeonProcCount { slot, procs: 1 });
                0
            }
        } else {
            0
        };
        let cd_ticks = if self.wtf {
            0
        } else {
            let base = def
                .value("cooldown_duration")
                .map(|levels| {
                    let clamped = proc_idx.min(levels.len() - 1);
                    levels[clamped].secs().ticks()
                })
                .unwrap_or(def.cooldown);
            let rate = self
                .stats
                .get(hero)
                .map_or(rules::NOMINAL_BP, |s| s.cooldown_rate_bp);
            bota_core::cooldown_after(base, rate)
        };
        if let Some(bag) = self.inventory.get_mut(hero) {
            for stack in bag.every_stack_mut() {
                if stack.id == ItemId::AEON_DISK {
                    stack.cooldown = stack.cooldown.max(cd_ticks);
                }
            }
        }
        self.refresh_stats_of(hero);
    }

    // ── Hand of Midas ────────────────────────────────────────────────────────

    pub(crate) fn cast_transmute(&mut self, user: Entity, target: Target, reach: i32) -> bool {
        let Target::Unit(id) = target else {
            return false;
        };
        let Some(on) = self.of_wire(id) else {
            return false;
        };
        if !self.alive(user) || !self.alive(on) || !self.can_see_of(user, on) {
            return false;
        }
        if self.team.get(on) == self.team.get(user) {
            return false;
        }
        let Some(kind) = self.kind.get(on).copied() else {
            return false;
        };
        if !kind_def(kind).creep || kind == UnitKind::Roshan || self.is_ancient_neutral(on) {
            return false;
        }
        if !self.within_reach(user, on, rules::units(reach)) {
            return false;
        }
        let bonus_gold = item_def(ItemId::HAND_OF_MIDAS).map_or(160, |d| d.value_int("bonus_gold"));
        let creep_xp = self.bounty.get(on).map_or(0, |b| b.xp);
        let extra_xp = creep_xp * MIDAS_BONUS_XP_PCT / 100;
        self.kill_by_hp_removal(user, on);
        if let Some(seat) = self.seat_of(user) {
            self.seats[seat].earn_gold(bonus_gold, GoldPool::Reliable);
            let mut xp_events = Vec::new();
            if extra_xp > 0 {
                self.grant_xp(seat, extra_xp, &mut xp_events);
            }
            self.events.extend(xp_events);
        }
        true
    }

    fn is_ancient_neutral(&self, entity: Entity) -> bool {
        self.def.get(entity).is_some_and(|d| d.0.ancient)
    }

    fn tick_midas_recharges(&mut self) {
        let Some(def) = item_def(ItemId::HAND_OF_MIDAS) else {
            return;
        };
        let max_charges = def.max_charges;
        let base_restore = def.charge_restore_ticks;
        if max_charges == 0 || base_restore == 0 {
            return;
        }
        let mut holders: Vec<(Entity, bool)> = Vec::new();
        for entity in self.entities.iter() {
            if let Some(bag) = self.inventory.get(entity)
                && let Some(stack) = bag
                    .slots
                    .iter()
                    .take(rules::INVENTORY_SLOTS)
                    .flatten()
                    .find(|s| s.id == ItemId::HAND_OF_MIDAS)
            {
                holders.push((entity, stack.charges < max_charges));
            }
        }
        self.item_wave_e
            .midas_recharges
            .retain(|entry| holders.iter().any(|&(e, needs)| e == entry.owner && needs));
        for (entity, needs) in holders {
            if !needs {
                continue;
            }
            let rate = self
                .stats
                .get(entity)
                .map_or(rules::NOMINAL_BP, |s| s.cooldown_rate_bp);
            let restore_ticks = bota_core::cooldown_after(base_restore, rate).max(1);
            if let Some(entry) = self
                .item_wave_e
                .midas_recharges
                .iter_mut()
                .find(|e| e.owner == entity)
            {
                entry.ticks_left = entry.ticks_left.saturating_sub(1);
                if entry.ticks_left == 0 {
                    if let Some(bag) = self.inventory.get_mut(entity) {
                        for stack in bag.slots.iter_mut().take(rules::INVENTORY_SLOTS).flatten() {
                            if stack.id == ItemId::HAND_OF_MIDAS && stack.charges < max_charges {
                                stack.charges += 1;
                                break;
                            }
                        }
                    }
                    let still_needs = self.inventory.get(entity).is_some_and(|bag| {
                        bag.slots
                            .iter()
                            .take(rules::INVENTORY_SLOTS)
                            .flatten()
                            .any(|s| s.id == ItemId::HAND_OF_MIDAS && s.charges < max_charges)
                    });
                    if still_needs {
                        entry.ticks_left = restore_ticks;
                    }
                }
            } else {
                self.item_wave_e.midas_recharges.push(MidasRecharge {
                    owner: entity,
                    ticks_left: restore_ticks,
                });
            }
        }
        self.item_wave_e
            .midas_recharges
            .retain(|entry| entry.ticks_left > 0);
    }

    // ── Helm of the Dominator & Helm of the Overlord ─────────────────────────

    pub(crate) fn cast_dominate(
        &mut self,
        user: Entity,
        item: ItemId,
        overlord: bool,
        target: Target,
        reach: i32,
    ) -> bool {
        let Target::Unit(id) = target else {
            return false;
        };
        let Some(on) = self.of_wire(id) else {
            return false;
        };
        let (Some(side), Some(slot)) = (
            self.team.get(user).copied(),
            self.seat_of(user).map(|s| self.seats[s].slot),
        ) else {
            return false;
        };
        if !self.alive(user) || !self.alive(on) || !self.can_see_of(user, on) {
            return false;
        }
        if self.team.get(on) == Some(&side) {
            return false;
        }
        let Some(kind) = self.kind.get(on).copied() else {
            return false;
        };
        if !kind_def(kind).creep || matches!(kind, UnitKind::CreepSiege | UnitKind::Roshan) {
            return false;
        }
        if !overlord && self.is_ancient_neutral(on) {
            return false;
        }
        if !self.within_reach(user, on, rules::units(reach)) {
            return false;
        }
        // Replace any previously dominated creep owned by `user` (`count_limit = 1`).
        let previous: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&e| {
                e != on
                    && self.modifiers.get(e).is_some_and(|m| {
                        m.active().any(|h| {
                            matches!(h.kind, ModifierKind::Dominated { .. })
                                && h.source == Some(user)
                        })
                    })
            })
            .collect();
        for old in previous {
            self.kill_by_hp_removal(user, old);
        }
        // Switch team & owner; remove AI/camp ties so the hero controls it.
        self.set_team(on, side);
        self.owner.insert(on, slot);
        self.camp_home.remove(on);
        self.neutral_ai.remove(on);
        self.lane_ai.remove(on);
        self.target.remove(on);
        self.set_order(on, UnitOrder::Stand);
        self.call_off_aims(on, |t| t == side);
        self.put_modifier(
            on,
            Modifier::new(
                ModifierKind::Dominated { overlord },
                Some(user),
                Some(Inflictor::Item(item)),
                None,
            ),
        );
        let min_bounty = item_def(item).map_or(if overlord { 250 } else { 100 }, |d| {
            d.value_int("bounty_gold")
        });
        if let Some(bounty) = self.bounty.get_mut(on) {
            let gold = bounty.gold.max.max(min_bounty);
            bounty.gold = GoldRange::exactly(gold);
        }
        self.refresh_stats_of(on);
        if let (Some(pool), Some(stats)) = (self.health.get_mut(on), self.stats.get(on)) {
            pool.hp = stats.max_hp;
        }
        true
    }

    // ── Boots of Travel 1 & 2 ────────────────────────────────────────────────

    pub(crate) fn travel_boots_tier(&self, user: Entity) -> u8 {
        let Some(bag) = self.inventory.get(user) else {
            return 0;
        };
        let mut tier = 0u8;
        for stack in bag.slots.iter().take(rules::INVENTORY_SLOTS).flatten() {
            if stack.mute > 0 {
                continue;
            }
            if stack.id == ItemId::TRAVEL_BOOTS_2 {
                return 2;
            }
            if stack.id == ItemId::TRAVEL_BOOTS {
                tier = 1;
            }
        }
        tier
    }

    pub(crate) fn travel_boots_tp_cooldown(&self, user: Entity) -> Option<u32> {
        let tier = self.travel_boots_tier(user);
        let id = match tier {
            2 => ItemId::TRAVEL_BOOTS_2,
            1 => ItemId::TRAVEL_BOOTS,
            _ => return None,
        };
        item_def(id).map(|d| d.value_ticks("tp_cooldown"))
    }

    pub(crate) fn travel_boots_channel_ticks(&self, user: Entity) -> Option<u32> {
        match self.travel_boots_tier(user) {
            2 => item_def(ItemId::TRAVEL_BOOTS_2).map(|d| d.value_ticks("tp_channel_time")),
            1 => Some(3 * rules::TICKS_PER_SECOND),
            _ => None,
        }
    }

    // ── Meteor Hammer & Starforge ────────────────────────────────────────────

    pub(crate) fn begin_meteor(
        &mut self,
        user: Entity,
        item: ItemId,
        target: Target,
        radius: i32,
        impact_hp_pct: i32,
        reach: i32,
    ) -> bool {
        let Target::Pos(at) = target else {
            return false;
        };
        let Some(from) = self.pos(user) else {
            return false;
        };
        if !self.alive(user) || !from.within(at, rules::units(reach)) {
            return false;
        }
        self.item_wave_e
            .channeling_meteors
            .retain(|c| c.caster != user);
        self.item_wave_e.channeling_meteors.push(ChannelingMeteor {
            caster: user,
            item,
            at,
            radius: bota_core::widened(radius, self.aoe_bonus_of(user)),
            impact_hp_pct,
        });
        true
    }

    pub(crate) fn break_meteor(&mut self, user: Entity) {
        self.item_wave_e
            .channeling_meteors
            .retain(|c| c.caster != user);
    }

    pub(crate) fn complete_meteor(&mut self, user: Entity) {
        let Some(pos) = self
            .item_wave_e
            .channeling_meteors
            .iter()
            .position(|c| c.caster == user)
        else {
            return;
        };
        let chan = self.item_wave_e.channeling_meteors.remove(pos);
        let Some(team) = self.team.get(user).copied() else {
            return;
        };
        let land_ticks = item_def(chan.item)
            .map_or(15, |d| d.value_ticks("land_time"))
            .max(1);
        let damage_amp_bp = self.outgoing_spell_amp_bp(Some(user), DamageKind::Magical);
        if self.item_wave_e.pending_meteors.len() >= crate::game::MAX_PENDING_METEORS {
            self.item_wave_e.pending_meteors.remove(0);
        }
        self.item_wave_e.pending_meteors.push(PendingMeteor {
            caster: user,
            team,
            item: chan.item,
            at: chan.at,
            radius: chan.radius,
            impact_hp_pct: chan.impact_hp_pct,
            land_tick: self.tick + land_ticks,
            damage_amp_bp,
        });
    }

    fn land_pending_meteors(&mut self) {
        let mut landed = Vec::new();
        let now = self.tick;
        self.item_wave_e.pending_meteors.retain(|m| {
            if now >= m.land_tick {
                landed.push(*m);
                false
            } else {
                true
            }
        });
        for meteor in landed {
            let Some(def) = item_def(meteor.item) else {
                continue;
            };
            let impact_dmg = def.value_int("impact_damage_units");
            let building_pct = def.value_int("building_damage_pct").clamp(0, 100);
            let burn_dps = def.value_int("burn_dps_units");
            let burn_slow = def.value_int("burn_slow").clamp(0, 100) as u8;
            let burn_ticks = def.value_ticks("burn_duration").max(1);
            let stun_ticks = def.value_ticks("stun_duration").max(1);
            let radius = rules::units(meteor.radius);
            let targets: Vec<(Entity, bool)> = self
                .entities
                .iter()
                .filter_map(|e| {
                    if !self.alive(e) || self.team.get(e) == Some(&meteor.team) {
                        return None;
                    }
                    let pos = self.pos(e)?;
                    if !pos.within(meteor.at, radius) {
                        return None;
                    }
                    let kind = self.kind.get(e).copied()?;
                    let kdef = kind_def(kind);
                    let stats = self.stats.get(e)?;
                    if stats.invulnerable {
                        return None;
                    }
                    if kdef.structure {
                        Some((e, true))
                    } else if kdef.struck_by_area_spells && !stats.spell_immune {
                        Some((e, false))
                    } else {
                        None
                    }
                })
                .collect();
            for (target, is_building) in targets {
                if is_building {
                    let dmg = impact_dmg * building_pct / 100;
                    if dmg > 0 {
                        self.push_wave_e_magic_hit(
                            Some(meteor.caster),
                            meteor.item,
                            target,
                            dmg,
                            meteor.damage_amp_bp,
                        );
                    }
                    self.put_modifier(
                        target,
                        Modifier::new(
                            ModifierKind::MeteorBurn {
                                dps: burn_dps,
                                slow_pct: 0,
                                building_pct: building_pct as u8,
                                since: self.tick,
                                damage_amp_bp: meteor.damage_amp_bp,
                            },
                            Some(meteor.caster),
                            Some(Inflictor::Item(meteor.item)),
                            Some(burn_ticks + 1),
                        ),
                    );
                } else {
                    let pct_dmg = if meteor.impact_hp_pct > 0 {
                        self.stats
                            .get(target)
                            .map_or(0, |s| s.max_hp.to_int() * meteor.impact_hp_pct / 100)
                    } else {
                        0
                    };
                    let total_impact = impact_dmg + pct_dmg;
                    if total_impact > 0 {
                        self.push_wave_e_magic_hit(
                            Some(meteor.caster),
                            meteor.item,
                            target,
                            total_impact,
                            meteor.damage_amp_bp,
                        );
                    }
                    self.put_modifier(
                        target,
                        Modifier::new(
                            ModifierKind::Stunned,
                            Some(meteor.caster),
                            Some(Inflictor::Item(meteor.item)),
                            Some(stun_ticks),
                        ),
                    );
                    let burn_kind = ModifierKind::MeteorBurn {
                        dps: burn_dps,
                        slow_pct: burn_slow,
                        building_pct: 100,
                        since: self.tick,
                        damage_amp_bp: meteor.damage_amp_bp,
                    };
                    self.put_modifier(
                        target,
                        Modifier::new(
                            burn_kind,
                            Some(meteor.caster),
                            Some(Inflictor::Item(meteor.item)),
                            Some(burn_ticks + 1),
                        ),
                    );
                }
            }
        }
    }

    pub(crate) fn tick_meteor_burn(&mut self, entity: Entity, modifier: Modifier) {
        let ModifierKind::MeteorBurn {
            dps,
            building_pct,
            since,
            damage_amp_bp,
            ..
        } = modifier.kind
        else {
            return;
        };
        if !self.alive(entity) {
            return;
        }
        let elapsed = self.tick.saturating_sub(since);
        if elapsed == 0 || !elapsed.is_multiple_of(rules::TICKS_PER_SECOND) {
            return;
        }
        let is_building = self
            .kind
            .get(entity)
            .is_some_and(|&k| kind_def(k).structure);
        if !is_building && self.stats.get(entity).is_some_and(|s| s.spell_immune) {
            return;
        }
        let dmg = dps * i32::from(building_pct) / 100;
        if dmg > 0 {
            let item = match modifier.inflictor {
                Some(Inflictor::Item(id)) => id,
                _ => ItemId::METEOR_HAMMER,
            };
            self.push_wave_e_magic_hit(modifier.source, item, entity, dmg, damage_amp_bp);
        }
    }

    fn push_wave_e_magic_hit(
        &mut self,
        source: Option<Entity>,
        item: ItemId,
        target: Entity,
        amount: i32,
        damage_amp_bp: i32,
    ) {
        self.hits.push_back(crate::game::Hit {
            proc: None,
            blockable_source_team: None,
            source,
            inflictor: Some(Inflictor::Item(item)),
            target,
            amount,
            kind: DamageKind::Magical,
            damage_amp_bp,
            attack: false,
            spell: true,
            striker: None,
            pierces: false,
            uphill: false,
            effect: crate::game::HitEffect::None,
            laid: crate::game::Laid::NONE,
            removal: false,
            spares: false,
            reflected: false,
            pierces_immunity: false,
            riders: crate::game::Riders::NONE,
            category: crate::game::Category::Plain,
        });
    }

    // ── Mjollnir Static Charge ───────────────────────────────────────────────

    pub(crate) fn cast_static_charge(&mut self, user: Entity, target: Target, reach: i32) -> bool {
        let on = match target {
            Target::None => user,
            Target::Unit(id) => match self.of_wire(id) {
                Some(e) => e,
                None => return false,
            },
            Target::Pos(_) => return false,
        };
        if !self.alive(user) || !self.alive(on) || self.team.get(on) != self.team.get(user) {
            return false;
        }
        let Some(kind) = self.kind.get(on).copied() else {
            return false;
        };
        if kind != UnitKind::Hero && !kind_def(kind).creep {
            return false;
        }
        if on != user && !self.within_reach(user, on, rules::units(reach)) {
            return false;
        }
        let duration = item_def(ItemId::MJOLLNIR)
            .map_or(360, |d| d.value_ticks("static_duration"))
            .max(1);
        self.put_modifier(
            on,
            Modifier::new(
                ModifierKind::StaticCharge { next_proc_tick: 0 },
                Some(user),
                Some(Inflictor::Item(ItemId::MJOLLNIR)),
                Some(duration),
            ),
        );
        true
    }

    // ── Divine Rapier ────────────────────────────────────────────────────────

    pub(crate) fn toggle_rapier(&mut self, user: Entity, slot: usize) -> bool {
        let holder = self.seat_of(user).map(|s| self.seats[s].slot);
        let Some(stack) = self
            .inventory
            .get_mut(user)
            .and_then(|bag| bag.usable_stack_mut(slot))
        else {
            return false;
        };
        if stack.id != ItemId::RAPIER || rapier_muted_for(holder, stack) {
            return false;
        }
        stack.level = if stack.level <= 1 { 2 } else { 1 };
        self.refresh_stats_of(user);
        true
    }

    pub(crate) fn drop_rapiers_on_death(&mut self, entity: Entity) {
        if !self.is_real_hero(entity) {
            return;
        }
        let Some(pos) = self.pos(entity) else {
            return;
        };
        let mut dropped = Vec::new();
        if let Some(bag) = self.inventory.get_mut(entity) {
            for slot in &mut bag.slots {
                if slot.is_some_and(|s| s.id == ItemId::RAPIER)
                    && let Some(stack) = slot.take()
                {
                    dropped.push(stack);
                }
            }
        }
        for stack in dropped {
            self.lay_loot(stack, pos);
        }
    }

    pub(crate) fn receive_rapier(&self, unit: Entity, mut stack: ItemStack) -> ItemStack {
        if stack.id != ItemId::RAPIER {
            return stack;
        }
        if stack.owner != SlotId(u8::MAX) {
            let owner_team = self
                .seats
                .iter()
                .find(|s| s.slot == stack.owner)
                .map(|s| s.team);
            let picker_team = self.team.get(unit).copied();
            if owner_team.is_some() && picker_team.is_some() && owner_team != picker_team {
                stack.owner = SlotId(u8::MAX);
            }
        }
        stack
    }

    // ── Per-Tick & On-Damage Drivers ─────────────────────────────────────────

    pub(crate) fn tick_item_wave_e(&mut self) {
        let mut ready_splits = Vec::new();
        let now = self.tick;
        self.item_wave_e.manta_splits.retain(|split| {
            if now >= split.land_tick {
                ready_splits.push(split.hero);
                false
            } else {
                true
            }
        });
        for hero in ready_splits {
            self.finish_manta_split(hero);
        }
        self.land_pending_meteors();
        self.tick_unholy_strength();
        self.tick_midas_recharges();
    }

    /// Processes damage-reactive Wave E item mechanics: Mjollnir Static Charge procs.
    pub(crate) fn on_damage_item_wave_e(&mut self, felt: &[Landed]) {
        let static_def = item_def(ItemId::MJOLLNIR);
        for blow in felt {
            if blow.removal || blow.reflected || blow.amount <= 0 {
                continue;
            }
            // Mjollnir Static Charge proc on buffed target taking >= 5 enemy damage.
            if blow.amount >= STATIC_CHARGE_MIN_DAMAGE
                && self.alive(blow.target)
                && let Some(attacker) = blow.source
                && self.team.get(attacker) != Some(&blow.side)
                && let Some(def) = static_def
                && let Some(next_proc) = self.modifiers.get(blow.target).and_then(|on_it| {
                    on_it.active().find_map(|h| match h.kind {
                        ModifierKind::StaticCharge { next_proc_tick } => Some(next_proc_tick),
                        _ => None,
                    })
                })
                && self.tick >= next_proc
            {
                let chance = def.value_int("static_chance").clamp(0, 100) as u32;
                let roll = self
                    .rng
                    .for_unit(
                        Purpose::ItemProc,
                        wire_id(blow.target),
                        (self.tick % 251) as u8,
                    )
                    .below(100);
                if roll < chance {
                    let cd = def.value_ticks("static_cooldown").max(1);
                    if let Some(on_it) = self.modifiers.get_mut(blow.target) {
                        for h in &mut on_it.0 {
                            if let ModifierKind::StaticCharge {
                                ref mut next_proc_tick,
                            } = h.kind
                            {
                                *next_proc_tick = self.tick + cd;
                            }
                        }
                    }
                    self.fire_static_charge(blow.target, attacker, blow.side, def);
                }
            }
        }
    }

    /// Dota 7.42 Starforge passive Frostfire Burn: applies a distinct 3.0s 60 DPS + 15% slow
    /// debuff (`ModifierKind::StarforgeFrostfireBurn`) when a stun inflicted by an unmuted
    /// Starforge holder expires or is removed from an enemy non-structure unit.
    pub(crate) fn on_stun_ended_starforge(&mut self, victim: Entity, stun_source: Option<Entity>) {
        let Some(source) = stun_source else {
            return;
        };
        let Some(victim_team) = self.team.get(victim).copied() else {
            return;
        };
        if !self.alive(victim)
            || self.team.get(source) == Some(&victim_team)
            || !self
                .kind
                .get(victim)
                .is_some_and(|&k| !kind_def(k).structure && kind_def(k).struck_by_area_spells)
            || self
                .stats
                .get(victim)
                .is_some_and(|s| s.spell_immune || s.invulnerable)
            || self.illusion.get(source).is_some()
        {
            return;
        }
        let carries_starforge = self.inventory.get(source).is_some_and(|bag| {
            bag.slots
                .iter()
                .take(rules::INVENTORY_SLOTS)
                .flatten()
                .any(|s| s.id == ItemId::STARFORGE && s.mute == 0)
        });
        if !carries_starforge {
            return;
        }
        let Some(def) = item_def(ItemId::STARFORGE) else {
            return;
        };
        let dur = def.value_ticks("passive_debuff_duration").max(1);
        let slow = def.value_int("slow_pct").clamp(0, 100) as u8;
        let dps = def.value_int("burn_per_second");
        let amp = self.outgoing_spell_amp_bp(Some(source), DamageKind::Magical);
        let kind = ModifierKind::StarforgeFrostfireBurn {
            dps,
            slow_pct: slow,
            since: self.tick,
            damage_amp_bp: amp,
        };
        self.put_modifier(
            victim,
            Modifier::new(
                kind,
                Some(source),
                Some(Inflictor::Item(ItemId::STARFORGE)),
                Some(dur + 1),
            ),
        );
    }

    /// Periodic 1.0s burn tick for Starforge passive Frostfire Burn.
    pub(crate) fn tick_starforge_frostfire_burn(&mut self, entity: Entity, modifier: Modifier) {
        let ModifierKind::StarforgeFrostfireBurn {
            dps,
            since,
            damage_amp_bp,
            ..
        } = modifier.kind
        else {
            return;
        };
        let since_then = self.tick.saturating_sub(since);
        if since_then == 0 || !since_then.is_multiple_of(rules::TICKS_PER_SECOND) {
            return;
        }
        if !self.alive(entity) || dps <= 0 {
            return;
        }
        self.push_wave_e_magic_hit(
            modifier.source,
            ItemId::STARFORGE,
            entity,
            dps,
            damage_amp_bp,
        );
    }

    fn fire_static_charge(
        &mut self,
        holder: Entity,
        attacker: Entity,
        holder_side: Team,
        def: &'static bota_core::ItemDef,
    ) {
        let Some(center) = self.pos(holder) else {
            return;
        };
        let max_strikes = def.value_int("static_strikes").max(1) as usize;
        let damage = def.value_int("static_damage");
        let radius = rules::units(def.value_int("static_radius"));
        let mut enemies: Vec<(Entity, i64)> = self
            .entities
            .iter()
            .filter_map(|e| {
                if !self.alive(e) || self.team.get(e) == Some(&holder_side) {
                    return None;
                }
                let kind = self.kind.get(e).copied()?;
                if !kind_def(kind).struck_by_area_spells {
                    return None;
                }
                let stats = self.stats.get(e)?;
                if stats.invulnerable || stats.spell_immune {
                    return None;
                }
                let pos = self.pos(e)?;
                if !pos.within(center, radius) {
                    return None;
                }
                // Prioritize the triggering attacker first, then nearest enemies.
                let key = if e == attacker {
                    -1
                } else {
                    dist_sq(center, pos)
                };
                Some((e, key))
            })
            .collect();
        enemies.sort_by_key(|&(_, d)| d);
        let caster = self
            .modifiers
            .get(holder)
            .and_then(|m| {
                m.active().find_map(|h| {
                    matches!(h.kind, ModifierKind::StaticCharge { .. }).then_some(h.source)
                })
            })
            .flatten()
            .unwrap_or(holder);
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
        for (target, _) in enemies.into_iter().take(max_strikes) {
            self.push_wave_e_magic_hit(Some(caster), ItemId::MJOLLNIR, target, damage, amp);
        }
    }
}
