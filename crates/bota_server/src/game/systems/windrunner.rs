//! Windranger (`npc_dota_hero_windrunner`) abilities: Shackleshot, Powershot, Windrun,
//! Gale Force (Shard), Focus Fire (+ Cancel), and Tailwind (innate).

use bota_core::heroes::windrunner::data::{
    WINDRUNNER_FOCUSFIRE, WINDRUNNER_GALE_FORCE, WINDRUNNER_POWERSHOT, WINDRUNNER_SHACKLESHOT,
    WINDRUNNER_TAILWIND, WINDRUNNER_WINDRUN,
};
use bota_core::{
    Dispel as CoreDispel, ModFlags, ModifierKind as Mk, StatDelta, kind_def, rules,
    segment_distance_squared,
};
use bota_proto::{
    AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Inflictor, Target, Team, UnitKind, Vec2,
};

use super::ground_wave::{offset_by_milli, unit_dir_milli};
use crate::engine::{Entity, Fnv, StateHash, state_hash};
use crate::game::{InstantAttackSpec, RemovalReason, TrackingPayload, TrackingProjectile, World};

const MAX_SHACKLE_ORIGINS: usize = 64;
const MAX_POWERSHOT_ARROWS: usize = 32;
const MAX_GALE_ZONES: usize = 16;
const MAX_FOCUS_FIRES: usize = 16;
const MAX_TAILWIND_STACKS: u16 = 10;
/// `cos(23°) * 1000` for Shackleshot's 23-degree half-angle latch cone.
const SHACKLE_COS_MILLI: i64 = 920;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShackleOrigin {
    pub missile: Entity,
    pub caster: Entity,
    pub origin: Vec2,
    pub level: u8,
}

state_hash!(ShackleOrigin {
    missile,
    caster,
    origin,
    level
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PowershotChannel {
    pub caster: Entity,
    pub target_pos: Vec2,
    pub level: u8,
    pub elapsed_ticks: u16,
    pub max_ticks: u16,
}

state_hash!(PowershotChannel {
    caster,
    target_pos,
    level,
    elapsed_ticks,
    max_ticks
});

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PowershotArrow {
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
    pub slow_pct: i16,
    pub slow_ticks: u32,
    pub execute_pct: i32,
    pub amp_bp: i32,
    pub hits: u16,
    pub struck: Vec<Entity>,
}

state_hash!(PowershotArrow {
    caster,
    team,
    origin,
    dir_x_milli,
    dir_y_milli,
    traveled,
    max_range,
    speed,
    width,
    tree_width,
    vision_radius,
    vision_ticks,
    base_damage,
    damage_reduction_pct,
    slow_pct,
    slow_ticks,
    execute_pct,
    amp_bp,
    hits,
    struck
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

state_hash!(GaleZone {
    caster,
    team,
    center,
    dir_x_milli,
    dir_y_milli,
    radius,
    push_per_tick,
    ticks_left
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FocusFireState {
    pub caster: Entity,
    pub target: Entity,
    pub level: u8,
    pub next_attack_tick: u32,
}

state_hash!(FocusFireState {
    caster,
    target,
    level,
    next_attack_tick
});

/// Match-scoped Windranger runtime state; contributes zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WindrunnerState {
    pub shackles: Vec<ShackleOrigin>,
    pub powershot_channels: Vec<PowershotChannel>,
    pub powershot_arrows: Vec<PowershotArrow>,
    pub gale_zones: Vec<GaleZone>,
    pub focus_fires: Vec<FocusFireState>,
}

impl StateHash for WindrunnerState {
    fn state_hash(&self, h: &mut Fnv) {
        if !self.shackles.is_empty() {
            h.u8(0x82);
            self.shackles.state_hash(h);
        }
        if !self.powershot_channels.is_empty() {
            h.u8(0x83);
            self.powershot_channels.state_hash(h);
        }
        if !self.powershot_arrows.is_empty() {
            h.u8(0x84);
            self.powershot_arrows.state_hash(h);
        }
        if !self.gale_zones.is_empty() {
            h.u8(0x85);
            self.gale_zones.state_hash(h);
        }
        if !self.focus_fires.is_empty() {
            h.u8(0x86);
            self.focus_fires.state_hash(h);
        }
    }
}

#[cfg(test)]
impl crate::engine::Specimen for WindrunnerState {
    fn low() -> Self {
        Self::default()
    }
    fn high() -> Self {
        Self {
            shackles: vec![crate::engine::Specimen::high()],
            powershot_channels: vec![crate::engine::Specimen::high()],
            powershot_arrows: vec![PowershotArrow {
                caster: crate::engine::Specimen::high(),
                team: Team::Dire,
                origin: Vec2::ZERO,
                dir_x_milli: 1000,
                dir_y_milli: 0,
                traveled: 100,
                max_range: 3000,
                speed: 3000,
                width: 125,
                tree_width: 50,
                vision_radius: 400,
                vision_ticks: 100,
                base_damage: 470,
                damage_reduction_pct: 15,
                slow_pct: 40,
                slow_ticks: 90,
                execute_pct: 16,
                amp_bp: 10_000,
                hits: 1,
                struck: vec![crate::engine::Specimen::high()],
            }],
            gale_zones: vec![crate::engine::Specimen::high()],
            focus_fires: vec![crate::engine::Specimen::high()],
        }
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
        let speed = self.ab_int(caster, &WINDRUNNER_SHACKLESHOT, "arrow_speed", lvl);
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
        if !reflected {
            self.reflect_shackleshot(proj, source_team, entry.level);
        }
        if !self.projectile_spell_blocked(missile, target) {
            self.latch_shackleshot(entry, target, source_team);
        }
    }

    fn reflect_shackleshot(&mut self, proj: TrackingProjectile, source_team: Team, level: u8) {
        let target = proj.target;
        let Some(target_team) = self
            .team
            .get(target)
            .copied()
            .filter(|&team| team != source_team)
        else {
            return;
        };
        if self.item_wave_c.reflecting
            || !self.alive(proj.owner)
            || !self.has_echo_shell(target)
            || self.windrunner.shackles.len() >= MAX_SHACKLE_ORIGINS
        {
            return;
        }
        let from = self.pos(target).unwrap_or(proj.last_pos);
        let to = self.pos(proj.owner).unwrap_or(from);
        let missile = self.spawn_tracking_projectile(
            from,
            target_team,
            TrackingProjectile {
                owner: target,
                target: proj.owner,
                last_pos: to,
                speed: proj.speed,
                disjointable: proj.disjointable,
                payload: TrackingPayload::SpellHit {
                    lance_summon: None,
                    ability: Ab::SHACKLESHOT,
                    damage: 0,
                    damage_kind: Dk::Magical,
                    damage_amp_bp: rules::NOMINAL_BP,
                    stun_ticks: 0,
                    modifier: None,
                    modifier_ticks: 0,
                    aoe_radius: 0,
                    pierces_bkb: false,
                    blockable: true,
                    reflected: true,
                    source_team: target_team,
                },
            },
        );
        self.windrunner.shackles.push(ShackleOrigin {
            missile,
            caster: target,
            origin: from,
            level,
        });
        if self.has_effect(target, Ef::COUNTERSPELL) {
            self.on_counterspell_reflect(target, proj.owner);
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
        let distance = self.ab_int(caster, &WINDRUNNER_SHACKLESHOT, "shackle_distance", level);
        let secondary =
            self.find_shackle_unit(caster, source_team, target, target_pos, (dx, dy), distance);
        let (modifier, duration) =
            if secondary.is_some() || self.find_shackle_tree(target_pos, dx, dy, distance) {
                (
                    Mk::StatMod {
                        effect: Ef::SHACKLESHOT,
                        dispel: CoreDispel::Strong,
                        stackable: false,
                        delta: StatDelta::ZERO,
                        flags: ModFlags::STUNNED,
                    },
                    self.ab_ticks(caster, &WINDRUNNER_SHACKLESHOT, "stun_duration", level),
                )
            } else {
                let duration =
                    self.ab_ticks(caster, &WINDRUNNER_SHACKLESHOT, "fail_stun_duration", level);
                if duration == 0 {
                    return;
                }
                (Mk::Stunned, duration)
            };
        for on in std::iter::once(target).chain(secondary) {
            self.apply_ability_mod(on, modifier, Some(caster), Ab::SHACKLESHOT, Some(duration));
            self.refresh_stats_of(on);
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
        let Some(arrow) = self.charged_powershot_arrow(channel) else {
            return;
        };
        if self.windrunner.powershot_arrows.len() >= MAX_POWERSHOT_ARROWS {
            self.windrunner.powershot_arrows.remove(0);
        }
        self.windrunner.powershot_arrows.push(arrow);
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
        let int = |key| self.ab_int(caster, &WINDRUNNER_POWERSHOT, key, level);
        let ticks = |key| self.ab_ticks(caster, &WINDRUNNER_POWERSHOT, key, level);
        let aoe = |key| self.ab_aoe(caster, &WINDRUNNER_POWERSHOT, key, level);
        let min_execute = int("min_execute_threshold");
        let max_execute = int("max_execute_threshold");
        let execute_pct = if max_execute > 0 {
            min_execute + scale(i64::from(max_execute - min_execute)) as i32
        } else {
            0
        };

        Some(PowershotArrow {
            caster,
            team,
            origin,
            dir_x_milli,
            dir_y_milli,
            traveled: 0,
            max_range: int("arrow_range"),
            speed: int("arrow_speed"),
            width: aoe("arrow_width"),
            tree_width: aoe("tree_width"),
            vision_radius: aoe("vision_radius"),
            vision_ticks: ticks("vision_duration").min(u32::from(u16::MAX)) as u16,
            base_damage: scale(i64::from(int("powershot_damage"))) as i32,
            damage_reduction_pct: int("damage_reduction").clamp(0, 100),
            slow_pct: int("slow") as i16,
            slow_ticks: scale(i64::from(ticks("slow_duration"))) as u32,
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
        let ms_pct = self.ab_int(caster, &WINDRUNNER_WINDRUN, "movespeed_bonus_pct", lvl) as i16;
        let evasion = self.ab_int(caster, &WINDRUNNER_WINDRUN, "evasion_pct_tooltip", lvl) as i16;
        let undispellable =
            self.ab_int(caster, &WINDRUNNER_WINDRUN, "cannot_be_dispelled", lvl) > 0;
        let dur = self.ab_ticks(caster, &WINDRUNNER_WINDRUN, "AbilityDuration", lvl);
        self.apply_ability_mod(
            caster,
            Mk::StatMod {
                effect: Ef::WINDRUN,
                dispel: if undispellable {
                    CoreDispel::No
                } else {
                    CoreDispel::Basic
                },
                stackable: false,
                delta: StatDelta {
                    move_speed_pct: ms_pct,
                    evasion_pct: evasion,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::PHASED,
            },
            Some(caster),
            Ab::WINDRUN,
            Some(dur),
        );
        self.refresh_stats_of(caster);
        true
    }

    /// D — Gale Force (Shard): creates a directional wind zone continuously pushing enemies.
    pub(crate) fn cast_gale_force(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        if !self.has_shard(caster) {
            return false;
        }
        let Some((origin, center, team)) =
            self.validate_point_cast(caster, Ab::GALE_FORCE, target, None)
        else {
            return false;
        };
        let fallback = self
            .transform
            .get(caster)
            .map_or(bota_proto::Angle { brads: 0 }, |t| t.facing);
        let (dir_x_milli, dir_y_milli, _) = unit_dir_milli(origin, center, fallback);
        let radius = self.ab_aoe(caster, &WINDRUNNER_GALE_FORCE, "radius", lvl);
        let wind_strength = self.ab_int(caster, &WINDRUNNER_GALE_FORCE, "wind_strength", lvl);
        let push_per_tick = (wind_strength / rules::TICKS_PER_SECOND as i32).max(1);
        let ticks_left = self
            .ab_ticks(caster, &WINDRUNNER_GALE_FORCE, "duration", lvl)
            .clamp(1, u32::from(u16::MAX)) as u16;
        if self.windrunner.gale_zones.len() >= MAX_GALE_ZONES {
            self.windrunner.gale_zones.remove(0);
        }
        self.windrunner.gale_zones.push(GaleZone {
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
        let dur = self.ab_ticks(caster, &WINDRUNNER_FOCUSFIRE, "AbilityDuration", lvl);
        self.apply_ability_mod(
            caster,
            Mk::StatMod {
                effect: Ef::FOCUSFIRE,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::NONE,
            },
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
        self.refresh_stats_of(caster);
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
        let ms_bonus = self.ab_int(caster, &WINDRUNNER_TAILWIND, "movespeed_bonus", 0) as i16;
        let dur = self.ab_ticks(caster, &WINDRUNNER_TAILWIND, "duration", 0);
        let undispellable = self.ab_int(caster, &WINDRUNNER_TAILWIND, "undispellable", 0) > 0;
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
        self.apply_ability_mod(
            caster,
            Mk::Stacks {
                effect: Ef::TAILWIND,
                dispel,
                stacks: next_stacks,
                max_stacks: MAX_TAILWIND_STACKS,
                per_stack: StatDelta {
                    move_speed: ms_bonus,
                    ..StatDelta::ZERO
                },
            },
            Some(caster),
            Ab::TAILWIND,
            Some(dur),
        );
        self.refresh_stats_of(caster);
    }

    /// Hook from `cast.rs::pay_for_ability` for Tailwind innate.
    pub(crate) fn on_ability_cast_windrunner(&mut self, caster: Entity) {
        self.grant_tailwind_stack(caster);
    }

    /// Hook from `strike.rs` when an attack lands: Scepter Tailwind grants a stack on attack.
    pub(crate) fn on_attack_landed_windrunner(&mut self, attacker: Entity) {
        if self.carried_level(attacker, Ab::TAILWIND) > 0
            && self.ab_int(attacker, &WINDRUNNER_TAILWIND, "applies_on_attack", 0) > 0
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
            let cd_red = self.ab_ticks(
                caster,
                &WINDRUNNER_FOCUSFIRE,
                "cooldown_reduction_per_kill",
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
            self.refresh_stats_of(caster);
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
            self.windrunner
                .powershot_arrows
                .retain(|a| a.caster != entity);
            self.windrunner.gale_zones.retain(|z| z.caster != entity);
        }
    }

    /// Per-tick Windranger update: advances Powershot arrows, Gale Force zones, and Focus Fire.
    pub(crate) fn tick_windrunner(&mut self) {
        self.tick_powershot_arrows();
        self.tick_gale_zones();
        self.tick_focus_fires();
    }

    fn tick_powershot_arrows(&mut self) {
        let mut arrows = std::mem::take(&mut self.windrunner.powershot_arrows);
        arrows.retain_mut(|arrow| {
            self.advance_powershot(arrow);
            arrow.traveled < arrow.max_range
        });
        self.windrunner.powershot_arrows = arrows;
    }

    fn advance_powershot(&mut self, arrow: &mut PowershotArrow) {
        let position = |traveled| {
            offset_by_milli(arrow.origin, arrow.dir_x_milli, arrow.dir_y_milli, traveled)
        };
        let from = position(arrow.traveled);
        let step = (arrow.speed / rules::TICKS_PER_SECOND as i32).max(1);
        arrow.traveled = arrow.traveled.saturating_add(step).min(arrow.max_range);
        let to = position(arrow.traveled);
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
                self.hit_powershot_target(arrow, other);
            }
        }
        self.recycle_entity_snapshot(candidates);
    }

    fn hit_powershot_target(&mut self, arrow: &mut PowershotArrow, target: Entity) {
        arrow.struck.push(target);
        let mut damage = i64::from(arrow.base_damage);
        let keep = i64::from(100 - arrow.damage_reduction_pct);
        for _ in 0..arrow.hits {
            damage = damage * keep / 100;
        }
        arrow.hits = arrow.hits.saturating_add(1);
        let damage = damage.max(0) as i32;
        self.push_spell_hit(
            Some(arrow.caster),
            Ab::POWERSHOT,
            target,
            damage,
            Dk::Magical,
            arrow.amp_bp,
        );
        if arrow.slow_ticks > 0 && arrow.slow_pct > 0 {
            self.apply_ability_mod(
                target,
                Mk::StatMod {
                    effect: Ef::POWERSHOT_SLOW,
                    dispel: CoreDispel::Basic,
                    stackable: false,
                    delta: StatDelta {
                        move_speed_pct: -arrow.slow_pct,
                        ..StatDelta::ZERO
                    },
                    flags: ModFlags::NONE,
                },
                Some(arrow.caster),
                Ab::POWERSHOT,
                Some(arrow.slow_ticks),
            );
            self.refresh_stats_of(target);
        }
        self.execute_powershot_target(arrow, target, damage);
    }

    fn execute_powershot_target(&mut self, arrow: &PowershotArrow, target: Entity, damage: i32) {
        if arrow.execute_pct <= 0 || !self.is_real_hero(target) || self.is_debuff_immune(target) {
            return;
        }
        let (Some(health), Some(stats)) = (self.health.get(target), self.stats.get(target)) else {
            return;
        };
        let nominal = i64::from(rules::NOMINAL_BP);
        let amplified = (i64::from(damage) * i64::from(arrow.amp_bp) / nominal) as i32;
        let post_resist =
            (i64::from(amplified) * i64::from(rules::NOMINAL_BP - stats.magic_resist_bp) / nominal)
                .max(0) as i32;
        let remaining_hp = health.hp.to_int().saturating_sub(post_resist);
        let threshold =
            (i64::from(stats.max_hp.to_int()) * i64::from(arrow.execute_pct) / 100) as i32;
        if remaining_hp <= threshold {
            self.push_spell_hit(
                Some(arrow.caster),
                Ab::POWERSHOT,
                target,
                stats.max_hp.to_int().saturating_add(1000),
                Dk::Pure,
                rules::NOMINAL_BP,
            );
        }
    }

    fn tick_gale_zones(&mut self) {
        if self.windrunner.gale_zones.is_empty() {
            return;
        }
        let mut zones = std::mem::take(&mut self.windrunner.gale_zones);
        let mut kept = Vec::with_capacity(zones.len());
        for mut zone in zones.drain(..) {
            let rad_raw = i64::from(rules::units(zone.radius).raw);
            let rad_sq = rad_raw.saturating_mul(rad_raw);
            let candidates = self.take_entity_snapshot();
            for other in candidates.iter().copied() {
                if !self.alive(other)
                    || self.team.get(other).is_none_or(|&t| t == zone.team)
                    || !self.kind.get(other).is_some_and(|&kind| {
                        kind != UnitKind::Courier && kind_def(kind).struck_by_area_spells
                    })
                    || self.is_debuff_immune(other)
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
                    let next = offset_by_milli(
                        pos,
                        zone.dir_x_milli,
                        zone.dir_y_milli,
                        zone.push_per_tick,
                    );
                    let landing = self.resolve_landing_for(other, next);
                    if landing.cleared
                        && let Some(t) = self.transform.get_mut(other)
                    {
                        t.pos = landing.at;
                    }
                }
            }
            self.recycle_entity_snapshot(candidates);

            zone.ticks_left = zone.ticks_left.saturating_sub(1);
            if zone.ticks_left > 0 {
                kept.push(zone);
            }
        }
        self.windrunner.gale_zones = kept;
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
                    self.ab_int(ff.caster, &WINDRUNNER_FOCUSFIRE, "bonus_attack_speed", lvl);
                let dmg_red = self.ab_int(
                    ff.caster,
                    &WINDRUNNER_FOCUSFIRE,
                    "focusfire_damage_reduction",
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
