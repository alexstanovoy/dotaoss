//! Slardar (`npc_dota_hero_slardar`): Guardian Sprint, Slithereen Crush, Bash of the Deep,
//! Seaborn Sentinel (innate), and Corrosive Haze.

use dotaoss_core::{Control, Dispel as CoreDispel, ModFlags, ModifierKind as Mk, StatDelta};
use dotaoss_proto::{
    AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, UnitKind, Vec2,
};

use super::modifiers::ApplyCtx;
use crate::engine::Entity;
use crate::game::carriers::Carrier;
use crate::game::{
    GroundWater, GroundZone, HazeTrail, MAX_HAZE_TRAILS, MAX_SLARDAR_PUDDLES, Modifier,
    ModifierExtra, RemovalReason, World,
};
use dotaoss_core::heroes::slardar::PUDDLE_LINGER;
use dotaoss_core::heroes::slardar::data::{
    SLARDAR_AMPLIFY_DAMAGE_V as CORROSIVE_HAZE_V, SLARDAR_BASH_V as BASH_OF_THE_DEEP_V,
    SLARDAR_SLITHEREEN_CRUSH_V as SLITHEREEN_CRUSH_V, SLARDAR_SPRINT_V as GUARDIAN_SPRINT_V,
};

impl World {
    fn spawn_water_puddle(
        &mut self,
        owner: Entity,
        ability: Ab,
        center: Vec2,
        radius: Fixed,
        ticks: u32,
    ) {
        let Some(team) = self.team.get(owner).copied() else {
            return;
        };
        if ticks == 0 || radius <= Fixed::ZERO {
            return;
        }
        self.owned_effects
            .records
            .ground_zones
            .trim_matches(MAX_SLARDAR_PUDDLES - 1, |zone| zone.water.is_some());
        self.spawn_ground_zone(GroundZone {
            water: Some(GroundWater {
                radius,
                expires_at: self.tick + ticks,
            }),
            ..GroundZone::new(owner, team, ability, center, radius.to_int(), ticks)
        });
        self.dirty_stats.water_changed = true;
    }

    /// Q — Guardian Sprint (`slardar_sprint`): phased bonus movement speed with an initial
    /// 2.5s unslowable speed-burst window.
    pub(crate) fn cast_guardian_sprint(&mut self, caster: Entity, lvl: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let duration = self
            .lv_ticks(caster, &GUARDIAN_SPRINT_V.duration, lvl)
            .max(1);
        let buff = Mk::stat_mod(
            Ef::SLARDAR_SPRINT,
            self.laid_stat(Ef::SLARDAR_SPRINT, caster, lvl).delta,
            ModFlags::PHASED,
        );
        self.apply_ability_mod(
            caster,
            buff,
            Some(caster),
            Ab::GUARDIAN_SPRINT,
            Some(duration),
        );
        self.ensure_stats(caster);
        true
    }

    /// W — Slithereen Crush (`slardar_slithereen_crush`): AoE Physical damage + stun +
    /// move/attack speed slow + Water Puddle (+ Shard Corrosive Haze application).
    pub(crate) fn cast_slithereen_crush(&mut self, caster: Entity, lvl: usize) -> bool {
        let Some(pos) = self.alive(caster).then(|| self.pos(caster)).flatten() else {
            return false;
        };
        let radius = self.lv_int(caster, &SLITHEREEN_CRUSH_V.crush_radius, lvl);
        let damage = self.lv_int(caster, &SLITHEREEN_CRUSH_V.crush_damage, lvl);
        let puddle_ticks = self.lv_ticks(caster, &SLITHEREEN_CRUSH_V.puddle_duration, lvl);
        let puddle_radius = self.ability_reach(
            caster,
            Ab::SLITHEREEN_CRUSH,
            self.lv_int(caster, &SLITHEREEN_CRUSH_V.puddle_radius, lvl),
        );
        let shard_amp_ticks = self.lv_ticks(caster, &SLITHEREEN_CRUSH_V.shard_amp_duration, lvl);

        self.spawn_water_puddle(
            caster,
            Ab::SLITHEREEN_CRUSH,
            pos,
            puddle_radius,
            puddle_ticks,
        );

        // Physical spell damage hits BKB'd targets; stun and slow are blocked by Debuff Immunity.
        for enemy in self.enemy_area_targets(caster, pos, crate::game::Radius::aoe(radius), true) {
            if damage > 0 {
                self.push_spell_hit(
                    Some(caster),
                    Ab::SLITHEREEN_CRUSH,
                    enemy,
                    damage,
                    Dk::Physical,
                );
            }
            if !self.alive(enemy) {
                continue;
            }
            self.stun_with_slithereen_crush(caster, enemy, lvl);
            // Aghanim's Shard applies Corrosive Haze (pierces BKB) if learned.
            if shard_amp_ticks > 0 {
                let haze_lvl = self.carried_level(caster, Ab::CORROSIVE_HAZE);
                if haze_lvl > 0 {
                    self.apply_corrosive_haze(
                        caster,
                        enemy,
                        usize::from(haze_lvl - 1),
                        shard_amp_ticks,
                    );
                }
            }
        }
        true
    }

    fn stun_with_slithereen_crush(&mut self, caster: Entity, enemy: Entity, lvl: usize) {
        let stun_ticks = self.lv_ticks(caster, &SLITHEREEN_CRUSH_V.stun_duration, lvl);
        let extra_slow_ticks =
            self.lv_ticks(caster, &SLITHEREEN_CRUSH_V.crush_extra_slow_duration, lvl);
        let total_slow_ticks = stun_ticks.saturating_add(extra_slow_ticks);
        if stun_ticks > 0 {
            let stun = Mk::Control {
                control: Control::Stun,
                effect: Ef::STUNNED,
            };
            self.apply_ability_mod(
                enemy,
                stun,
                Some(caster),
                Ab::SLITHEREEN_CRUSH,
                Some(stun_ticks),
            );
        }
        if total_slow_ticks > 0 {
            let slow = Mk::stat_mod(
                Ef::SLITHEREEN_CRUSH_SLOW,
                self.laid_stat(Ef::SLITHEREEN_CRUSH_SLOW, caster, lvl).delta,
                ModFlags::NONE,
            );
            self.apply_ability_mod(
                enemy,
                slow,
                Some(caster),
                Ab::SLITHEREEN_CRUSH,
                Some(total_slow_ticks),
            );
        }
        self.ensure_stats(enemy);
    }

    /// R — Corrosive Haze (`slardar_amplify_damage`): pierces BKB, Linken's/Lotus blockable,
    /// heavy armor reduction + vision/True Sight + Water Puddle trail (L25L undispellable).
    pub(crate) fn cast_corrosive_haze(
        &mut self,
        caster: Entity,
        lvl: usize,
        target: Target,
    ) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::CORROSIVE_HAZE, target, None, true)
        else {
            return false;
        };
        let on = uc.target;
        // Initial casts already handled Linken's pre-cast and Lotus post-cast in `cast.rs`.
        // Only reflected casts need to check the original caster's Linken's Sphere here.
        if self.item_wave_c.reflecting
            && !self.resolve_unit_spell_target(caster, on, Ab::CORROSIVE_HAZE, true)
        {
            return true;
        }
        let duration = self
            .lv_ticks(caster, &CORROSIVE_HAZE_V.duration, lvl)
            .max(1);
        self.apply_corrosive_haze(caster, on, lvl, duration);
        true
    }

    fn apply_corrosive_haze(&mut self, caster: Entity, on: Entity, lvl: usize, duration: u32) {
        if !self.alive(on) {
            return;
        }
        let undispellable = self.lv_int(caster, &CORROSIVE_HAZE_V.undispellable, lvl) > 0;
        let debuff = Mk::stat_mod(
            Ef::SLARDAR_AMPLIFY_DAMAGE,
            self.laid_stat(Ef::SLARDAR_AMPLIFY_DAMAGE, caster, lvl)
                .delta,
            ModFlags::UNDISPELLABLE.when(undispellable),
        );
        let mut incoming = Modifier::from_delta(
            debuff,
            Some(caster),
            Some(Inflictor::Ability(Ab::CORROSIVE_HAZE)),
            Some(duration),
        );
        self.adjust_modifier_duration(on, &mut incoming.modifier);
        let existing_left = self
            .modifiers
            .get(on)
            .and_then(|mods| {
                mods.active()
                    .filter(|h| h.kind.effect_id() == Ef::SLARDAR_AMPLIFY_DAMAGE)
                    .filter_map(|h| h.ticks_left.get())
                    .max()
            })
            .unwrap_or(0);
        if existing_left > incoming.modifier.ticks_left.unwrap_or(0) {
            incoming.modifier.ticks_left = crate::game::OptTicks::some(existing_left);
            incoming.modifier.ticks_total = crate::game::OptTicks::some(existing_left);
        }
        // Resisted above, where it is compared with what the target already wears.
        self.apply_modifier(ApplyCtx::fixed(on), incoming);
        self.ensure_stats(on);

        let puddle_radius = self.ability_reach(
            caster,
            Ab::CORROSIVE_HAZE,
            self.lv_int(caster, &CORROSIVE_HAZE_V.puddle_radius, lvl),
        );
        let puddle_ticks = self.lv_ticks(caster, &CORROSIVE_HAZE_V.puddle_duration, lvl);
        if let Some(pos) = self.pos(on) {
            self.spawn_water_puddle(caster, Ab::CORROSIVE_HAZE, pos, puddle_radius, puddle_ticks);
            self.slardar.haze_trails.retain(|t| t.target != on);
            if self.slardar.haze_trails.len() >= MAX_HAZE_TRAILS {
                self.slardar.haze_trails.remove(0);
            }
            self.slardar.haze_trails.push(HazeTrail {
                caster,
                target: on,
                last_pos: pos,
                puddle_radius,
                puddle_ticks,
            });
        }
    }

    /// E — Bash of the Deep (`slardar_bash`): deterministic 4th-hit counter (`ModifierKind::Stacks`)
    /// dealing bonus Physical damage + BKB-piercing Stun (does not proc on buildings/wards).
    pub(crate) fn on_attack_landed_slardar(&mut self, by: Entity, on: Entity) {
        if !self.alive(by)
            || !self.alive(on)
            || !self.passive_active(by, Ab::BASH_OF_THE_DEEP)
            || self.wears_illusion(by)
            || !self.foes(by, on)
            || self.structure(on)
            || self.kind.get(on) == Some(&UnitKind::Ward)
        {
            return;
        }
        let bash_lvl = self.carried_level(by, Ab::BASH_OF_THE_DEEP);
        if bash_lvl == 0 {
            return;
        }
        let idx = usize::from(bash_lvl - 1);
        let required = self
            .lv_int(by, &BASH_OF_THE_DEEP_V.attack_count, idx)
            .clamp(1, 255) as u16;
        let current = self
            .modifiers
            .get(by)
            .and_then(|m| {
                m.active().find_map(|h| match h.kind {
                    Mk::Stacks {
                        effect: Ef::SLARDAR_BASH_COUNTER,
                        stacks,
                        ..
                    } => Some(stacks),
                    _ => None,
                })
            })
            .unwrap_or(0);
        if current < required {
            self.count_toward_bash(by, current.saturating_add(1), required);
            return;
        }
        // 4th hit: reset counter, deal bonus Physical damage, apply BKB-piercing Bash stun!
        self.count_toward_bash(by, 0, required);
        self.hit_with_bash(by, on, idx);
    }

    fn count_toward_bash(&mut self, by: Entity, hits: u16, required: u16) {
        let counter = Mk::stacks_mod(
            Ef::SLARDAR_BASH_COUNTER,
            CoreDispel::No,
            hits,
            required,
            StatDelta::ZERO,
        );
        self.apply_ability_mod(by, counter, Some(by), Ab::BASH_OF_THE_DEEP, None);
    }

    /// Shows the counter of Bash of the Deep from the moment it is learned, before any hit counts.
    fn tick_bash_counters(&mut self) {
        let carriers =
            self.snapshot_carrier(Carrier::Ability(Ab::BASH_OF_THE_DEEP), self.backwards);
        for by in carriers.iter().copied() {
            if self.alive(by)
                && !self.wears_illusion(by)
                && let Some(idx) = self.carried_level(by, Ab::BASH_OF_THE_DEEP).checked_sub(1)
                && !self.has_effect(by, Ef::SLARDAR_BASH_COUNTER)
            {
                let count = &BASH_OF_THE_DEEP_V.attack_count;
                let required = self.lv_int(by, count, usize::from(idx)).clamp(1, 255) as u16;
                self.count_toward_bash(by, 0, required);
            }
        }
        self.recycle_entity_snapshot(carriers);
    }

    fn hit_with_bash(&mut self, by: Entity, on: Entity, idx: usize) {
        let bonus_dmg = self.lv_int(by, &BASH_OF_THE_DEEP_V.bonus_damage, idx);
        if bonus_dmg > 0 {
            let hit = self.attack_bonus(by, Ab::BASH_OF_THE_DEEP, on, bonus_dmg, Dk::Physical);
            self.hits.push_back(hit);
        }
        let stun_ticks = self.lv_ticks(by, &BASH_OF_THE_DEEP_V.duration, idx);
        if stun_ticks > 0 && self.alive(on) {
            let bash = Mk::Control {
                control: Control::Stun,
                effect: Ef::BASHED,
            };
            self.apply_ability_stat_mod(on, bash, Some(by), Ab::BASH_OF_THE_DEEP, Some(stun_ticks));
        }
    }

    /// Lays pools along Corrosive Haze trails and maintains Seaborn Sentinel.
    #[inline(never)]
    pub(crate) fn tick_slardar(&mut self) {
        if !self.slardar.haze_trails.is_empty() {
            let trails = std::mem::take(&mut self.slardar.haze_trails);
            let mut kept = Vec::with_capacity(trails.len());
            for mut tr in trails {
                if !self.alive(tr.target) || !self.has_effect(tr.target, Ef::SLARDAR_AMPLIFY_DAMAGE)
                {
                    continue;
                }
                if let Some(pos) = self.pos(tr.target)
                    && !pos.within(tr.last_pos, tr.puddle_radius)
                {
                    self.spawn_water_puddle(
                        tr.caster,
                        Ab::CORROSIVE_HAZE,
                        pos,
                        tr.puddle_radius,
                        tr.puddle_ticks,
                    );
                    tr.last_pos = pos;
                }
                kept.push(tr);
            }
            self.slardar.haze_trails = kept;
        }

        self.tick_bash_counters();
        self.tick_seaborn_sentinel();
    }

    fn tick_seaborn_sentinel(&mut self) {
        // Seaborn Sentinel: active while in river or any Water Puddle (respects Break).
        let candidates =
            self.snapshot_carrier(Carrier::Ability(Ab::SEABORN_SENTINEL), self.backwards);
        for u in candidates.iter().copied() {
            if !self.alive(u)
                || self.wears_illusion(u)
                || !self.has_ability_or_innate(u, Ab::SEABORN_SENTINEL)
            {
                continue;
            }
            let broken = !self.passive_active(u, Ab::SEABORN_SENTINEL);
            if let Some(pos) = self.pos(u).filter(|&pos| !broken && self.in_water(pos)) {
                // The river holds it while he stands there, and a puddle for a while longer.
                let ticks = if self.ground.water(pos) {
                    2
                } else {
                    PUDDLE_LINGER.ticks()
                };
                let river = self.laid_stat(Ef::SLARDAR_SEABORN_SENTINEL_RIVER, u, 0);
                let buff = Mk::stat_mod(
                    Ef::SLARDAR_SEABORN_SENTINEL_RIVER,
                    river.delta,
                    ModFlags::NONE,
                );
                let modifier = Modifier::from_delta(
                    buff,
                    Some(u),
                    Some(Inflictor::Ability(Ab::SEABORN_SENTINEL)),
                    Some(ticks),
                )
                .with_extra(ModifierExtra {
                    hp_regen: river.hp_regen,
                    ..ModifierExtra::default()
                });
                self.put_modifier(u, modifier);
            } else if broken && self.has_effect(u, Ef::SLARDAR_SEABORN_SENTINEL_RIVER) {
                self.remove_modifiers_where(u, RemovalReason::Teardown, |h| {
                    h.kind.effect_id() == Ef::SLARDAR_SEABORN_SENTINEL_RIVER
                });
            }
        }
        self.recycle_entity_snapshot(candidates);
    }

    /// Cleans up Slardar runtime state on death, reincarnation, ResetHero, or despawn.
    #[inline(never)]
    pub(crate) fn teardown_slardar(&mut self, entity: Entity, full: bool) {
        self.slardar.haze_trails.retain(|t| t.target != entity);
        if full {
            // Owned zones have already been removed by combat teardown.
            // Units that could own them may have changed others' water stats.
            self.dirty_stats.water_changed |= self.def.contains(entity);
            self.slardar.haze_trails.retain(|t| t.caster != entity);
        }
    }
}
