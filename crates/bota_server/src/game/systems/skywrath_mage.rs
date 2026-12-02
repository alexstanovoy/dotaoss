//! Skywrath Mage (`npc_dota_hero_skywrath_mage`) abilities: Arcane Bolt, Concussive Shot,
//! Ancient Seal, Shield of the Scion (innate), and Mystic Flare.

use bota_core::heroes::skywrath_mage::data::{
    SKYWRATH_MAGE_ANCIENT_SEAL_V, SKYWRATH_MAGE_ARCANE_BOLT_V, SKYWRATH_MAGE_CONCUSSIVE_SHOT_V,
    SKYWRATH_MAGE_MYSTIC_FLARE_V, SKYWRATH_MAGE_SHIELD_OF_THE_SCION_V,
};
use bota_core::{BarrierKind, Dispel, ModFlags, ModifierKind, StatDelta};
use bota_proto::{AbilityId, DamageKind, EffectId, Fixed, Inflictor, Target, Vec2};

use crate::engine::Entity;
use crate::game::{GroundZone, Hit, Landed, World, area_scratch::AreaTargets};

impl World {
    pub(in crate::game) fn pulse_mystic_flare(&mut self, zone: &GroundZone, reach: Fixed) {
        let with = Inflictor::Ability(zone.ability);
        let mut heroes = Vec::new();
        let mut creeps = Vec::new();
        for unit in self.entities.iter() {
            if !self.valid_spell_hit_enemy(zone.team, unit, zone.pierces_bkb) {
                continue;
            }
            let hull = self.hull.get(unit).map_or(Fixed::ZERO, |h| h.bound);
            if self
                .pos(unit)
                .is_some_and(|p| p.within(zone.center, reach + hull))
            {
                if self.is_non_illusion_hero(unit) {
                    heroes.push(unit);
                } else {
                    creeps.push(unit);
                }
            }
        }
        let victims = if !heroes.is_empty() { heroes } else { creeps };
        if !victims.is_empty() && zone.damage > 0 {
            let p = (60u32.saturating_sub(zone.remaining_ticks)
                / u32::from(zone.interval_ticks.max(1)))
            .min(19) as i32;
            let pulse_dmg = (zone.damage * (p + 1)) / 20 - (zone.damage * p) / 20;
            let each = (pulse_dmg / victims.len() as i32).max(1);
            for unit in victims {
                self.hits.push_back(Hit::spell(
                    Some(zone.owner),
                    Some(with),
                    unit,
                    each,
                    zone.damage_kind,
                    zone.damage_amp_bp,
                ));
            }
        }
    }

    pub(in crate::game) fn skywrath_projectile_vision(
        &self,
        owner: Entity,
        ability: AbilityId,
    ) -> i32 {
        match ability {
            AbilityId::ARCANE_BOLT => {
                self.lv_int(owner, &SKYWRATH_MAGE_ARCANE_BOLT_V.bolt_vision, 0)
            }
            AbilityId::CONCUSSIVE_SHOT => {
                self.lv_aoe(owner, &SKYWRATH_MAGE_CONCUSSIVE_SHOT_V.shot_vision, 0)
            }
            _ => 0,
        }
    }

    /// Selects up to `limit` secondary enemy targets within `radius` (widened by AoE bonuses) of
    /// `center`, excluding `exclude`, prioritizing enemy heroes first and nearest first.
    #[allow(clippy::too_many_arguments)]
    fn skywrath_secondary_targets(
        &self,
        caster: Entity,
        center: Vec2,
        radius: i32,
        exclude: Option<Entity>,
        pierces_bkb: bool,
        only_visible: bool,
        limit: usize,
    ) -> AreaTargets {
        if limit == 0 {
            return self.area_targets_from([]);
        }
        let mut candidates = self.enemy_area_targets(caster, center, radius, pierces_bkb);
        candidates.retain(|&e| Some(e) != exclude && (!only_visible || self.can_see_of(caster, e)));
        candidates.sort_unstable_by_key(|&e| {
            let distance = self
                .pos(e)
                .map_or(i64::MAX, |pos| pos.distance_squared(center));
            (!self.is_hero(e), distance, e.index())
        });
        candidates.truncate(limit);
        candidates
    }

    /// Casts Arcane Bolt: launches an INT-scaling homing projectile at the target (plus Shard
    /// and Scepter extra bolts at nearby enemies, prioritizing heroes).
    pub(crate) fn cast_arcane_bolt(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, AbilityId::ARCANE_BOLT, target, None, false)
        else {
            return false;
        };
        let speed = self.lv_int(caster, &SKYWRATH_MAGE_ARCANE_BOLT_V.bolt_speed, level);
        let base_dmg = self.lv_int(caster, &SKYWRATH_MAGE_ARCANE_BOLT_V.bolt_damage, level);
        let int_mult = self
            .lv(caster, &SKYWRATH_MAGE_ARCANE_BOLT_V.int_multiplier, level)
            .0;
        let caster_int = self
            .stats
            .get(caster)
            .map_or(0, |s| s.attributes.intelligence.to_int());
        let damage = base_dmg + (caster_int * int_mult) / 1000;
        let pierces_bkb = self.lv_int(
            caster,
            &SKYWRATH_MAGE_ARCANE_BOLT_V.pierce_spell_immunity,
            level,
        ) > 0;

        self.spawn_spell_projectile(
            caster,
            uc.target,
            AbilityId::ARCANE_BOLT,
            speed,
            false,
            damage,
            DamageKind::Magical,
            0,
            None,
            0,
            0,
            pierces_bkb,
            true,
        );

        // 7.36+: extra Arcane Bolts are granted by Aghanim's Shard only (not Scepter).
        let extra_count =
            (self.lv_int(caster, &SKYWRATH_MAGE_ARCANE_BOLT_V.total_bolt_count, level) - 1).max(0)
                as usize;
        if extra_count > 0 {
            let search_r = self.lv_int(
                caster,
                &SKYWRATH_MAGE_ARCANE_BOLT_V.extra_bolt_search_radius,
                level,
            );
            for extra in self.skywrath_secondary_targets(
                caster,
                uc.to,
                search_r,
                Some(uc.target),
                pierces_bkb,
                true,
                extra_count,
            ) {
                self.spawn_spell_projectile(
                    caster,
                    extra,
                    AbilityId::ARCANE_BOLT,
                    speed,
                    false,
                    damage,
                    DamageKind::Magical,
                    0,
                    None,
                    0,
                    0,
                    pierces_bkb,
                    false,
                );
            }
        }
        true
    }

    /// Casts Concussive Shot: launches a homing projectile at the nearest visible enemy hero
    /// (or creep if no hero is in range) within `launch_radius` (or globally with L20 Right talent),
    /// dealing AoE Magical damage and slowing on impact. With Scepter, fires a second shot.
    pub(crate) fn cast_concussive_shot(&mut self, caster: Entity, level: usize) -> bool {
        let Some((origin, _)) = self
            .alive(caster)
            .then(|| self.pos(caster).zip(self.team.get(caster).copied()))
            .flatten()
        else {
            return false;
        };
        let global = self.lv_int(
            caster,
            &SKYWRATH_MAGE_CONCUSSIVE_SHOT_V.launch_global,
            level,
        ) > 0;
        let launch_r = if global {
            30_000
        } else {
            self.lv_int(
                caster,
                &SKYWRATH_MAGE_CONCUSSIVE_SHOT_V.launch_radius,
                level,
            )
        };
        let Some(&primary) = self
            .skywrath_secondary_targets(caster, origin, launch_r, None, false, true, 1)
            .first()
        else {
            return true;
        };
        let speed = self.lv_int(caster, &SKYWRATH_MAGE_CONCUSSIVE_SHOT_V.speed, level);
        let damage = self.lv_int(caster, &SKYWRATH_MAGE_CONCUSSIVE_SHOT_V.damage, level);
        let slow_r = self.lv_int(caster, &SKYWRATH_MAGE_CONCUSSIVE_SHOT_V.slow_radius, level);
        let slow_pct = self.lv_int(
            caster,
            &SKYWRATH_MAGE_CONCUSSIVE_SHOT_V.movement_speed_pct,
            level,
        );
        let slow_ticks = self.lv_ticks(
            caster,
            &SKYWRATH_MAGE_CONCUSSIVE_SHOT_V.slow_duration,
            level,
        );
        let slow_mod = Some(ModifierKind::StatMod {
            effect: EffectId::CONCUSSIVE_SHOT_SLOW,
            dispel: Dispel::Basic,
            delta: StatDelta {
                move_speed_pct: -(slow_pct as i16),
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
            stackable: false,
        });

        self.spawn_spell_projectile(
            caster,
            primary,
            AbilityId::CONCUSSIVE_SHOT,
            speed,
            true,
            damage,
            DamageKind::Magical,
            0,
            slow_mod,
            slow_ticks,
            slow_r,
            false,
            false,
        );

        if self.has_scepter(caster)
            && let Some(p_pos) = self.pos(primary)
        {
            let scepter_r = self.lv_int(
                caster,
                &SKYWRATH_MAGE_CONCUSSIVE_SHOT_V.scepter_radius,
                level,
            );
            let second = self
                .skywrath_secondary_targets(caster, p_pos, scepter_r, Some(primary), false, true, 1)
                .into_iter()
                .next();
            if let Some(extra) = second {
                self.spawn_spell_projectile(
                    caster,
                    extra,
                    AbilityId::CONCUSSIVE_SHOT,
                    speed,
                    true,
                    damage,
                    DamageKind::Magical,
                    0,
                    slow_mod,
                    slow_ticks,
                    slow_r,
                    false,
                    false,
                );
            }
        }
        true
    }

    /// Grants flying vision when an Arcane Bolt or Concussive Shot projectile impacts.
    pub(crate) fn on_skywrath_projectile_impact(
        &mut self,
        owner: Entity,
        ability: AbilityId,
        at: Vec2,
    ) {
        let Some(side) = self.team.get(owner).copied() else {
            return;
        };
        let (vision_duration, radius) = match ability {
            AbilityId::ARCANE_BOLT => (
                &SKYWRATH_MAGE_ARCANE_BOLT_V.vision_duration,
                self.lv_int(owner, &SKYWRATH_MAGE_ARCANE_BOLT_V.bolt_vision, 0),
            ),
            AbilityId::CONCUSSIVE_SHOT => (
                &SKYWRATH_MAGE_CONCUSSIVE_SHOT_V.vision_duration,
                self.lv_aoe(owner, &SKYWRATH_MAGE_CONCUSSIVE_SHOT_V.shot_vision, 0),
            ),
            _ => return,
        };
        let ticks = self.lv_ticks(owner, vision_duration, 0);
        if radius > 0 && ticks > 0 {
            self.add_fow_viewer(side, at, radius, ticks);
        }
    }

    /// Casts Ancient Seal: silences the target and reduces its magic resistance (with Scepter,
    /// also seals a secondary enemy within `scepter_radius`, prioritizing heroes).
    pub(crate) fn cast_ancient_seal(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some(uc) =
            self.validate_unit_cast(caster, AbilityId::ANCIENT_SEAL, target, None, false)
        else {
            return false;
        };
        let resist_debuff = self.lv_int(caster, &SKYWRATH_MAGE_ANCIENT_SEAL_V.resist_debuff, level);
        let duration = self.lv_ticks(caster, &SKYWRATH_MAGE_ANCIENT_SEAL_V.seal_duration, level);
        let seal = ModifierKind::StatMod {
            effect: EffectId::ANCIENT_SEAL,
            dispel: Dispel::Basic,
            delta: StatDelta {
                magic_resist_pct: resist_debuff as i16,
                ..StatDelta::ZERO
            },
            flags: ModFlags::SILENCED,
            stackable: false,
        };
        self.apply_ability_stat_mod(
            uc.target,
            seal,
            Some(caster),
            AbilityId::ANCIENT_SEAL,
            Some(duration),
        );

        if self.has_scepter(caster) {
            let scepter_r =
                self.lv_int(caster, &SKYWRATH_MAGE_ANCIENT_SEAL_V.scepter_radius, level);
            for extra in self.skywrath_secondary_targets(
                caster,
                uc.to,
                scepter_r,
                Some(uc.target),
                false,
                true,
                1,
            ) {
                self.apply_ability_stat_mod(
                    extra,
                    seal,
                    Some(caster),
                    AbilityId::ANCIENT_SEAL,
                    Some(duration),
                );
            }
        }
        true
    }

    /// Innate Shield of the Scion: whenever Skywrath Mage deals spell damage to an enemy hero,
    /// grants a stacking magical damage barrier and a stacking intelligence bonus.
    pub(crate) fn on_damage_skywrath_mage(&mut self, felt: &[Landed]) {
        for blow in felt {
            if !blow.spell || blow.removal || blow.reflected || blow.amount <= 0 {
                continue;
            }
            let Some(by) = blow.source.filter(|&e| self.entities.contains(e)) else {
                continue;
            };
            if !self.has_ability_or_innate(by, AbilityId::SHIELD_OF_THE_SCION)
                || !self.alive(by)
                || self.broken(by)
                || self.wears_illusion(by)
                || !self.foes(by, blow.target)
                || !self.is_non_illusion_hero(blow.target)
            {
                continue;
            }
            let barrier_add = self
                .lv(by, &SKYWRATH_MAGE_SHIELD_OF_THE_SCION_V.damage_barrier, 0)
                .0
                / 1000;
            let barrier_ticks =
                self.lv_ticks(by, &SKYWRATH_MAGE_SHIELD_OF_THE_SCION_V.barrier_duration, 0);
            let prev_barrier = self
                .modifiers
                .get(by)
                .and_then(|m| {
                    m.active().find_map(|h| match h.kind {
                        ModifierKind::Barrier {
                            effect: EffectId::SHIELD_OF_THE_SCION_BARRIER,
                            remaining,
                            ..
                        } => Some(remaining),
                        _ => None,
                    })
                })
                .unwrap_or(0);
            self.apply_ability_mod(
                by,
                ModifierKind::Barrier {
                    effect: EffectId::SHIELD_OF_THE_SCION_BARRIER,
                    dispel: Dispel::Basic,
                    kind: BarrierKind::Magical,
                    remaining: prev_barrier.saturating_add(barrier_add),
                },
                Some(by),
                AbilityId::SHIELD_OF_THE_SCION,
                Some(barrier_ticks),
            );

            let bonus_int = self.lv_int(
                by,
                &SKYWRATH_MAGE_SHIELD_OF_THE_SCION_V.bonus_intelligence,
                0,
            );
            let stack_ticks =
                self.lv_ticks(by, &SKYWRATH_MAGE_SHIELD_OF_THE_SCION_V.stack_duration, 0);
            self.add_modifier_stacks(
                by,
                Some(by),
                Some(Inflictor::Ability(AbilityId::SHIELD_OF_THE_SCION)),
                EffectId::SHIELD_OF_THE_SCION_STACK,
                Dispel::No,
                1,
                255,
                StatDelta {
                    int_delta: bonus_int as i16,
                    ..StatDelta::ZERO
                },
                Some(stack_ticks),
            );
        }
    }

    /// Casts Mystic Flare: creates a `GroundZone` that divides total Magical damage across 20
    /// 0.1s pulses evenly among enemy heroes inside (with Scepter, spawns a second Mystic Flare).
    pub(crate) fn cast_mystic_flare(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some((_, aim, team)) =
            self.validate_point_cast(caster, AbilityId::MYSTIC_FLARE, target, None)
        else {
            return false;
        };
        let radius = self.lv_int(caster, &SKYWRATH_MAGE_MYSTIC_FLARE_V.radius, level);
        let duration = self.lv_ticks(caster, &SKYWRATH_MAGE_MYSTIC_FLARE_V.duration, level);
        let interval = self
            .lv_ticks(caster, &SKYWRATH_MAGE_MYSTIC_FLARE_V.damage_interval, level)
            .max(1) as u16;
        let total_damage = self.lv_int(caster, &SKYWRATH_MAGE_MYSTIC_FLARE_V.damage, level);
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
        let make_zone = |center: Vec2| GroundZone {
            owner: caster,
            team,
            ability: AbilityId::MYSTIC_FLARE,
            center,
            radius,
            remaining_ticks: duration,
            interval_ticks: interval,
            next_tick_in: interval,
            damage: total_damage,
            damage_kind: DamageKind::Magical,
            damage_amp_bp: amp,
            is_heal: false,
            affect_enemies: true,
            affect_allies: false,
            pierces_bkb: false,
            heroes_only: true,
            modifier: None,
            modifier_ticks: 0,
            vision_radius: 0,
        };
        self.spawn_ground_zone(make_zone(aim));

        if self.has_scepter(caster) {
            let scepter_r =
                self.lv_int(caster, &SKYWRATH_MAGE_MYSTIC_FLARE_V.scepter_radius, level);
            let primary_r = self.widened_of(caster, radius);
            let candidates =
                self.skywrath_secondary_targets(caster, aim, scepter_r, None, false, false, 8);
            if let Some(second_pos) = candidates
                .iter()
                .filter_map(|&e| self.pos(e))
                .find(|&pos| !pos.within(aim, primary_r))
            {
                self.spawn_ground_zone(make_zone(second_pos));
            }
        }
        true
    }
}
