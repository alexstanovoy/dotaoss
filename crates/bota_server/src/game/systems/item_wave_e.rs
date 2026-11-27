//! Item Wave E server mechanics: Manta Style, Armlet of Mordiggian, Berserker's Sabatons,
//! Aeon Disk, Hand of Midas, Helm of the Dominator / Overlord, Boots of Travel 1 & 2,
//! Meteor Hammer, Starforge, Mjollnir Static Charge, and Divine Rapier.

use bota_core::{GoldRange, ItemPotency, ModifierKind, item_def, kind_def, rules};
use bota_proto::{DamageKind, Fixed, Inflictor, ItemId, SlotId, Target, Team, UnitKind, Vec2};

use crate::game::{
    AeonProcCount, ChannelingMeteor, Entity, GoldPool, ItemStack, Landed, MantaIllusion,
    MantaSplit, Modifier, PendingMeteor, Purpose, UnitOrder, World, wire_id,
};

use super::illusion::{IllusionLifetime, IllusionSpec};

/// Armlet / Berserker's Sabatons strength ramp duration: `0.6s` = `18` ticks at 30 Hz.
pub(crate) const UNHOLY_RAMP_TICKS: u8 = 18;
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

fn is_domination_helm(item: ItemId) -> bool {
    matches!(
        item,
        ItemId::HELM_OF_THE_DOMINATOR | ItemId::HELM_OF_THE_OVERLORD
    )
}

impl World {
    pub(crate) fn begin_manta(&mut self, hero: Entity) -> bool {
        if !self.alive(hero) || self.hero.get(hero).is_none() {
            return false;
        }
        let Some(def) = item_def(ItemId::MANTA) else {
            return false;
        };
        let invuln_ticks = def.value_ticks("invuln_duration").max(1);
        // The split begins with a basic dispel and a full disjoint.
        self.dispel(
            hero,
            crate::game::Dispel::Debuffs,
            crate::game::DispelPower::Basic,
        );
        let relocated = self.pos(hero).and_then(|at| {
            self.relocate_unit(
                hero,
                at,
                crate::game::RelocateSpec {
                    disjoint: true,
                    ..Default::default()
                },
            )
            .landing()
        });
        if relocated.is_none() {
            self.disjoint(hero);
        }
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
        self.put_item_modifier(
            hero,
            ItemId::MANTA,
            hero,
            ModifierKind::MantaPhase,
            invuln_ticks,
        );
        self.item_wave_e
            .manta_splits
            .retain(|split| split.hero != hero);
        self.item_wave_e.manta_splits.push(MantaSplit {
            hero,
            land_tick: self.tick + invuln_ticks,
        });
        self.ensure_stats(hero);
        true
    }

    fn finish_manta_split(&mut self, hero: Entity) {
        if !self.alive(hero) {
            return;
        }
        let (Some(def), Some(from)) = (item_def(ItemId::MANTA), self.transform.get(hero).copied())
        else {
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
        for nth in 0..count {
            let pos = self.illusion_ring_pos(hero, from, nth, count);
            if let Some(illusion) = self.spawn_illusion(IllusionSpec {
                owner: hero,
                template_unit: hero,
                pos,
                facing: from.facing,
                dealt_bp,
                taken_bp,
                item_potency: ItemPotency::from_percent(potency_pct),
                inflictor: Some(Inflictor::Item(ItemId::MANTA)),
                lifetime: IllusionLifetime::OnIllusion(duration_ticks),
                bounty_override: None,
                copy_hp_mana: false,
            }) {
                self.item_wave_e.manta_illusions.push(MantaIllusion {
                    owner: hero,
                    illusion,
                });
            }
        }
        self.call_off_aims_at(hero);
        self.settle();
    }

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
            let hp_before = self.health.get(user).map_or(Fixed::ONE, |h| h.hp);
            self.remove_modifiers_where(user, crate::game::RemovalReason::Replaced, |h| {
                matches!(h.kind, ModifierKind::UnholyStrength { .. })
            });
            if let Some(stack) = self
                .inventory
                .get_mut(user)
                .and_then(|bag| bag.usable_stack_mut(slot))
            {
                stack.active = false;
            }
            let str_lost = unholy_strength_bonus_str(held_item, ramp_ticks);
            let hp_lost = Fixed::from_int(bota_core::strength_health(str_lost));
            self.ensure_stats(user);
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
        self.put_item_modifier(
            user,
            item,
            user,
            ModifierKind::UnholyStrength {
                item,
                ramp_ticks: 0,
                since: self.tick,
            },
            None,
        );
        self.ensure_stats(user);
        true
    }

    pub(crate) fn unholy_strength_off_on_death(&mut self, entity: Entity) {
        self.remove_modifiers_where(entity, crate::game::RemovalReason::Teardown, |h| {
            matches!(h.kind, ModifierKind::UnholyStrength { .. })
        });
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
                && self
                    .active_item_stacks(entity)
                    .any(|(_, stack)| stack.id == item);
            if !still_held {
                self.remove_modifiers_where(entity, crate::game::RemovalReason::Replaced, |h| {
                    matches!(h.kind, ModifierKind::UnholyStrength { .. })
                });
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
                self.ensure_stats(entity);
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
        self.put_item_modifier(
            hero,
            ItemId::AEON_DISK,
            hero,
            ModifierKind::ComboBreaker,
            buff_ticks,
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
                .map(|levels| levels[proc_idx.min(levels.len() - 1)].secs().ticks())
                .unwrap_or(def.cooldown);
            self.cooldown_after_rate(hero, base)
        };
        if let Some(bag) = self.inventory.get_mut(hero) {
            for stack in bag.every_stack_mut() {
                if stack.id == ItemId::AEON_DISK {
                    stack.cooldown = stack.cooldown.max(cd_ticks);
                }
            }
        }
        self.ensure_stats(hero);
    }

    /// Transmute: an enemy creep that is no ancient and no other player's dominated unit
    /// (build 6997: Midas keeps its charge against an enemy's dominated Kobold).
    pub(crate) fn cast_transmute(&mut self, user: Entity, target: Target, reach: i32) -> bool {
        let Some(on) = self.item_enemy_creep(user, target, reach, |_, on| {
            // Oracle B17: Midas takes no creep a player controls, a dominated or persuaded one.
            !self.is_ancient_neutral(on)
                && self.owner_seat_of(on).is_none()
                && !self.is_dominated(on)
        }) else {
            return false;
        };
        self.settle_transmute(user, on);
        true
    }

    /// Dota 7.42a build 6997 oracle: Batch 16 Hand of Midas (B16:36–41), B17:214 / B17:225.
    fn settle_transmute(&mut self, user: Entity, victim: Entity) {
        let creep_xp = self.bounty.get_mut(victim).map_or(0, |bounty| {
            bounty.gold = GoldRange::ZERO;
            bounty.team = 0;
            bounty.bonus = 0;
            std::mem::take(&mut bounty.xp)
        });
        let neutral = self.team.get(victim) == Some(&Team::Neutral);
        let camp = self.camp_home.get(victim).and_then(|home| home.camp);
        self.kill_by_hp_removal(user, victim);
        if neutral {
            self.award_transmute_madstone(user, camp);
        }
        if let Some(seat) = self.combat_seat_of(user) {
            let gold =
                item_def(ItemId::HAND_OF_MIDAS).map_or(160, |def| def.value_int("bonus_gold"));
            self.award_gold(seat, gold, GoldPool::Unreliable);
            if creep_xp > 0 {
                let mut events = Vec::new();
                self.grant_xp(seat, creep_xp, &mut events);
                self.events.extend(events);
            }
        }
    }

    fn is_ancient_neutral(&self, entity: Entity) -> bool {
        self.def.get(entity).is_some_and(|d| d.0.ancient)
    }

    pub(crate) fn cast_dominate(
        &mut self,
        user: Entity,
        item: ItemId,
        overlord: bool,
        target: Target,
        reach: i32,
    ) -> bool {
        let Some(side) = self.team.get(user).copied() else {
            return false;
        };
        let Some(slot) = self.owner_seat_of(user) else {
            return false;
        };
        let Some(def) = item_def(item) else {
            return false;
        };
        let eligible =
            |kind, on| kind != UnitKind::CreepSiege && (overlord || !self.is_ancient_neutral(on));
        let Some(on) = self.item_enemy_creep(user, target, reach, eligible) else {
            return false;
        };
        self.remove_helm_creeps(slot, Some(on), None);
        self.pay_dominate_bounty(user, on, def.value_int("bounty_pct"));
        self.capture_camp_member(on, user);
        self.set_team(on, side);
        self.owner.insert(on, slot);
        self.neutral_ai.remove(on);
        self.lane_ai.remove(on);
        self.target.remove(on);
        self.remove_modifiers_where(on, crate::game::RemovalReason::Replaced, |held| {
            matches!(held.kind, ModifierKind::Dominated { .. })
        });
        self.set_order(on, UnitOrder::Stand);
        self.call_off_aims(on, |team| team == side);
        self.put_item_modifier(user, item, on, ModifierKind::Dominated { overlord }, None);
        let rank_bonus = def.value_int("creep_ability_level_increase").clamp(0, 4) as u8;
        if rank_bonus > 0
            && let Some(book) = self.abilities.get_mut(on)
        {
            for slot in &mut book.slots {
                if slot.level > 0 {
                    slot.level = slot.level.saturating_add(rank_bonus).min(4);
                }
            }
        }
        if let Some(bounty) = self.bounty.get_mut(on) {
            let gold = bounty.gold.max.max(def.value_int("bounty_gold"));
            bounty.gold = GoldRange::exactly(gold);
        }
        self.on_creep_dominated_chen(user, on);
        self.ensure_stats(on);
        if let (Some(pool), Some(stats)) = (self.health.get_mut(on), self.stats.get(on)) {
            pool.hp = stats.max_hp;
        }
        true
    }

    fn pay_dominate_bounty(&mut self, user: Entity, creep: Entity, percent: i32) {
        let Some(seat) = self.combat_seat_of(user) else {
            return;
        };
        let Some(bounty) = self.bounty.get(creep) else {
            return;
        };
        let xp = bounty.xp * percent / 100;
        let gold = self.roll_gold_times(bounty.gold, 1) * percent / 100;
        if gold > 0 {
            self.award_gold(seat, gold, GoldPool::Unreliable);
        }
        if xp > 0 {
            let mut events = Vec::new();
            self.grant_xp(seat, xp, &mut events);
            self.events.extend(events);
        }
    }

    fn helm_control(&self, unit: Entity) -> Option<(Entity, ItemId)> {
        self.modifiers.get(unit)?.active().find_map(|held| {
            let Some(Inflictor::Item(item)) = held.inflictor else {
                return None;
            };
            let source = held.source?;
            (matches!(held.kind, ModifierKind::Dominated { .. }) && is_domination_helm(item))
                .then_some((source, item))
        })
    }

    fn remove_helm_creeps(&mut self, owner: SlotId, keep: Option<Entity>, sold: Option<ItemId>) {
        let doomed: Vec<_> = self
            .entities
            .iter()
            .filter(|&entity| {
                Some(entity) != keep
                    && self.owner.get(entity) == Some(&owner)
                    && self
                        .helm_control(entity)
                        .is_some_and(|(_, item)| sold.is_none_or(|sold| sold == item))
            })
            .collect();
        for unit in doomed {
            self.kill_by_hp_removal_from(None, unit);
        }
    }

    pub(super) fn on_helm_sold(&mut self, owner: SlotId, item: ItemId) {
        if is_domination_helm(item) {
            self.remove_helm_creeps(owner, None, Some(item));
        }
    }

    /// Puts the controlling Helm on its damage lock after hostile hero damage to its creep.
    pub fn on_helm_creep_damage(&mut self, hit: &Landed) {
        if hit.amount <= 0 || hit.removal {
            return;
        }
        let hostile_hero = hit.source.is_some_and(|source| {
            self.is_non_illusion_hero(source) && self.team.get(source) != self.team.get(hit.target)
        });
        if !hostile_hero {
            return;
        }
        let Some((controller, item)) = self.helm_control(hit.target) else {
            return;
        };
        let wait = item_def(item).map_or(0, |def| def.value_ticks("creep_damage_taken_cooldown"));
        if let Some(bag) = self.inventory.get_mut(controller) {
            for stack in bag.every_stack_mut().filter(|stack| stack.id == item) {
                stack.cooldown = stack.cooldown.max(wait);
            }
        }
    }

    /// Whether a unit is held by a dominating modifier (Helm of the Dominator, Enchant).
    fn is_dominated(&self, unit: Entity) -> bool {
        self.modifiers.get(unit).is_some_and(|on_it| {
            on_it
                .active()
                .any(|held| matches!(held.kind, ModifierKind::Dominated { .. }))
        })
    }

    fn item_enemy_creep(
        &self,
        user: Entity,
        target: Target,
        reach: i32,
        eligible: impl Fn(UnitKind, Entity) -> bool,
    ) -> Option<Entity> {
        let on = self.item_unit_target(target)?;
        if !self.alive(user)
            || !self.alive(on)
            || !self.can_see_of(user, on)
            || self.team.get(on) == self.team.get(user)
        {
            return None;
        }
        let kind = *self.kind.get(on)?;
        (kind_def(kind).creep
            && !matches!(kind, UnitKind::Roshan | UnitKind::Tormentor)
            && !self.is_crystal_clone_entity(on)
            && !self.item_excluded_creep_hero(on)
            && !self
                .stats
                .get(on)
                .is_some_and(|stats| stats.invulnerable || stats.out_of_world)
            && eligible(kind, on)
            && self.item_in_reach(user, on, reach))
        .then_some(on)
    }

    fn item_excluded_creep_hero(&self, unit: Entity) -> bool {
        use bota_core::heroes::{
            BREWLING_UNITS, SPIRIT_BEAR_UNIT, VISAGE_FAMILIAR_UNITS, WARLOCK_GOLEM_SCEPTER_UNITS,
            WARLOCK_GOLEM_UNITS, elder_titan::ASTRAL_SPIRIT_UNIT,
        };
        self.def.get(unit).is_some_and(|def| {
            [&SPIRIT_BEAR_UNIT, &ASTRAL_SPIRIT_UNIT]
                .into_iter()
                .chain(BREWLING_UNITS.iter().flatten())
                .chain(VISAGE_FAMILIAR_UNITS.iter())
                .chain(WARLOCK_GOLEM_UNITS.iter())
                .chain(WARLOCK_GOLEM_SCEPTER_UNITS.iter())
                .any(|excluded| def.0 == excluded)
        })
    }

    pub(crate) fn travel_boots_tier(&self, user: Entity) -> u8 {
        self.active_item_stacks(user)
            .map(|(_, stack)| bota_core::travel_boots_level(stack.id))
            .max()
            .unwrap_or(0)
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
        self.break_meteor(user);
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
        let damage_amp_bp = self.item_magic_amp(user);
        self.register_owned_record(PendingMeteor {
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
        let now = self.tick;
        let landed = self
            .owned_effects
            .records
            .pending_meteors
            .extract(|meteor| now >= meteor.land_tick);
        for meteor in landed {
            self.land_meteor(meteor);
        }
    }

    fn land_meteor(&mut self, meteor: PendingMeteor) {
        let Some(def) = item_def(meteor.item) else {
            return;
        };
        let impact = def.value_int("impact_damage_units");
        let building_pct = def.value_int("building_damage_pct").clamp(0, 100);
        let dps = def.value_int("burn_dps_units");
        let slow = def.value_int("burn_slow").clamp(0, 100) as u8;
        let burn_ticks = def.value_ticks("burn_duration").max(1);
        let stun_ticks = def.value_ticks("stun_duration").max(1);
        let targets: Vec<_> = self
            .item_foes_at(meteor.team, meteor.at, rules::units(meteor.radius))
            .filter_map(|on| {
                let kind = kind_def(*self.kind.get(on)?);
                let stats = self.stats.get(on)?;
                (!stats.invulnerable
                    && (kind.structure || (kind.struck_by_area_spells && !stats.spell_immune)))
                    .then_some((on, kind.structure))
            })
            .collect();
        for (on, building) in targets {
            let (damage, slow_pct, burn_pct) = if building {
                (impact * building_pct / 100, 0, building_pct as u8)
            } else {
                let pct_damage = if meteor.impact_hp_pct > 0 {
                    self.stats
                        .get(on)
                        .map_or(0, |s| s.max_hp.to_int() * meteor.impact_hp_pct / 100)
                } else {
                    0
                };
                (impact + pct_damage, slow, 100)
            };
            self.push_item_magic_hit(meteor.caster, meteor.item, on, damage, meteor.damage_amp_bp);
            if !building {
                self.put_item_modifier(
                    meteor.caster,
                    meteor.item,
                    on,
                    ModifierKind::Stunned,
                    stun_ticks,
                );
            }
            let burn = ModifierKind::MeteorBurn {
                dps,
                slow_pct,
                building_pct: burn_pct,
                since: self.tick,
                damage_amp_bp: meteor.damage_amp_bp,
            };
            self.put_item_modifier(meteor.caster, meteor.item, on, burn, burn_ticks + 1);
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
            self.push_hit_with_amp(
                modifier.source,
                entity,
                dmg,
                DamageKind::Magical,
                damage_amp_bp,
                Some(Inflictor::Item(item)),
            );
        }
    }

    pub(crate) fn cast_static_charge(&mut self, user: Entity, target: Target, reach: i32) -> bool {
        let Some(on) = self.item_unit_or_self(user, target) else {
            return false;
        };
        if !self.alive(user) || !self.alive(on) || !self.item_ally_in_reach(user, on, reach) {
            return false;
        }
        let Some(kind) = self.kind.get(on).copied() else {
            return false;
        };
        if kind != UnitKind::Hero && !kind_def(kind).creep {
            return false;
        }
        let duration = item_def(ItemId::MJOLLNIR)
            .map_or(360, |d| d.value_ticks("static_duration"))
            .max(1);
        self.put_item_modifier(
            user,
            ItemId::MJOLLNIR,
            on,
            ModifierKind::StaticCharge { next_proc_tick: 0 },
            duration,
        );
        true
    }

    pub(crate) fn toggle_rapier(&mut self, user: Entity, slot: usize) -> bool {
        let holder = self.owner.get(user).copied();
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
        self.ensure_stats(user);
        true
    }

    pub(crate) fn drop_rapiers_on_death(&mut self, entity: Entity) {
        if !self.drops_owned_items(entity) {
            return;
        }
        debug_assert!(
            self.inventory_role.get(entity).is_none() || self.inventory.contains(entity),
            "a body whose bag drops on death still holds it when it falls"
        );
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
        if !self
            .active_item_stacks(source)
            .any(|(_, stack)| stack.id == ItemId::STARFORGE)
        {
            return;
        }
        let Some(def) = item_def(ItemId::STARFORGE) else {
            return;
        };
        let dur = def.value_ticks("passive_debuff_duration").max(1);
        let slow = def.value_int("slow_pct").clamp(0, 100) as u8;
        let dps = def.value_int("burn_per_second");
        let amp = self.item_magic_amp(source);
        let kind = ModifierKind::StarforgeFrostfireBurn {
            dps,
            slow_pct: slow,
            since: self.tick,
            damage_amp_bp: amp,
        };
        self.put_item_modifier(source, ItemId::STARFORGE, victim, kind, dur + 1);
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
        self.push_hit_with_amp(
            modifier.source,
            entity,
            dps,
            DamageKind::Magical,
            damage_amp_bp,
            Some(Inflictor::Item(ItemId::STARFORGE)),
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
            .item_foes_at(holder_side, center, radius)
            .filter_map(|e| {
                let kind = self.kind.get(e).copied()?;
                if !kind_def(kind).struck_by_area_spells {
                    return None;
                }
                let stats = self.stats.get(e)?;
                if stats.invulnerable || stats.spell_immune {
                    return None;
                }
                let pos = self.pos(e)?;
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
        let amp = self.item_magic_amp(caster);
        for (target, _) in enemies.into_iter().take(max_strikes) {
            self.push_item_magic_hit(caster, ItemId::MJOLLNIR, target, damage, amp);
        }
    }
}
