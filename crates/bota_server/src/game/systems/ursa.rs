//! Ursa (`npc_dota_hero_ursa`) abilities: Earthshock, Overpower, Fury Swipes,
//! Maul (innate), and Enrage.

use bota_core::heroes::ursa::data::{
    URSA_EARTHSHOCK, URSA_ENRAGE, URSA_FURY_SWIPES, URSA_OVERPOWER,
};
use bota_core::{
    Dispel as CoreDispel, ModFlags, ModifierKind as Mk, StatDelta, point_ahead, rules,
};
use bota_proto::{AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, UnitKind, Vec2};

use super::ground_wave::unit_dir_milli;
use crate::engine::{Entity, Fnv, Specimen, StateHash};
use crate::game::carriers::Carrier;
use crate::game::{CooldownAdjust, Dispel, DispelPower, Missed, RemovalReason, World};

/// Per-unit Earthshock charge tracker (active only when L25R `+2 Earthshock Charges` is learned).
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct EarthshockCharges {
    pub unit: Entity,
    pub charges: u8,
    pub restore_ticks: u16,
}

/// Match-scoped Earthshock charge table; emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen)]
pub struct EarthshockChargeTable(pub Vec<EarthshockCharges>);

impl EarthshockChargeTable {
    pub fn is_idle(&self) -> bool {
        let Self(entries) = self;
        entries.is_empty()
    }
}

impl StateHash for EarthshockChargeTable {
    fn state_hash(&self, h: &mut Fnv) {
        if !self.0.is_empty() {
            self.0.state_hash(h);
        }
    }
}

impl World {
    /// Q — Earthshock: hops forward `hop_distance` over `hop_duration`, then slams on landing
    /// for AoE Magical damage, slow, and Shard Fury Swipes stacks. Supports L25R 2-charge talent.
    pub(crate) fn cast_earthshock(&mut self, caster: Entity, lvl: usize) -> Option<CooldownAdjust> {
        if !self.alive(caster) || self.rooted(caster) || self.leashed(caster) {
            return None;
        }
        let origin = self.pos(caster)?;
        let facing = self.transform.get(caster)?.facing;
        let max_charges = self.ab_int(caster, &URSA_EARTHSHOCK, "AbilityCharges", lvl);
        let adjust = if max_charges > 0 {
            let max_c = max_charges.clamp(1, i32::from(u8::MAX)) as u8;
            let raw_restore =
                self.ab_ticks(caster, &URSA_EARTHSHOCK, "AbilityChargeRestoreTime", lvl);
            let restore = self
                .cooldown_after_rate(caster, raw_restore)
                .clamp(1, u32::from(u16::MAX)) as u16;
            let raw_cast_cd = self.ab_ticks(caster, &URSA_EARTHSHOCK, "AbilityCooldown", lvl);
            let cast_cd = self.cooldown_after_rate(caster, raw_cast_cd);
            let slot_cd = self.spend_earthshock_charge(caster, max_c, restore, cast_cd)?;
            CooldownAdjust::Set(slot_cd)
        } else {
            CooldownAdjust::None
        };
        let hop_dist = self
            .ab_int(caster, &URSA_EARTHSHOCK, "hop_distance", lvl)
            .clamp(0, i32::from(u16::MAX)) as u16;
        let hop_ticks = self
            .ab_ticks(caster, &URSA_EARTHSHOCK, "hop_duration", lvl)
            .clamp(1, u32::from(u8::MAX)) as u8;
        let ahead = point_ahead(origin, facing, rules::units(1000));
        let (dir_x_milli, dir_y_milli, _) = unit_dir_milli(origin, ahead, facing);
        self.apply_ability_mod(
            caster,
            Mk::EarthshockHop {
                dir_x_milli: dir_x_milli as i16,
                dir_y_milli: dir_y_milli as i16,
                distance: hop_dist,
                total_ticks: hop_ticks,
                step_done: 0,
                level: lvl as u8,
            },
            Some(caster),
            Ab::EARTHSHOCK,
            Some(u32::from(hop_ticks).saturating_add(1)),
        );
        self.forget_walk(caster);
        Some(adjust)
    }

    fn spend_earthshock_charge(
        &mut self,
        unit: Entity,
        max_c: u8,
        restore: u16,
        cast_cd: u32,
    ) -> Option<u32> {
        let pos = self
            .earthshock_charges
            .0
            .iter()
            .position(|c| c.unit == unit)
            .unwrap_or_else(|| {
                self.earthshock_charges.0.push(EarthshockCharges {
                    unit,
                    charges: max_c,
                    restore_ticks: 0,
                });
                self.earthshock_charges.0.len() - 1
            });
        let entry = &mut self.earthshock_charges.0[pos];
        if entry.charges == 0 {
            return None;
        }
        entry.charges -= 1;
        if entry.restore_ticks == 0 {
            entry.restore_ticks = restore;
        }
        if entry.charges > 0 {
            Some(cast_cd)
        } else {
            Some(u32::from(entry.restore_ticks))
        }
    }

    /// Refreshes L25R Earthshock ability charges to full (called by `refresh_cooldowns`).
    pub(crate) fn refresh_earthshock_charges(&mut self, unit: Entity) {
        let es_lvl = self.carried_level(unit, Ab::EARTHSHOCK);
        let max_c = if es_lvl > 0 {
            self.ab_int(
                unit,
                &URSA_EARTHSHOCK,
                "AbilityCharges",
                usize::from(es_lvl - 1),
            )
            .clamp(0, i32::from(u8::MAX)) as u8
        } else {
            0
        };
        for entry in &mut self.earthshock_charges.0 {
            if entry.unit == unit {
                entry.charges = max_c;
                entry.restore_ticks = 0;
            }
        }
    }

    fn land_earthshock(&mut self, caster: Entity, lvl: usize) {
        let Some(origin) = self.pos(caster).filter(|_| self.alive(caster)) else {
            return;
        };
        let radius = self.ab_int(caster, &URSA_EARTHSHOCK, "shock_radius", lvl);
        let damage = self.ab_int(caster, &URSA_EARTHSHOCK, "AbilityDamage", lvl);
        let slow_pct = self.ab_int(caster, &URSA_EARTHSHOCK, "movement_slow", lvl);
        let slow_ticks = self.ab_ticks(caster, &URSA_EARTHSHOCK, "AbilityDuration", lvl);
        let shard_swipes = self.ab_int(caster, &URSA_EARTHSHOCK, "fury_swipe_stacks_on_hit", lvl);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);
        let slow_mod = Mk::StatMod {
            effect: Ef::EARTHSHOCK_SLOW,
            dispel: CoreDispel::Basic,
            stackable: false,
            delta: StatDelta {
                move_speed_pct: slow_pct as i16,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
        let has_swipes = self.carried_level(caster, Ab::FURY_SWIPES) > 0;
        for enemy in self.enemy_area_targets(caster, origin, radius, true) {
            self.push_spell_hit(
                Some(caster),
                Ab::EARTHSHOCK,
                enemy,
                damage,
                Dk::Magical,
                amp,
            );
            if !self.is_debuff_immune(enemy) && slow_ticks > 0 {
                self.apply_ability_mod(
                    enemy,
                    slow_mod,
                    Some(caster),
                    Ab::EARTHSHOCK,
                    Some(slow_ticks),
                );
                self.refresh_stats_of(enemy);
            }
            if shard_swipes > 0 && has_swipes && self.proc_target(caster, enemy) {
                self.apply_fury_swipes_stacks(caster, enemy, shard_swipes as u16);
            }
        }
    }

    /// W — Overpower: grants fixed-charge max attack speed (+400) and 25% slow resistance for 20s.
    pub(crate) fn cast_overpower(&mut self, caster: Entity, lvl: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let max_attacks = self
            .ab_int(caster, &URSA_OVERPOWER, "max_attacks", lvl)
            .clamp(1, i32::from(u16::MAX)) as u16;
        let dur = self.ab_ticks(caster, &URSA_OVERPOWER, "AbilityDuration", lvl);
        self.apply_ability_mod(
            caster,
            Mk::Stacks {
                effect: Ef::OVERPOWER,
                dispel: CoreDispel::Basic,
                stacks: max_attacks,
                max_stacks: max_attacks,
                per_stack: StatDelta::ZERO,
            },
            Some(caster),
            Ab::OVERPOWER,
            Some(dur),
        );
        self.refresh_stats_of(caster);
        true
    }

    /// Decrements 1 Overpower strike charge from `attacker`, removing the buff when depleted.
    fn consume_overpower_charge(&mut self, attacker: Entity) {
        let remaining = self.modifiers.get_mut(attacker).and_then(|m| {
            m.0.iter_mut().find_map(|h| match &mut h.kind {
                Mk::Stacks {
                    effect: Ef::OVERPOWER,
                    stacks,
                    ..
                } if *stacks > 0 => {
                    *stacks -= 1;
                    Some(*stacks)
                }
                _ => None,
            })
        });
        if remaining == Some(0) {
            self.remove_modifiers_where(attacker, RemovalReason::Consumed, |h| {
                h.kind.effect_id() == Ef::OVERPOWER
            });
            self.refresh_stats_of(attacker);
        }
    }

    /// Consumes an Overpower charge when an attack misses (evasion, blind, uphill).
    pub(crate) fn on_attack_missed_ursa(&mut self, missed: &[Missed]) {
        for miss in missed {
            if let Some(attacker) = miss.source
                && self.entities.contains(attacker)
            {
                self.consume_overpower_charge(attacker);
            }
        }
    }

    /// Computes Fury Swipes bonus physical attack damage riding directly on `attacker`'s strike
    /// against `target`. While Broken, does NOT count a new stack, but STILL deals bonus damage
    /// from existing stacks on `target` (Dota 7.42 VPK Note0/Note1).
    pub(crate) fn fury_swipes_bonus_damage(&self, attacker: Entity, target: Entity) -> i32 {
        let fs_level = self.carried_level(attacker, Ab::FURY_SWIPES);
        if fs_level == 0 || self.wears_illusion(attacker) || !self.proc_target(attacker, target) {
            return 0;
        }
        let prev = self
            .modifiers
            .get(target)
            .and_then(|m| {
                m.active().find_map(|h| match h.kind {
                    Mk::Stacks {
                        effect: Ef::FURY_SWIPES,
                        stacks,
                        ..
                    } => Some(stacks),
                    _ => None,
                })
            })
            .unwrap_or(0);
        let effective = if self.broken(attacker) {
            prev
        } else {
            prev.saturating_add(1)
        };
        if effective == 0 {
            return 0;
        }
        let per_stack = self.ab_int(
            attacker,
            &URSA_FURY_SWIPES,
            "damage_per_stack",
            usize::from(fs_level - 1),
        );
        (i64::from(effective) * i64::from(per_stack)).clamp(0, i64::from(i32::MAX)) as i32
    }

    /// Applies `add` Fury Swipes stacks from `caster` to `target` (piercing Debuff Immunity,
    /// undispellable, using `bonus_reset_time_roshan` against Roshan) and returns the new stack
    /// count.
    pub(crate) fn apply_fury_swipes_stacks(
        &mut self,
        caster: Entity,
        target: Entity,
        add: u16,
    ) -> u16 {
        let fs_level = self.carried_level(caster, Ab::FURY_SWIPES);
        if fs_level == 0 || add == 0 || !self.alive(target) {
            return 0;
        }
        let lvl = usize::from(fs_level - 1);
        let dur = if self.kind.get(target) == Some(&UnitKind::Roshan) {
            self.ab_ticks(caster, &URSA_FURY_SWIPES, "bonus_reset_time_roshan", lvl)
        } else {
            self.ab_ticks(caster, &URSA_FURY_SWIPES, "bonus_reset_time", lvl)
        };
        let prev = self
            .modifiers
            .get(target)
            .and_then(|m| {
                m.active().find_map(|h| match h.kind {
                    Mk::Stacks {
                        effect: Ef::FURY_SWIPES,
                        stacks,
                        ..
                    } => Some(stacks),
                    _ => None,
                })
            })
            .unwrap_or(0);
        let next = prev.saturating_add(add);
        self.apply_ability_mod(
            target,
            Mk::Stacks {
                effect: Ef::FURY_SWIPES,
                dispel: CoreDispel::No,
                stacks: next,
                max_stacks: u16::MAX,
                per_stack: StatDelta::ZERO,
            },
            Some(caster),
            Ab::FURY_SWIPES,
            Some(dur.max(1)),
        );
        next
    }

    /// Attack-landed hook for Ursa: consumes 1 Overpower charge and applies/refreshes a Fury
    /// Swipes stack (disabled by Break and on illusions; damage itself rides on the strike).
    pub(crate) fn on_attack_landed_ursa(&mut self, attacker: Entity, target: Entity) {
        self.consume_overpower_charge(attacker);

        if self.carried_level(attacker, Ab::FURY_SWIPES) == 0
            || self.broken(attacker)
            || self.wears_illusion(attacker)
            || !self.proc_target(attacker, target)
        {
            return;
        }
        self.apply_fury_swipes_stacks(attacker, target, 1);
    }

    /// R — Enrage: applies a Strong Dispel and grants incoming damage reduction and status
    /// resistance. With Aghanim's Scepter, castable while stunned with reduced cooldown.
    pub(crate) fn cast_ursa_enrage(&mut self, caster: Entity, lvl: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        self.dispel(caster, Dispel::Debuffs, DispelPower::Strong);
        let dmg_red = self.ab_int(caster, &URSA_ENRAGE, "damage_reduction", lvl);
        let status_res = self.ab_int(caster, &URSA_ENRAGE, "status_resistance", lvl);
        let dur = self.ab_ticks(caster, &URSA_ENRAGE, "duration", lvl);
        self.apply_ability_mod(
            caster,
            Mk::StatMod {
                effect: Ef::URSA_ENRAGE,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta {
                    incoming_damage_pct: -(dmg_red as i16),
                    status_resist_pct: status_res as i16,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
            },
            Some(caster),
            Ab::URSA_ENRAGE,
            Some(dur),
        );
        self.refresh_stats_of(caster);
        true
    }

    /// Per-tick Ursa update: advances Earthshock forward hops (interrupted by stun/cyclone/banish,
    /// slamming on landing) and restores L25R Earthshock ability charges.
    pub(crate) fn tick_ursa(&mut self) {
        self.tick_earthshock_charges();
        // 2. Advance active Earthshock forward hops.
        let mut landed: Vec<(Entity, usize)> = Vec::new();
        let mut interrupted: Vec<Entity> = Vec::new();
        let entities = self.snapshot_carrier(Carrier::Effect(Ef::EARTHSHOCK_MOVE), self.backwards);
        for unit in entities.iter().copied() {
            if !self.alive(unit) {
                continue;
            }
            let has_hop = self.modifiers.get(unit).is_some_and(|m| {
                m.active()
                    .any(|h| matches!(h.kind, Mk::EarthshockHop { .. }))
            });
            if !has_hop {
                continue;
            }
            if self.held(unit) || self.is_cycloned(unit) || self.is_out_of_world(unit) {
                interrupted.push(unit);
                continue;
            }
            let hop = self.step_earthshock_hop(unit);
            if let Some((dx, dy, step, done, lvl)) = hop {
                if step > 0
                    && let Some(t) = self.transform.get_mut(unit)
                {
                    let delta = Vec2 {
                        x: Fixed::from_ratio(i32::from(dx) * step, 1000),
                        y: Fixed::from_ratio(i32::from(dy) * step, 1000),
                    };
                    t.pos = bota_core::clamp_to_map(t.pos + delta);
                }
                if done {
                    landed.push((unit, lvl));
                }
            }
        }
        self.recycle_entity_snapshot(entities);
        for unit in interrupted {
            self.remove_modifiers_where(unit, RemovalReason::Replaced, |h| {
                matches!(h.kind, Mk::EarthshockHop { .. })
            });
        }
        for (unit, lvl) in landed {
            self.remove_modifiers_where(unit, RemovalReason::Consumed, |h| {
                matches!(h.kind, Mk::EarthshockHop { .. })
            });
            self.land_earthshock(unit, lvl);
        }
    }

    fn step_earthshock_hop(&mut self, unit: Entity) -> Option<(i16, i16, i32, bool, usize)> {
        self.modifiers.get_mut(unit).and_then(|m| {
            m.0.iter_mut().find_map(|h| match &mut h.kind {
                Mk::EarthshockHop {
                    dir_x_milli,
                    dir_y_milli,
                    distance,
                    total_ticks,
                    step_done,
                    level,
                } => {
                    let total = u32::from((*total_ticks).max(1));
                    let prev = u32::from(*step_done);
                    let next = prev.saturating_add(1).min(total);
                    let prev_dist = u32::from(*distance) * prev / total;
                    let next_dist = u32::from(*distance) * next / total;
                    let step = (next_dist - prev_dist) as i32;
                    *step_done = next as u8;
                    Some((
                        *dir_x_milli,
                        *dir_y_milli,
                        step,
                        next >= total,
                        usize::from(*level),
                    ))
                }
                _ => None,
            })
        })
    }

    fn tick_earthshock_charges(&mut self) {
        let mut idx = 0;
        while idx < self.earthshock_charges.0.len() {
            let unit = self.earthshock_charges.0[idx].unit;
            if !self.entities.contains(unit) {
                self.earthshock_charges.0.swap_remove(idx);
                continue;
            }
            let es_lvl = self.carried_level(unit, Ab::EARTHSHOCK);
            let max_c = if es_lvl > 0 {
                self.ab_int(
                    unit,
                    &URSA_EARTHSHOCK,
                    "AbilityCharges",
                    usize::from(es_lvl - 1),
                )
                .clamp(0, i32::from(u8::MAX)) as u8
            } else {
                0
            };
            if max_c == 0 {
                self.earthshock_charges.0.swap_remove(idx);
                continue;
            }
            let raw_restore = self.ab_ticks(
                unit,
                &URSA_EARTHSHOCK,
                "AbilityChargeRestoreTime",
                usize::from(es_lvl - 1),
            );
            let restore = self
                .cooldown_after_rate(unit, raw_restore)
                .clamp(1, u32::from(u16::MAX)) as u16;
            let entry = &mut self.earthshock_charges.0[idx];
            if entry.charges < max_c && entry.restore_ticks > 0 {
                entry.restore_ticks -= 1;
                if entry.restore_ticks == 0 {
                    entry.charges += 1;
                    if entry.charges < max_c {
                        entry.restore_ticks = restore;
                    }
                }
            }
            idx += 1;
        }
    }
}
