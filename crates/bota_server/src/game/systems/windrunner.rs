//! Windranger (`npc_dota_hero_windrunner`) abilities: Shackleshot, Powershot, Windrun,
//! Gale Force (Shard), Focus Fire (+ Cancel), and Tailwind (innate).

use bota_core::{
    Dispel as CoreDispel, Lv, ModFlags, ModifierKind as Mk, StatDelta, kind_def, rules,
    segment_distance_squared,
};
use bota_proto::{
    AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, FlightEnd, Inflictor, Target, Team,
    UnitKind, Vec2,
};

use super::ground_wave::{offset_by_milli, unit_dir_milli};
use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{
    Hit, HitEffect, InstantAttackSpec, RemovalReason, TrackingPayload, TrackingProjectile, World,
};
use bota_core::heroes::windrunner::data::{
    WINDRUNNER_FOCUSFIRE_V, WINDRUNNER_GALE_FORCE_V, WINDRUNNER_POWERSHOT_V,
    WINDRUNNER_SHACKLESHOT_V, WINDRUNNER_TAILWIND_V, WINDRUNNER_WINDRUN_V,
};

const MAX_SHACKLE_ORIGINS: usize = 64;
pub(crate) const MAX_POWERSHOT_ARROWS: usize = 32;
pub(crate) const MAX_GALE_ZONES: usize = 16;
const MAX_FOCUS_FIRES: usize = 16;
const MAX_TAILWIND_STACKS: u16 = 10;
/// `cos(23°) * 1000` for Shackleshot's 23-degree half-angle latch cone.
const SHACKLE_COS_MILLI: i64 = 920;

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ShackleOrigin {
    pub missile: Entity,
    pub caster: Entity,
    pub origin: Vec2,
    pub level: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct PowershotChannel {
    pub caster: Entity,
    pub target_pos: Vec2,
    pub level: u8,
    pub elapsed_ticks: u16,
    pub max_ticks: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct PowershotArrow {
    pub body: Option<Entity>,
    pub caster: Entity,
    pub team: Team,
    pub origin: Vec2,
    pub dir_x_milli: i32,
    pub dir_y_milli: i32,
    pub traveled: i32,
    pub max_range: i32,
    pub speed: i32,
    pub width: i32,
    pub tree_width: i32,
    pub vision_radius: i32,
    pub vision_ticks: u16,
    pub base_damage: i32,
    pub damage_reduction_pct: i32,
    pub slow_pct: i32,
    pub slow_ticks: u32,
    pub execute_pct: i32,
    pub amp_bp: i32,
    pub hits: u16,
    pub struck: Vec<Entity>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct GaleZone {
    pub caster: Entity,
    pub team: Team,
    pub center: Vec2,
    pub dir_x_milli: i32,
    pub dir_y_milli: i32,
    pub radius: i32,
    pub push_per_tick: i32,
    pub ticks_left: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct FocusFireState {
    pub caster: Entity,
    pub target: Entity,
    pub level: u8,
    pub next_attack_tick: u32,
}

/// Match-scoped Windranger runtime state; contributes zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
pub struct WindrunnerState {
    #[state_hash(ext = 0x82)]
    pub shackles: Vec<ShackleOrigin>,
    #[state_hash(ext = 0x83)]
    pub powershot_channels: Vec<PowershotChannel>,
    #[state_hash(ext = 0x86)]
    pub focus_fires: Vec<FocusFireState>,
}

impl WindrunnerState {
    pub fn is_idle(&self) -> bool {
        let Self {
            shackles,
            powershot_channels,
            focus_fires,
        } = self;
        shackles.is_empty() && powershot_channels.is_empty() && focus_fires.is_empty()
    }
}

impl World {
    /// Q — Shackleshot: launches a homing projectile that latches the target to an enemy unit
    /// or tree directly behind them for a long stun (or brief ministun on miss).
    pub(crate) fn cast_shackleshot(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::SHACKLESHOT, target, None, false) else {
            return false;
        };
        if !self.hostile(caster, uc.target) || self.windrunner.shackles.len() >= MAX_SHACKLE_ORIGINS
        {
            return false;
        }
        let speed = self.lv_int(caster, &WINDRUNNER_SHACKLESHOT_V.arrow_speed, lvl);
        let missile = self.spawn_spell_projectile(
            caster,
            uc.target,
            Ab::SHACKLESHOT,
            speed,
            true,
            0,
            Dk::Magical,
            0,
            None,
            0,
            0,
            false,
            true,
        );
        self.windrunner.shackles.push(ShackleOrigin {
            missile,
            caster,
            origin: uc.from,
            level: lvl as u8,
        });
        true
    }

    /// Resolves Shackleshot projectile impact (including Linken's/Lotus reflection and latch search).
    pub(crate) fn shackleshot_impact(&mut self, missile: Entity, proj: TrackingProjectile) {
        let Some(index) = self
            .windrunner
            .shackles
            .iter()
            .position(|s| s.missile == missile)
        else {
            return;
        };
        let entry = self.windrunner.shackles.remove(index);
        let with = Inflictor::Ability(Ab::SHACKLESHOT);
        self.emit_projectile_landed(missile, with, proj.owner, proj.target, proj.last_pos);

        let target = proj.target;
        if !self.alive(target)
            || self
                .stats
                .get(target)
                .is_some_and(|s| s.invulnerable || s.out_of_world)
        {
            return;
        }
        let (reflected, source_team) = match proj.payload {
            TrackingPayload::SpellHit {
                reflected,
                source_team,
                ..
            } => (reflected, source_team),
            _ => (
                false,
                self.team.get(proj.owner).copied().unwrap_or(Team::Neutral),
            ),
        };
        let shield = self.resolve_spell_shield(
            proj.owner,
            target,
            source_team,
            super::tracking::projectile_reflect_policy(Ab::SHACKLESHOT),
            reflected,
        );
        if self.windrunner.shackles.len() < MAX_SHACKLE_ORIGINS
            && let Some(missile) = self.reflect_tracking_projectile(proj, shield.reflection)
        {
            self.windrunner.shackles.push(ShackleOrigin {
                missile,
                caster: target,
                origin: self.pos(target).unwrap_or(proj.last_pos),
                level: entry.level,
            });
        }
        if !shield.blocked {
            self.latch_shackleshot(entry, target, source_team);
        }
    }

    fn latch_shackleshot(&mut self, entry: ShackleOrigin, target: Entity, source_team: Team) {
        let Some(target_pos) = self.pos(target) else {
            return;
        };
        let caster = entry.caster;
        let level = usize::from(entry.level);
        let fallback = self
            .transform
            .get(caster)
            .map_or(bota_proto::Angle::default(), |t| t.facing);
        let (dx, dy, _) = unit_dir_milli(entry.origin, target_pos, fallback);
        let distance = self.lv_int(caster, &WINDRUNNER_SHACKLESHOT_V.shackle_distance, level);
        let secondary =
            self.find_shackle_unit(caster, source_team, target, target_pos, (dx, dy), distance);
        let (modifier, duration) =
            if secondary.is_some() || self.find_shackle_tree(target_pos, dx, dy, distance) {
                (
                    Mk::state(Ef::SHACKLESHOT, ModFlags::STUNNED),
                    self.lv_ticks(caster, &WINDRUNNER_SHACKLESHOT_V.stun_duration, level),
                )
            } else {
                let duration =
                    self.lv_ticks(caster, &WINDRUNNER_SHACKLESHOT_V.fail_stun_duration, level);
                if duration == 0 {
                    return;
                }
                (Mk::Stunned, duration)
            };
        for on in std::iter::once(target).chain(secondary) {
            self.apply_ability_stat_mod(
                on,
                modifier,
                Some(caster),
                Ab::SHACKLESHOT,
                Some(duration),
            );
        }
    }

    fn find_shackle_unit(
        &self,
        caster: Entity,
        caster_team: Team,
        primary: Entity,
        target_pos: Vec2,
        (dir_x_milli, dir_y_milli): (i32, i32),
        max_dist: i32,
    ) -> Option<Entity> {
        let max_raw = i64::from(rules::units(max_dist).raw);
        let max_sq = max_raw.saturating_mul(max_raw);
        let mut best: Option<(i64, Entity)> = None;
        for other in self.entities.iter() {
            if other == primary
                || other == caster
                || !self.alive(other)
                || self.team.get(other).is_none_or(|&t| t == caster_team)
                || !self
                    .kind
                    .get(other)
                    .is_some_and(|&k| kind_def(k).struck_by_area_spells)
                || self
                    .stats
                    .get(other)
                    .is_some_and(|s| s.invulnerable || s.out_of_world)
            {
                continue;
            }
            let Some(pos) = self.pos(other) else {
                continue;
            };
            if let Some(dist_sq) =
                in_shackle_cone(target_pos, pos, dir_x_milli, dir_y_milli, max_sq)
                && best.is_none_or(|(b_sq, _)| dist_sq < b_sq)
            {
                best = Some((dist_sq, other));
            }
        }
        best.map(|(_, e)| e)
    }

    fn find_shackle_tree(
        &self,
        target_pos: Vec2,
        dir_x_milli: i32,
        dir_y_milli: i32,
        max_dist: i32,
    ) -> bool {
        let max_raw = i64::from(rules::units(max_dist).raw);
        let max_sq = max_raw.saturating_mul(max_raw);
        for idx in self.trees.rooted_near(target_pos, max_raw + 1) {
            let at = self.trees.spots()[idx];
            if in_shackle_cone(target_pos, at, dir_x_milli, dir_y_milli, max_sq).is_some() {
                return true;
            }
        }
        for planted in self.trees.planted() {
            if in_shackle_cone(target_pos, planted.at, dir_x_milli, dir_y_milli, max_sq).is_some() {
                return true;
            }
        }
        false
    }

    /// W — Powershot channel start.
    pub(crate) fn powershot_begins(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        let Some(origin) = self.pos(caster).filter(|_| self.alive(caster)) else {
            return false;
        };
        let target_pos = match target {
            Target::Pos(p) => p,
            Target::Unit(id) => self
                .of_wire(id)
                .and_then(|unit| self.pos(unit))
                .unwrap_or(origin),
            Target::None => origin,
            Target::Vector { .. } | Target::VectorUnit { .. } => return false,
        };
        let max_ticks = self
            .ability_duration(caster, Ab::POWERSHOT, (lvl + 1) as u8)
            .clamp(1, u32::from(u16::MAX)) as u16;
        self.windrunner
            .powershot_channels
            .retain(|c| c.caster != caster);
        self.windrunner.powershot_channels.push(PowershotChannel {
            caster,
            target_pos,
            level: lvl as u8,
            elapsed_ticks: 0,
            max_ticks,
        });
        true
    }

    /// W — Powershot channel tick.
    pub(crate) fn powershot_during(&mut self, caster: Entity, _target: Target) -> bool {
        if !self.alive(caster) {
            return false;
        }
        if let Some(ch) = self
            .windrunner
            .powershot_channels
            .iter_mut()
            .find(|c| c.caster == caster)
        {
            ch.elapsed_ticks = ch.elapsed_ticks.saturating_add(1).min(ch.max_ticks);
            true
        } else {
            false
        }
    }

    /// W — Powershot release (fires on BOTH early cancel and full channel completion).
    pub(crate) fn powershot_fires(&mut self, caster: Entity, _target: Target) {
        let Some(idx) = self
            .windrunner
            .powershot_channels
            .iter()
            .position(|c| c.caster == caster)
        else {
            return;
        };
        let channel = self.windrunner.powershot_channels.remove(idx);
        self.grant_tailwind_stack(caster);
        let Some(mut arrow) = self.charged_powershot_arrow(channel) else {
            return;
        };
        let fallback = self
            .transform
            .get(arrow.caster)
            .map_or(bota_proto::Angle::default(), |body| body.facing);
        let (_, _, facing) = unit_dir_milli(arrow.origin, channel.target_pos, fallback);
        arrow.body = Some(self.launch_linear_flight(
            arrow.caster,
            Ab::POWERSHOT,
            arrow.origin,
            facing,
            arrow.team,
            Fixed::from_int(arrow.speed),
        ));
        if let Some(oldest) = self.owned_effects.records.powershot_arrows.register(arrow) {
            self.end_powershot_flight(&oldest);
        }
    }

    fn charged_powershot_arrow(&self, channel: PowershotChannel) -> Option<PowershotArrow> {
        let caster = channel.caster;
        let origin = self.pos(caster)?;
        let team = *self.team.get(caster)?;
        let level = usize::from(channel.level);
        let fallback = self
            .transform
            .get(caster)
            .map_or(bota_proto::Angle::default(), |t| t.facing);
        let (dir_x_milli, dir_y_milli, _) = unit_dir_milli(origin, channel.target_pos, fallback);

        let nominal = i64::from(rules::NOMINAL_BP);
        let charge = (i64::from(channel.elapsed_ticks.max(1)) * nominal
            / i64::from(channel.max_ticks.max(1)))
        .clamp(1, nominal);
        let scale = |value: i64| value * charge / nominal;
        let shot = &WINDRUNNER_POWERSHOT_V;
        let int = |value: &Lv| self.lv_int(caster, value, level);
        let ticks = |value: &Lv| self.lv_ticks(caster, value, level);
        let aoe = |value: &Lv| self.lv_aoe(caster, value, level);
        let min_execute = int(&shot.min_execute_threshold);
        let max_execute = int(&shot.max_execute_threshold);
        let execute_pct = if max_execute > 0 {
            min_execute + scale(i64::from(max_execute - min_execute)) as i32
        } else {
            0
        };

        Some(PowershotArrow {
            body: None,
            caster,
            team,
            origin,
            dir_x_milli,
            dir_y_milli,
            traveled: 0,
            max_range: int(&shot.arrow_range),
            speed: int(&shot.arrow_speed),
            width: aoe(&shot.arrow_width),
            tree_width: aoe(&shot.tree_width),
            vision_radius: aoe(&shot.vision_radius),
            vision_ticks: ticks(&shot.vision_duration).min(u32::from(u16::MAX)) as u16,
            base_damage: scale(i64::from(int(&shot.powershot_damage))) as i32,
            damage_reduction_pct: int(&shot.damage_reduction).clamp(0, 100),
            slow_pct: (i64::from(int(&shot.slow)) * charge / 100) as i32,
            slow_ticks: scale(i64::from(ticks(&shot.slow_duration))) as u32,
            execute_pct,
            amp_bp: self.outgoing_spell_amp_bp(Some(caster), Dk::Magical),
            hits: 0,
            struck: Vec::new(),
        })
    }

    /// E — Windrun: grants 100% evasion, +50% movement speed, and phased movement.
    pub(crate) fn cast_windrun(&mut self, caster: Entity, lvl: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let ms_pct = self.lv_int(caster, &WINDRUNNER_WINDRUN_V.movespeed_bonus_pct, lvl) as i16;
        let evasion = self.lv_int(caster, &WINDRUNNER_WINDRUN_V.evasion_pct_tooltip, lvl) as i16;
        let undispellable = self.lv_int(caster, &WINDRUNNER_WINDRUN_V.cannot_be_dispelled, lvl) > 0;
        let dur = self.lv_ticks(caster, &WINDRUNNER_WINDRUN_V.ability_duration, lvl);
        self.apply_ability_stat_mod(
            caster,
            Mk::stat_mod(
                Ef::WINDRUN,
                StatDelta {
                    move_speed_pct: ms_pct,
                    evasion_pct: evasion,
                    ..StatDelta::ZERO
                },
                ModFlags::PHASED.and(ModFlags::UNDISPELLABLE.when(undispellable)),
            ),
            Some(caster),
            Ab::WINDRUN,
            Some(dur),
        );
        true
    }

    /// D — Gale Force (Shard): creates a directional wind zone continuously pushing enemies.
    pub(crate) fn cast_gale_force(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        if !self.has_shard(caster) {
            return false;
        }
        let aim = match target {
            Target::Vector { start, .. } => Target::Pos(start),
            _ => target,
        };
        let Some((origin, center, team)) =
            self.validate_point_cast(caster, Ab::GALE_FORCE, aim, None)
        else {
            return false;
        };
        let fallback = self
            .transform
            .get(caster)
            .map_or(bota_proto::Angle { brads: 0 }, |t| t.facing);
        let (dir_x_milli, dir_y_milli, _) = match target {
            Target::Vector { start, end } if end != start => unit_dir_milli(start, end, fallback),
            _ => unit_dir_milli(origin, center, fallback),
        };
        let radius = self.lv_aoe(caster, &WINDRUNNER_GALE_FORCE_V.radius, lvl);
        let wind_strength = self.lv_int(caster, &WINDRUNNER_GALE_FORCE_V.wind_strength, lvl);
        let push_per_tick = (wind_strength / rules::TICKS_PER_SECOND as i32).max(1);
        let ticks_left = self
            .lv_ticks(caster, &WINDRUNNER_GALE_FORCE_V.duration, lvl)
            .clamp(1, u32::from(u16::MAX)) as u16;
        self.register_owned_record(GaleZone {
            caster,
            team,
            center,
            dir_x_milli,
            dir_y_milli,
            radius,
            push_per_tick,
            ticks_left,
        });
        true
    }

    /// R — Focus Fire: rapidly attacks the target unit with bonus attack speed while moving.
    pub(crate) fn cast_focusfire(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::FOCUSFIRE, target, None, false) else {
            return false;
        };
        if !self.hostile(caster, uc.target) {
            return false;
        }
        let dur = self.lv_ticks(caster, &WINDRUNNER_FOCUSFIRE_V.ability_duration, lvl);
        self.apply_ability_mod(
            caster,
            Mk::state(Ef::FOCUSFIRE, ModFlags::NONE),
            Some(caster),
            Ab::FOCUSFIRE,
            Some(dur),
        );
        self.windrunner.focus_fires.retain(|f| f.caster != caster);
        if self.windrunner.focus_fires.len() >= MAX_FOCUS_FIRES {
            let oldest = self.windrunner.focus_fires.remove(0);
            self.remove_focus_fire_effect(oldest.caster, RemovalReason::Teardown);
        }
        self.windrunner.focus_fires.push(FocusFireState {
            caster,
            target: uc.target,
            level: lvl as u8,
            next_attack_tick: self.tick,
        });
        self.ensure_stats(caster);
        true
    }

    /// F — Cancel Focus Fire: immediately stops active Focus Fire auto-attacking.
    pub(crate) fn cast_focusfire_cancel(&mut self, caster: Entity) -> bool {
        let had = self
            .windrunner
            .focus_fires
            .iter()
            .any(|f| f.caster == caster);
        if !had {
            return false;
        }
        self.windrunner.focus_fires.retain(|f| f.caster != caster);
        self.remove_focus_fire_effect(caster, RemovalReason::Consumed);
        true
    }

    fn remove_focus_fire_effect(&mut self, caster: Entity, reason: RemovalReason) {
        self.remove_modifiers_where(caster, reason, |h| h.kind.effect_id() == Ef::FOCUSFIRE);
    }

    /// Innate — Tailwind: grants a stack of bonus movement speed on ability cast (and on attack
    /// with Aghanim's Scepter).
    pub(crate) fn grant_tailwind_stack(&mut self, caster: Entity) {
        if self.carried_level(caster, Ab::TAILWIND) == 0
            || self.broken(caster)
            || self.wears_illusion(caster)
            || !self.alive(caster)
        {
            return;
        }
        let ms_bonus = self.lv_int(caster, &WINDRUNNER_TAILWIND_V.movespeed_bonus, 0) as i16;
        let dur = self.lv_ticks(caster, &WINDRUNNER_TAILWIND_V.duration, 0);
        let undispellable = self.lv_int(caster, &WINDRUNNER_TAILWIND_V.undispellable, 0) > 0;
        let dispel = if undispellable {
            CoreDispel::No
        } else {
            CoreDispel::Basic
        };
        let cur_stacks = self
            .modifiers
            .get(caster)
            .and_then(|m| {
                m.active().find_map(|h| match h.kind {
                    Mk::Stacks {
                        effect: Ef::TAILWIND,
                        stacks,
                        ..
                    } => Some(stacks),
                    _ => None,
                })
            })
            .unwrap_or(0);
        let next_stacks = cur_stacks.saturating_add(1).min(MAX_TAILWIND_STACKS);
        self.apply_ability_stat_mod(
            caster,
            Mk::Stacks {
                effect: Ef::TAILWIND,
                dispel,
                stacks: next_stacks,
                max_stacks: MAX_TAILWIND_STACKS,
                per_stack: StatDelta {
                    move_speed_pct: ms_bonus,
                    ..StatDelta::ZERO
                },
            },
            Some(caster),
            Ab::TAILWIND,
            Some(dur),
        );
    }

    /// Hook from `cast.rs::pay_for_ability` for Tailwind innate.
    /// Powershot grants Tailwind when the arrow fires (`powershot_fires`), not at channel start.
    pub(crate) fn on_ability_cast_windrunner(&mut self, caster: Entity, ability: Ab) {
        if ability != Ab::POWERSHOT {
            self.grant_tailwind_stack(caster);
        }
    }

    /// Hook from `strike.rs` when an attack lands: Scepter Tailwind grants a stack on attack.
    pub(crate) fn on_attack_landed_windrunner(&mut self, attacker: Entity) {
        if self.carried_level(attacker, Ab::TAILWIND) > 0
            && self.lv_int(attacker, &WINDRUNNER_TAILWIND_V.applies_on_attack, 0) > 0
        {
            self.grant_tailwind_stack(attacker);
        }
    }

    /// Hook from `fight.rs` when a unit dies: clears Focus Fire targeting `fallen` and applies
    /// L25L Focus Fire cooldown reduction on kill.
    pub(crate) fn on_unit_death_windrunner(&mut self, fallen: Entity) {
        if self.windrunner.focus_fires.is_empty() {
            return;
        }
        let mut ended = Vec::new();
        self.windrunner.focus_fires.retain(|f| {
            if f.target == fallen {
                ended.push((f.caster, usize::from(f.level)));
                false
            } else {
                true
            }
        });
        for (caster, lvl) in ended {
            self.remove_focus_fire_effect(caster, RemovalReason::Teardown);
            let cd_red = self.lv_ticks(
                caster,
                &WINDRUNNER_FOCUSFIRE_V.cooldown_reduction_per_kill,
                lvl,
            );
            if cd_red > 0
                && let Some(book) = self.abilities.get_mut(caster)
            {
                for slot in &mut book.slots {
                    if slot.id == Ab::FOCUSFIRE {
                        slot.cooldown = slot.cooldown.saturating_sub(cd_red);
                    }
                }
            }
            self.ensure_stats(caster);
        }
    }

    /// Teardown hook for Windranger state on death, reincarnation, reset, or despawn.
    pub(crate) fn teardown_windrunner(&mut self, entity: Entity, full: bool) {
        self.windrunner
            .powershot_channels
            .retain(|c| c.caster != entity);
        let mut ended = Vec::new();
        self.windrunner.focus_fires.retain(|f| {
            if f.caster == entity || f.target == entity {
                ended.push(f.caster);
                false
            } else {
                true
            }
        });
        for caster in ended {
            self.remove_focus_fire_effect(caster, RemovalReason::Teardown);
        }
        if full {
            self.windrunner
                .shackles
                .retain(|s| s.caster != entity && s.missile != entity);
        }
    }

    /// Per-tick Windranger update: advances Powershot arrows, Gale Force zones, and Focus Fire.
    pub(crate) fn tick_windrunner(&mut self) {
        self.tick_powershot_arrows();
        self.tick_gale_zones();
        self.tick_focus_fires();
    }

    fn tick_powershot_arrows(&mut self) {
        self.advance_owned_records(|world, arrow: &mut PowershotArrow| {
            world.advance_powershot(arrow);
            let still_flying = arrow.traveled < arrow.max_range;
            if !still_flying {
                world.end_powershot_flight(arrow);
            }
            still_flying
        });
    }

    pub(in crate::game) fn end_powershot_flight(&mut self, arrow: &PowershotArrow) {
        if let Some(body) = arrow.body
            && let Some(at) = self.pos(body)
        {
            self.finish_linear_flight(body, at, None, FlightEnd::Expired);
        }
    }

    fn advance_powershot(&mut self, arrow: &mut PowershotArrow) {
        let position = |traveled| {
            offset_by_milli(arrow.origin, arrow.dir_x_milli, arrow.dir_y_milli, traveled)
        };
        let from = position(arrow.traveled);
        let step = (arrow.speed / rules::TICKS_PER_SECOND as i32).max(1);
        arrow.traveled = arrow.traveled.saturating_add(step).min(arrow.max_range);
        let to = position(arrow.traveled);
        if let Some(body) = arrow.body {
            self.move_linear_flight(body, to);
        }
        self.fell_trees_along(from, to, arrow.tree_width, arrow.caster);
        if arrow.vision_radius > 0 && arrow.vision_ticks > 0 {
            self.add_fow_viewer(
                arrow.team,
                to,
                arrow.vision_radius,
                u32::from(arrow.vision_ticks),
            );
        }
        self.hit_powershot_targets(arrow, from, to);
    }

    fn hit_powershot_targets(&mut self, arrow: &mut PowershotArrow, from: Vec2, to: Vec2) {
        let candidates = self.take_entity_snapshot();
        let mut hits: Vec<(i64, Entity)> = Vec::new();
        for other in candidates.iter().copied() {
            if arrow.struck.contains(&other)
                || !self.alive(other)
                || self.team.get(other).is_none_or(|&team| team == arrow.team)
                || !self
                    .kind
                    .get(other)
                    .is_some_and(|&kind| kind_def(kind).struck_by_area_spells)
                || self
                    .stats
                    .get(other)
                    .is_some_and(|stats| stats.invulnerable || stats.out_of_world)
            {
                continue;
            }
            let Some(target_pos) = self.pos(other) else {
                continue;
            };
            let hull = self.hull.get(other).map_or(0, |hull| hull.bound.to_int());
            let pad = i64::from(rules::units(arrow.width + hull).raw);
            if segment_distance_squared(target_pos, from, to) <= pad.saturating_mul(pad) {
                hits.push((from.distance_squared(target_pos), other));
            }
        }
        self.recycle_entity_snapshot(candidates);
        hits.sort_unstable_by_key(|&(dist_sq, entity)| (dist_sq, entity.index().0));
        for (_, other) in hits {
            self.hit_powershot_target(arrow, other);
        }
    }

    fn hit_powershot_target(&mut self, arrow: &mut PowershotArrow, target: Entity) {
        arrow.struck.push(target);
        let mut damage = i64::from(arrow.base_damage);
        let mut slow = i64::from(arrow.slow_pct);
        let mut execute_bp = i64::from(arrow.execute_pct) * 100;
        let keep = i64::from(100 - arrow.damage_reduction_pct);
        for _ in 0..arrow.hits {
            damage = damage * keep / 100;
            slow = slow * keep / 100;
            execute_bp = execute_bp * keep / 100;
        }
        arrow.hits = arrow.hits.saturating_add(1);
        let damage = damage.max(0) as i32;
        let execute_pct = (execute_bp / 100).max(0) as i32;
        self.queue_powershot_hit(arrow, target, damage, execute_pct);
        let slow_pct = (slow / 100) as i16;
        if arrow.slow_ticks > 0 && slow_pct > 0 {
            self.apply_ability_stat_mod(
                target,
                Mk::stat_mod(
                    Ef::POWERSHOT_SLOW,
                    StatDelta {
                        move_speed_pct: -slow_pct,
                        ..StatDelta::ZERO
                    },
                    ModFlags::NONE,
                ),
                Some(arrow.caster),
                Ab::POWERSHOT,
                Some(arrow.slow_ticks),
            );
        }
    }

    fn queue_powershot_hit(
        &mut self,
        arrow: &PowershotArrow,
        target: Entity,
        damage: i32,
        execute_pct: i32,
    ) {
        let source = Some(arrow.caster);
        let ability = Ab::POWERSHOT;
        if execute_pct > 0
            && self.is_non_illusion_hero(target)
            && !self.blocks_instant_effect(target, false)
        {
            let inflictor = Some(Inflictor::Ability(ability));
            let amp = (arrow.amp_bp + self.stolen_spell_amp_bp(source, ability))
                .saturating_add(self.devour_spell_amp_bp(source, inflictor));
            let effect = HitEffect::ExecuteBelowHealth {
                percent: execute_pct,
            };
            self.hits.push_back(
                Hit::spell(source, inflictor, target, damage, Dk::Magical, amp).with_effect(effect),
            );
        } else {
            self.push_spell_hit(source, ability, target, damage, Dk::Magical, arrow.amp_bp);
        }
    }

    fn tick_gale_zones(&mut self) {
        self.advance_owned_records(Self::advance_gale_zone);
    }

    fn advance_gale_zone(&mut self, zone: &mut GaleZone) -> bool {
        let rad_raw = i64::from(rules::units(zone.radius).raw);
        let rad_sq = rad_raw.saturating_mul(rad_raw);
        let candidates = self.take_entity_snapshot();
        for other in candidates.iter().copied() {
            if !self.alive(other)
                || self.team.get(other).is_none_or(|&t| t == zone.team)
                || !self.kind.get(other).is_some_and(|&kind| {
                    kind != UnitKind::Courier && kind_def(kind).struck_by_area_spells
                })
                || self.blocks_instant_effect(other, false)
                || self.stats.get(other).is_some_and(|s| {
                    s.invulnerable || s.out_of_world || s.spell_immune || s.forced_move_immune
                })
            {
                continue;
            }
            let Some(pos) = self.pos(other) else {
                continue;
            };
            let dx = i64::from(pos.x.raw) - i64::from(zone.center.x.raw);
            let dy = i64::from(pos.y.raw) - i64::from(zone.center.y.raw);
            if dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy)) <= rad_sq {
                let next =
                    offset_by_milli(pos, zone.dir_x_milli, zone.dir_y_milli, zone.push_per_tick);
                let landing = self.resolve_landing_for(other, next);
                if landing.cleared
                    && let Some(t) = self.transform.get_mut(other)
                {
                    t.step_to(landing.at);
                }
            }
        }
        self.recycle_entity_snapshot(candidates);

        zone.ticks_left = zone.ticks_left.saturating_sub(1);
        zone.ticks_left > 0
    }

    fn can_focus_fire_at(&self, caster: Entity, target: Entity) -> bool {
        self.can_see_of(caster, target)
            && !self.held(caster)
            && !self.disarmed(caster)
            && !self.hexed(caster)
            && !self.is_channelling(caster)
            && !self.feared(caster)
            && !self.taunted(caster)
            && !self.is_cycloned(caster)
            && !self.is_out_of_world(caster)
            && !self.attack_immune(target)
            && self
                .stats
                .get(target)
                .is_some_and(|stats| !stats.invulnerable && !stats.out_of_world)
            && self
                .stats
                .get(caster)
                .is_some_and(|stats| self.within_reach(caster, target, stats.attack_range))
    }

    pub(crate) fn focus_fire_replaces_swing(&self, caster: Entity, target: Entity) -> bool {
        self.windrunner
            .focus_fires
            .iter()
            .any(|f| f.caster == caster && f.target == target)
            && self.has_effect(caster, Ef::FOCUSFIRE)
            && self.can_focus_fire_at(caster, target)
    }

    fn tick_focus_fires(&mut self) {
        if self.windrunner.focus_fires.is_empty() {
            return;
        }
        let mut ffs = std::mem::take(&mut self.windrunner.focus_fires);
        let mut kept = Vec::with_capacity(ffs.len());
        for mut ff in ffs.drain(..) {
            if !self.has_effect(ff.caster, Ef::FOCUSFIRE)
                || !self.alive(ff.caster)
                || !self.alive(ff.target)
            {
                self.remove_focus_fire_effect(ff.caster, RemovalReason::Teardown);
                continue;
            }
            if self.tick >= ff.next_attack_tick
                && self.can_focus_fire_at(ff.caster, ff.target)
                && let Some(st) = self.stats.get(ff.caster).copied()
            {
                let lvl = usize::from(ff.level);
                let bonus_as =
                    self.lv_int(ff.caster, &WINDRUNNER_FOCUSFIRE_V.bonus_attack_speed, lvl);
                let dmg_red = self.lv_int(
                    ff.caster,
                    &WINDRUNNER_FOCUSFIRE_V.focusfire_damage_reduction,
                    lvl,
                );
                let damage_scale_bp = ((100 + dmg_red).clamp(1, 100) * 100) as u16;
                let proj_speed = self
                    .def
                    .get(ff.caster)
                    .and_then(|d| d.0.projectile_speed)
                    .map(bota_proto::Fixed::from_int);
                let mut spec = InstantAttackSpec::with_procs(ff.caster, ff.target);
                spec.damage_scale_bp = damage_scale_bp;
                spec.item_potency = Some(bota_core::ItemPotency::from_percent(self.lv_int(
                    ff.caster,
                    &WINDRUNNER_FOCUSFIRE_V.focusfire_attack_effectiveness,
                    lvl,
                )
                    as u8));
                spec.projectile_speed = proj_speed;
                self.perform_instant_attack(spec);

                let eff_as = (st.attack_speed.to_int() + bonus_as).clamp(20, 700);
                let bat_ms = self.def.get(ff.caster).map_or(1500, |d| d.0.attack_time);
                let interval_ticks =
                    ((i64::from(bat_ms) * i64::from(rules::TICKS_PER_SECOND) * 100)
                        / (1000 * i64::from(eff_as)))
                    .max(1) as u32;
                ff.next_attack_tick = self.tick.saturating_add(interval_ticks);
            }
            kept.push(ff);
        }
        self.windrunner.focus_fires = kept;
    }
}

fn in_shackle_cone(
    origin: Vec2,
    point: Vec2,
    dir_x_milli: i32,
    dir_y_milli: i32,
    max_sq: i64,
) -> Option<i64> {
    let dx = i64::from(point.x.raw) - i64::from(origin.x.raw);
    let dy = i64::from(point.y.raw) - i64::from(origin.y.raw);
    let dist_sq = dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy));
    if dist_sq == 0 || dist_sq > max_sq {
        return None;
    }
    let dot = dx
        .saturating_mul(i64::from(dir_x_milli))
        .saturating_add(dy.saturating_mul(i64::from(dir_y_milli)));
    if dot <= 0 {
        return None;
    }
    let dist = ((dist_sq as u64).isqrt() as i64).max(1);
    // `dot / 1000 >= dist * SHACKLE_COS_MILLI / 1000` => `dot >= dist * SHACKLE_COS_MILLI`
    if dot >= dist.saturating_mul(SHACKLE_COS_MILLI) {
        Some(dist_sq)
    } else {
        None
    }
}
