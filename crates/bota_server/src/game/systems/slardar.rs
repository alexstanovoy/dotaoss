//! Slardar (`npc_dota_hero_slardar`): Guardian Sprint, Slithereen Crush, Bash of the Deep,
//! Seaborn Sentinel (innate), and Corrosive Haze.

use bota_core::heroes::slardar::{
    BASH_OF_THE_DEEP_DATA, CORROSIVE_HAZE_DATA, GUARDIAN_SPRINT_DATA, SEABORN_SENTINEL_DATA,
    SLITHEREEN_CRUSH_DATA,
};
use bota_core::{Control, Dispel as CoreDispel, ModFlags, ModifierKind as Mk, StatDelta};
use bota_proto::{
    AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, Team, UnitKind,
    Vec2,
};

use crate::engine::Entity;
use crate::game::carriers::Carrier;
use crate::game::{
    HazeTrail, Hit, MAX_HAZE_TRAILS, MAX_SLARDAR_PUDDLES, MAX_SPRINT_BURSTS, RemovalReason,
    SprintBurst, WaterPuddle, World,
};

/// Vision and True Sight radius granted on targets affected by Corrosive Haze.
const CORROSIVE_HAZE_VISION_RADIUS: i32 = 200;

impl World {
    /// Returns whether `pos` lies in natural river water or inside any active Slardar Water Puddle.
    pub(crate) fn in_water_or_puddle(&self, pos: Vec2) -> bool {
        self.ground.water(pos)
            || self
                .slardar
                .puddles
                .iter()
                .any(|p| pos.within(p.center, p.radius))
    }

    fn spawn_water_puddle(&mut self, owner: Entity, center: Vec2, radius: Fixed, ticks: u32) {
        if ticks == 0 || radius <= Fixed::ZERO {
            return;
        }
        if self.slardar.puddles.len() >= MAX_SLARDAR_PUDDLES {
            self.slardar.puddles.remove(0);
        }
        self.slardar.puddles.push(WaterPuddle {
            owner,
            center,
            radius,
            remaining_ticks: ticks,
        });
    }

    /// Q — Guardian Sprint (`slardar_sprint`): phased bonus movement speed with an initial
    /// 2.5s unslowable speed-burst window.
    pub(crate) fn cast_guardian_sprint(&mut self, caster: Entity, lvl: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let bonus_speed = self
            .ab_int(caster, GUARDIAN_SPRINT_DATA, "bonus_speed", lvl)
            .clamp(0, i32::from(i16::MAX)) as i16;
        let duration = self
            .ab_ticks(caster, GUARDIAN_SPRINT_DATA, "duration", lvl)
            .max(1);
        let burst_ticks = self
            .ab_ticks(
                caster,
                GUARDIAN_SPRINT_DATA,
                "speed_burst_max_duration",
                lvl,
            )
            .min(u32::from(u16::MAX)) as u16;
        let flags = if burst_ticks > 0 {
            ModFlags::PHASED.and(ModFlags::UNSLOWABLE)
        } else {
            ModFlags::PHASED
        };
        let buff = Mk::StatMod {
            effect: Ef::SLARDAR_SPRINT,
            dispel: CoreDispel::Basic,
            stackable: false,
            delta: StatDelta {
                move_speed_pct: bonus_speed,
                ..StatDelta::ZERO
            },
            flags,
        };
        self.apply_ability_mod(
            caster,
            buff,
            Some(caster),
            Ab::GUARDIAN_SPRINT,
            Some(duration),
        );
        self.slardar.sprint_bursts.retain(|b| b.unit != caster);
        if burst_ticks > 0 {
            if self.slardar.sprint_bursts.len() >= MAX_SPRINT_BURSTS {
                self.slardar.sprint_bursts.remove(0);
            }
            self.slardar.sprint_bursts.push(SprintBurst {
                unit: caster,
                remaining_ticks: burst_ticks,
            });
        }
        self.refresh_stats_of(caster);
        true
    }

    /// W — Slithereen Crush (`slardar_slithereen_crush`): AoE Physical damage + stun +
    /// move/attack speed slow + Water Puddle (+ Shard Corrosive Haze application).
    pub(crate) fn cast_slithereen_crush(&mut self, caster: Entity, lvl: usize) -> bool {
        let Some(pos) = self.alive(caster).then(|| self.pos(caster)).flatten() else {
            return false;
        };
        let radius = self.ab_int(caster, SLITHEREEN_CRUSH_DATA, "crush_radius", lvl);
        let damage = self.ab_int(caster, SLITHEREEN_CRUSH_DATA, "crush_damage", lvl);
        let puddle_ticks = self.ab_ticks(caster, SLITHEREEN_CRUSH_DATA, "puddle_duration", lvl);
        let puddle_radius = self.widened_of(
            caster,
            self.ab_int(caster, SLITHEREEN_CRUSH_DATA, "puddle_radius", lvl),
        );
        let shard_amp_ticks =
            self.ab_ticks(caster, SLITHEREEN_CRUSH_DATA, "shard_amp_duration", lvl);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Physical);

        self.spawn_water_puddle(caster, pos, puddle_radius, puddle_ticks);

        // Physical spell damage hits BKB'd targets; stun and slow are blocked by Debuff Immunity.
        for enemy in self.enemy_area_targets(caster, pos, radius, true) {
            if damage > 0 {
                self.push_spell_hit(
                    Some(caster),
                    Ab::SLITHEREEN_CRUSH,
                    enemy,
                    damage,
                    Dk::Physical,
                    amp,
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
        let stun_ticks = self.ab_ticks(caster, SLITHEREEN_CRUSH_DATA, "stun_duration", lvl);
        let extra_slow_ticks = self.ab_ticks(
            caster,
            SLITHEREEN_CRUSH_DATA,
            "crush_extra_slow_duration",
            lvl,
        );
        let total_slow_ticks = stun_ticks.saturating_add(extra_slow_ticks);
        let move_slow = self
            .ab_int(caster, SLITHEREEN_CRUSH_DATA, "crush_extra_slow", lvl)
            .clamp(-100, 0) as i16;
        let attack_slow = self
            .ab_int(
                caster,
                SLITHEREEN_CRUSH_DATA,
                "crush_attack_slow_tooltip",
                lvl,
            )
            .clamp(-500, 0) as i16;
        let immune =
            self.is_debuff_immune(enemy) || self.stats.get(enemy).is_some_and(|s| s.spell_immune);
        if !immune {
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
                let slow = Mk::StatMod {
                    effect: Ef::SLITHEREEN_CRUSH_SLOW,
                    dispel: CoreDispel::Basic,
                    stackable: false,
                    delta: StatDelta {
                        move_speed_pct: move_slow,
                        attack_speed: attack_slow,
                        ..StatDelta::ZERO
                    },
                    flags: ModFlags::NONE,
                };
                self.apply_ability_mod(
                    enemy,
                    slow,
                    Some(caster),
                    Ab::SLITHEREEN_CRUSH,
                    Some(total_slow_ticks),
                );
            }
            self.refresh_stats_of(enemy);
        }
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
            .ab_ticks(caster, CORROSIVE_HAZE_DATA, "duration", lvl)
            .max(1);
        self.apply_corrosive_haze(caster, on, lvl, duration);
        true
    }

    fn apply_corrosive_haze(&mut self, caster: Entity, on: Entity, lvl: usize, duration: u32) {
        if !self.alive(on) {
            return;
        }
        let armor_red = self.ab_int(caster, CORROSIVE_HAZE_DATA, "armor_reduction", lvl);
        let armor_tenths = (armor_red * 10).clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
        let undispellable = self.ab_int(caster, CORROSIVE_HAZE_DATA, "undispellable", lvl) > 0;
        let dispel = if undispellable {
            CoreDispel::No
        } else {
            CoreDispel::Basic
        };
        let debuff = Mk::StatMod {
            effect: Ef::SLARDAR_AMPLIFY_DAMAGE,
            dispel,
            stackable: false,
            delta: StatDelta {
                armor_tenths,
                ..StatDelta::ZERO
            },
            flags: ModFlags::REVEALED,
        };
        self.apply_ability_mod(on, debuff, Some(caster), Ab::CORROSIVE_HAZE, Some(duration));
        self.refresh_stats_of(on);

        let puddle_radius = self.widened_of(
            caster,
            self.ab_int(caster, CORROSIVE_HAZE_DATA, "puddle_radius", lvl),
        );
        let puddle_ticks = self.ab_ticks(caster, CORROSIVE_HAZE_DATA, "puddle_duration", lvl);
        if let Some(pos) = self.pos(on) {
            self.spawn_water_puddle(caster, pos, puddle_radius, puddle_ticks);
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
            || self.broken(by)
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
            .ab_int(by, BASH_OF_THE_DEEP_DATA, "attack_count", idx)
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
            let next = current.saturating_add(1);
            let counter = Mk::Stacks {
                effect: Ef::SLARDAR_BASH_COUNTER,
                dispel: CoreDispel::No,
                stacks: next,
                max_stacks: required,
                per_stack: StatDelta::ZERO,
            };
            self.apply_ability_mod(by, counter, Some(by), Ab::BASH_OF_THE_DEEP, None);
            return;
        }
        // 4th hit: reset counter, deal bonus Physical damage, apply BKB-piercing Bash stun!
        self.remove_modifiers_where(by, RemovalReason::Consumed, |h| {
            h.kind.effect_id() == Ef::SLARDAR_BASH_COUNTER
        });
        self.hit_with_bash(by, on, idx);
    }

    fn hit_with_bash(&mut self, by: Entity, on: Entity, idx: usize) {
        let bonus_dmg = self.ab_int(by, BASH_OF_THE_DEEP_DATA, "bonus_damage", idx);
        if bonus_dmg > 0 {
            let amp = self.outgoing_damage_amp_bp(Some(by), Dk::Physical);
            let mut hit = Hit::spell(
                Some(by),
                Some(Inflictor::Ability(Ab::BASH_OF_THE_DEEP)),
                on,
                bonus_dmg,
                Dk::Physical,
                amp,
            );
            hit.spell = false;
            self.hits.push_back(hit);
        }
        let stun_ticks = self.ab_ticks(by, BASH_OF_THE_DEEP_DATA, "duration", idx);
        if stun_ticks > 0 && self.alive(on) {
            let bash = Mk::Control {
                control: Control::Stun,
                effect: Ef::BASHED,
            };
            self.apply_ability_mod(on, bash, Some(by), Ab::BASH_OF_THE_DEEP, Some(stun_ticks));
            self.refresh_stats_of(on);
        }
    }

    /// Per-tick Slardar update: expires Water Puddles, spawns Corrosive Haze puddle trails,
    /// ends Guardian Sprint's 2.5s slow-immunity burst, and maintains Seaborn Sentinel innate.
    pub(crate) fn tick_slardar(&mut self) {
        // 1. Decay Water Puddles.
        self.slardar.puddles.retain_mut(|p| {
            if p.remaining_ticks <= 1 {
                false
            } else {
                p.remaining_ticks -= 1;
                true
            }
        });

        // 2. Corrosive Haze puddle trails.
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
                    self.spawn_water_puddle(tr.caster, pos, tr.puddle_radius, tr.puddle_ticks);
                    tr.last_pos = pos;
                }
                kept.push(tr);
            }
            self.slardar.haze_trails = kept;
        }

        // 3. Guardian Sprint 2.5s slow-immunity burst expiry.
        if !self.slardar.sprint_bursts.is_empty() {
            let bursts = std::mem::take(&mut self.slardar.sprint_bursts);
            let mut kept = Vec::with_capacity(bursts.len());
            for mut b in bursts {
                if !self.alive(b.unit) || !self.has_effect(b.unit, Ef::SLARDAR_SPRINT) {
                    continue;
                }
                if b.remaining_ticks > 1 {
                    b.remaining_ticks -= 1;
                    kept.push(b);
                } else {
                    if let Some(mods) = self.modifiers.get_mut(b.unit) {
                        for held in &mut mods.0 {
                            if let Mk::StatMod {
                                effect: Ef::SLARDAR_SPRINT,
                                flags,
                                ..
                            } = &mut held.kind
                            {
                                *flags = ModFlags::PHASED;
                            }
                        }
                    }
                    self.refresh_stats_of(b.unit);
                }
            }
            self.slardar.sprint_bursts = kept;
        }

        self.tick_seaborn_sentinel();
    }

    fn tick_seaborn_sentinel(&mut self) {
        // 4. Seaborn Sentinel innate: active while in river or any Water Puddle (respects Break).
        let candidates =
            self.snapshot_carrier(Carrier::Ability(Ab::SEABORN_SENTINEL), self.backwards);
        for u in candidates.iter().copied() {
            if !self.alive(u)
                || self.wears_illusion(u)
                || !self.has_ability_or_innate(u, Ab::SEABORN_SENTINEL)
            {
                continue;
            }
            let active =
                !self.broken(u) && self.pos(u).is_some_and(|pos| self.in_water_or_puddle(pos));
            if active {
                let speed = self
                    .ab_int(u, SEABORN_SENTINEL_DATA, "river_speed", 0)
                    .clamp(0, i32::from(i16::MAX)) as i16;
                let regen_tenths = (self.ab_val(u, SEABORN_SENTINEL_DATA, "puddle_regen", 0).0
                    / 100)
                    .clamp(0, i32::from(i16::MAX)) as i16;
                let armor_tenths = (self.ab_val(u, SEABORN_SENTINEL_DATA, "puddle_armor", 0).0
                    / 100)
                    .clamp(0, i32::from(i16::MAX)) as i16;
                let status_resist = self
                    .ab_int(u, SEABORN_SENTINEL_DATA, "puddle_status_resistance", 0)
                    .clamp(0, 100) as i16;
                let dmg_pct = (self
                    .ab_val(u, SEABORN_SENTINEL_DATA, "river_damage_pct", 0)
                    .0
                    / 1000)
                    .clamp(0, i32::from(i16::MAX)) as i16;
                let buff = Mk::StatMod {
                    effect: Ef::SLARDAR_SEABORN_SENTINEL_RIVER,
                    dispel: CoreDispel::No,
                    stackable: false,
                    delta: StatDelta {
                        move_speed_pct: speed,
                        hp_regen_tenths: regen_tenths,
                        armor_tenths,
                        status_resist_pct: status_resist,
                        damage_pct: dmg_pct,
                        ..StatDelta::ZERO
                    },
                    flags: ModFlags::NONE,
                };
                self.apply_ability_mod(u, buff, Some(u), Ab::SEABORN_SENTINEL, Some(2));
            } else if self.has_effect(u, Ef::SLARDAR_SEABORN_SENTINEL_RIVER) {
                self.remove_modifiers_where(u, RemovalReason::Teardown, |h| {
                    h.kind.effect_id() == Ef::SLARDAR_SEABORN_SENTINEL_RIVER
                });
            }
        }
        self.recycle_entity_snapshot(candidates);
    }

    /// Vision + True Sight circles granted by Corrosive Haze on marked enemies.
    pub(crate) fn slardar_true_sights(&self) -> Vec<(Team, Vec2, i32, i32, bool)> {
        let mut sights = Vec::new();
        for entity in self.entities.iter() {
            let Some(on_it) = self.modifiers.get(entity) else {
                continue;
            };
            let Some(pos) = self.pos(entity) else {
                continue;
            };
            for held in on_it.active() {
                if held.kind.effect_id() == Ef::SLARDAR_AMPLIFY_DAMAGE
                    && let Some(source) = held.source
                    && let Some(team) = self.team.get(source).copied()
                {
                    sights.push((
                        team,
                        pos,
                        CORROSIVE_HAZE_VISION_RADIUS,
                        CORROSIVE_HAZE_VISION_RADIUS,
                        false,
                    ));
                }
            }
        }
        sights
    }

    /// Cleans up Slardar runtime state on death, reincarnation, ResetHero, or despawn.
    pub(crate) fn teardown_slardar(&mut self, entity: Entity, full: bool) {
        self.slardar.sprint_bursts.retain(|b| b.unit != entity);
        self.slardar.haze_trails.retain(|t| t.target != entity);
        if full {
            self.slardar.puddles.retain(|p| p.owner != entity);
            self.slardar.haze_trails.retain(|t| t.caster != entity);
        }
    }
}
