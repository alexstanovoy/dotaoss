//! Beastmaster (`npc_dota_hero_beastmaster`) abilities: Wild Axes, Call of the Wild
//! (Razorback, Raptor, Scepter Thunderhide), Inner Beast (innate), and Primal Roar.

use bota_core::heroes::beastmaster::data::{
    BEASTMASTER_INNER_BEAST, BEASTMASTER_PRIMAL_ROAR, BEASTMASTER_SUMMON_RAPTOR,
    BEASTMASTER_SUMMON_RAZORBACK, BEASTMASTER_SUMMON_THUNDERHIDE, BEASTMASTER_WILD_AXES,
};
use bota_core::heroes::beastmaster::{RAPTOR_UNITS, RAZORBACK_UNITS, THUNDERHIDE_UNIT};
use bota_core::{
    Dispel, ModFlags, ModifierKind, StatDelta, clamp_to_map, isqrt64, move_towards, per_tick, rules,
};
use bota_proto::{AbilityId, DamageKind, EffectId, Fixed, Inflictor, Target, Team, Vec2};

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::{Entity, Hit, HitEffect, Landed, Modifier, Push, PushPhase, UnitCast, World};

/// Hard per-owner cap on active Razorback Boars.
pub(crate) const MAX_RAZORBACKS_PER_OWNER: usize = 2;

/// Hard per-owner cap on active Raptors.
pub(crate) const MAX_RAPTORS_PER_OWNER: usize = 4;

/// Hard per-owner cap on active Scepter Thunderhides.
pub(crate) const MAX_THUNDERHIDES_PER_OWNER: usize = 1;

/// Global cap on concurrent Wild Axes boomerang flights.
const MAX_WILD_AXES: usize = 32;

const MAX_AXES_AMP: u16 = 64;
const SLAM_RADII: [i32; 3] = [550, 450, 350];
const SLAM_INTERVAL: u32 = 3 * rules::TICKS_PER_SECOND / 10;
const DRUM_MAX_STACKS: u16 = 20;
const DRUM_RADIUS: i32 = 1200;
const RESUMMON_LOCK: u32 = 3 * rules::TICKS_PER_SECOND;

/// One in-flight boomerang axe from Wild Axes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WildAxeFlight {
    pub owner: Entity,
    pub team: Team,
    pub start: Vec2,
    pub target: Vec2,
    pub prev_pos: Vec2,
    pub side: i8,
    pub tick_age: u16,
    pub half_ticks: u16,
    pub radius: i32,
    pub spread: i32,
    pub damage: i32,
    pub amp_tenths: i16,
    pub debuff_ticks: u32,
    pub amp_bp: i32,
    pub hit: Vec<Entity>,
}

state_hash!(WildAxeFlight {
    owner,
    team,
    start,
    target,
    prev_pos,
    side,
    tick_age,
    half_ticks,
    radius,
    spread,
    damage,
    amp_tenths,
    debuff_ticks,
    amp_bp,
    hit
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RaptorEgg {
    owner: Entity,
    level: u8,
    spawn_at: u32,
    phase: u16,
}

state_hash!(RaptorEgg {
    owner,
    level,
    spawn_at,
    phase
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RaptorClock {
    entity: Entity,
    owner: Entity,
    level: u8,
    angle_step: u16,
    dive_cd: u32,
    diving: Option<Entity>,
}

state_hash!(RaptorClock {
    entity,
    owner,
    level,
    angle_step,
    dive_cd,
    diving
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThunderhideClock {
    pub entity: Entity,
    pub owner: Entity,
    pub stacks: u16,
    decay_at: u32,
    last_damaged: Option<u32>,
    slam_at: u32,
    next_wave: u8,
}

state_hash!(ThunderhideClock {
    entity,
    owner,
    stacks,
    decay_at,
    last_damaged,
    slam_at,
    next_wave
});

/// Match-scoped Beastmaster runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BeastmasterState {
    pub axes: Vec<WildAxeFlight>,
    pub eggs: Vec<RaptorEgg>,
    pub raptors: Vec<RaptorClock>,
    pub thunderhides: Vec<ThunderhideClock>,
}

impl StateHash for BeastmasterState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.axes.is_empty()
            && self.eggs.is_empty()
            && self.raptors.is_empty()
            && self.thunderhides.is_empty()
        {
            return;
        }
        fnv.u8(0x7e);
        self.axes.state_hash(fnv);
        self.eggs.state_hash(fnv);
        self.raptors.state_hash(fnv);
        self.thunderhides.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for BeastmasterState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        let entity = Entity::high();
        let owner = Entity::low();
        Self {
            axes: vec![WildAxeFlight {
                owner,
                team: Team::Radiant,
                start: Vec2::ZERO,
                target: Vec2::ZERO,
                prev_pos: Vec2::ZERO,
                side: -1,
                tick_age: 3,
                half_ticks: 12,
                radius: 175,
                spread: 450,
                damage: 45,
                amp_tenths: 40,
                debuff_ticks: 300,
                amp_bp: rules::NOMINAL_BP,
                hit: vec![entity],
            }],
            eggs: vec![RaptorEgg {
                owner,
                level: 1,
                spawn_at: 30,
                phase: 60,
            }],
            raptors: vec![RaptorClock {
                entity,
                owner,
                level: 1,
                angle_step: 10,
                dive_cd: 30,
                diving: Some(owner),
            }],
            thunderhides: vec![ThunderhideClock {
                entity,
                owner,
                stacks: 2,
                decay_at: 50,
                last_damaged: Some(20),
                slam_at: 24,
                next_wave: 1,
            }],
        }
    }
}

/// Evaluates a quadratic Bezier curve `B(t)` at `t = num / den` in fixed-point world coords.
fn bezier_point(p0: Vec2, p1: Vec2, p2: Vec2, num: i64, den: i64) -> Vec2 {
    let u = den - num;
    let w0 = u * u;
    let w1 = 2 * u * num;
    let w2 = num * num;
    let denom = den * den;
    Vec2 {
        x: Fixed {
            raw: ((w0 * i64::from(p0.x.raw) + w1 * i64::from(p1.x.raw) + w2 * i64::from(p2.x.raw))
                / denom) as i32,
        },
        y: Fixed {
            raw: ((w0 * i64::from(p0.y.raw) + w1 * i64::from(p1.y.raw) + w2 * i64::from(p2.y.raw))
                / denom) as i32,
        },
    }
}

/// Computes the perpendicular unit-scaled offset vector `(nx, ny)` for `dir = to - from`.
fn perp_offset(from: Vec2, to: Vec2, scale_units: i32, side: i8) -> Vec2 {
    let dx = i64::from(to.x.raw) - i64::from(from.x.raw);
    let dy = i64::from(to.y.raw) - i64::from(from.y.raw);
    let len = isqrt64(dx * dx + dy * dy);
    let scale = i64::from(rules::units(scale_units).raw) * i64::from(side);
    if len == 0 {
        return Vec2 {
            x: Fixed { raw: 0 },
            y: Fixed { raw: scale as i32 },
        };
    }
    Vec2 {
        x: Fixed {
            raw: (-dy * scale / len) as i32,
        },
        y: Fixed {
            raw: (dx * scale / len) as i32,
        },
    }
}

/// 16-point deterministic integer sine table scaled by 1000 for Raptor orbit.
const SIN16: [i64; 16] = [
    0, 383, 707, 924, 1000, 924, 707, 383, 0, -383, -707, -924, -1000, -924, -707, -383,
];

impl World {
    /// Q — Wild Axes: throws 2 curving boomerang axes felling trees, dealing Magical damage
    /// (hits BKB'd enemies mitigated by MR) and stacking `WILD_AXES_AMP` incoming damage amp
    /// from Beastmaster and his units.
    pub(crate) fn cast_wild_axes(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        if self.beastmaster.axes.len() + 2 > MAX_WILD_AXES
            || (self
                .has_talent_key_for(caster, "special_bonus_unique_beastmaster_wild_axe_cooldown")
                && self.beastmaster.axes.iter().any(|axe| axe.owner == caster))
        {
            return false;
        }
        let Some((origin, aim, team)) =
            self.validate_point_cast(caster, AbilityId::WILD_AXES, target, None)
        else {
            return false;
        };
        let radius = self.ab_int(caster, &BEASTMASTER_WILD_AXES, "radius", level);
        let spread = self.ab_int(caster, &BEASTMASTER_WILD_AXES, "spread", level);
        let max_range = self
            .ab_int(caster, &BEASTMASTER_WILD_AXES, "range", level)
            .max(1);
        let damage = self.ab_int(caster, &BEASTMASTER_WILD_AXES, "axe_damage", level);
        let debuff_ticks = self.ab_ticks(caster, &BEASTMASTER_WILD_AXES, "duration", level);
        // `damage_amp` can be fractional (e.g. +1.5% from L10L talent) -> store in tenths of %.
        let amp_tenths = (self
            .ab_val(caster, &BEASTMASTER_WILD_AXES, "damage_amp", level)
            .0
            / 100) as i16;
        let min_ticks = self
            .ab_ticks(caster, &BEASTMASTER_WILD_AXES, "min_throw_duration", level)
            .max(4);
        let max_ticks = self
            .ab_ticks(caster, &BEASTMASTER_WILD_AXES, "max_throw_duration", level)
            .max(min_ticks);
        let dist = (isqrt64(origin.distance_squared(aim)) >> Fixed::FRAC_BITS) as i32;
        let half_ticks = (min_ticks
            + ((max_ticks - min_ticks) * dist.clamp(0, max_range) as u32) / max_range as u32)
            .clamp(4, u32::from(u16::MAX / 2)) as u16;
        let amp_bp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);

        for side in [-1i8, 1i8] {
            self.beastmaster.axes.push(WildAxeFlight {
                owner: caster,
                team,
                start: origin,
                target: aim,
                prev_pos: origin,
                side,
                tick_age: 0,
                half_ticks,
                radius,
                spread,
                damage,
                amp_tenths,
                debuff_ticks,
                amp_bp,
                hit: Vec::new(),
            });
        }
        true
    }

    /// W — Call of the Wild: Razorback: summons a controllable Boar with Poison attack slow.
    pub(crate) fn cast_summon_razorback(&mut self, caster: Entity, level: usize) -> bool {
        let Some(origin) = self.pos(caster) else {
            return false;
        };
        let lvl = level.min(RAZORBACK_UNITS.len() - 1);
        let dur = self.ab_ticks(caster, &BEASTMASTER_SUMMON_RAZORBACK, "duration", lvl);
        let pos = clamp_to_map(Vec2 {
            x: origin.x + rules::units(120),
            y: origin.y,
        });
        self.spawn_timed_summon(
            caster,
            AbilityId::SUMMON_RAZORBACK,
            &RAZORBACK_UNITS[lvl],
            pos,
            dur,
            None,
            MAX_RAZORBACKS_PER_OWNER,
        );
        true
    }

    pub(crate) fn cast_summon_raptor(&mut self, caster: Entity, level: usize) -> bool {
        if self.pos(caster).is_none() {
            return false;
        }
        let data = &BEASTMASTER_SUMMON_RAPTOR;
        let level = level.min(RAPTOR_UNITS.len() - 1);
        let count = self
            .ab_int(caster, data, "hawk_count", level)
            .clamp(1, MAX_RAPTORS_PER_OWNER as i32) as u16;
        let interval = self.ab_ticks(caster, data, "hawk_spawn_interval", level);
        self.beastmaster.eggs.retain(|egg| egg.owner != caster);
        for index in 0..count {
            let egg = RaptorEgg {
                owner: caster,
                level: level as u8,
                spawn_at: self.tick + u32::from(index) * interval,
                phase: index * 120 / count,
            };
            if index == 0 {
                self.hatch_raptor(egg);
            } else {
                self.beastmaster.eggs.push(egg);
            }
        }
        true
    }

    fn hatch_raptor(&mut self, egg: RaptorEgg) {
        let level = usize::from(egg.level);
        let Some(origin) = self.pos(egg.owner).filter(|_| self.alive(egg.owner)) else {
            return;
        };
        let pos = self.raptor_orbit_point(egg.owner, level, egg.phase, origin);
        let duration = self.ab_ticks(egg.owner, &BEASTMASTER_SUMMON_RAPTOR, "duration", level);
        let entity = self.spawn_timed_summon(
            egg.owner,
            AbilityId::SUMMON_RAPTOR,
            &RAPTOR_UNITS[level],
            pos,
            duration,
            None,
            MAX_RAPTORS_PER_OWNER,
        );
        self.beastmaster.raptors.push(RaptorClock {
            entity,
            owner: egg.owner,
            level: egg.level,
            angle_step: egg.phase,
            dive_cd: 0,
            diving: None,
        });
    }

    fn castable_thunderhide(&self, caster: Entity) -> bool {
        self.beastmaster.thunderhides.iter().all(|hide| {
            hide.owner != caster
                || !self.alive(hide.entity)
                || hide
                    .last_damaged
                    .is_none_or(|at| self.tick - at >= RESUMMON_LOCK)
        })
    }

    pub(crate) fn cast_summon_thunderhide(&mut self, caster: Entity, _level: usize) -> bool {
        let Some(origin) = self
            .pos(caster)
            .filter(|_| self.castable_thunderhide(caster))
        else {
            return false;
        };
        let cooldown = self.ab_ticks(
            caster,
            &BEASTMASTER_SUMMON_THUNDERHIDE,
            "thunderhide_slam_spawn_cooldown",
            0,
        );
        let pos = clamp_to_map(Vec2 {
            x: origin.x - rules::units(120),
            y: origin.y,
        });
        let entity = self.spawn_timed_summon(
            caster,
            AbilityId::SUMMON_THUNDERHIDE,
            &THUNDERHIDE_UNIT,
            pos,
            0,
            None,
            MAX_THUNDERHIDES_PER_OWNER,
        );
        self.give_summon_spell(entity, bota_core::NeutralAbility::Slam.id(), cooldown);
        self.beastmaster.thunderhides.push(ThunderhideClock {
            entity,
            owner: caster,
            stacks: 0,
            decay_at: 0,
            last_damaged: None,
            slam_at: 0,
            next_wave: SLAM_RADII.len() as u8,
        });
        self.refresh_stats_of(entity);
        self.fill_pools(entity);
        true
    }

    pub(crate) fn cast_thunderhide_slam(&mut self, caster: Entity, target: Target) -> Option<bool> {
        let hide = self
            .beastmaster
            .thunderhides
            .iter_mut()
            .find(|hide| hide.entity == caster)?;
        if target != Target::None || usize::from(hide.next_wave) < SLAM_RADII.len() {
            return Some(false);
        }
        hide.slam_at = self.tick;
        hide.next_wave = 0;
        Some(true)
    }

    /// R — Primal Roar: BKB-piercing stun + Magical damage on primary target, knocking aside
    /// and slowing secondary enemies along the path (`resolve_landing_for`), and hasting
    /// Beastmaster and all his controlled units.
    pub(crate) fn cast_primal_roar(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, AbilityId::PRIMAL_ROAR, target, None, false)
        else {
            return false;
        };
        let stun_ticks = self.ab_ticks(caster, &BEASTMASTER_PRIMAL_ROAR, "duration", level);
        let damage = self.ab_int(caster, &BEASTMASTER_PRIMAL_ROAR, "damage", level);
        let amp_bp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);

        // Primary target: BKB-piercing stun and Magical damage.
        self.apply_ability_mod(
            uc.target,
            ModifierKind::Stunned,
            Some(caster),
            AbilityId::PRIMAL_ROAR,
            Some(stun_ticks),
        );
        self.refresh_stats_of(uc.target);
        let mut primary_hit = Hit::spell(
            Some(caster),
            Some(Inflictor::Ability(AbilityId::PRIMAL_ROAR)),
            uc.target,
            damage,
            DamageKind::Magical,
            amp_bp,
        );
        primary_hit.pierces_immunity = true;
        self.hits.push_back(primary_hit);

        self.primal_roar_push_secondaries(caster, level, uc, amp_bp);
        self.primal_roar_haste_allies(caster, level);
        true
    }

    fn primal_roar_push_secondaries(
        &mut self,
        caster: Entity,
        level: usize,
        cast: UnitCast,
        amp: i32,
    ) {
        let data = &BEASTMASTER_PRIMAL_ROAR;
        let damage = self.ab_int(caster, data, "side_damage", level);
        let radius = self.ab_int(caster, data, "damage_radius", level);
        let slow = ModifierKind::StatMod {
            effect: EffectId::PRIMAL_ROAR_SLOW,
            dispel: Dispel::Basic,
            delta: StatDelta {
                move_speed_pct: self.ab_int(caster, data, "slow_movement_speed_pct", level) as i16,
                attack_speed: self.ab_int(caster, data, "slow_attack_speed_pct", level) as i16,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
            stackable: false,
        };
        let push_dist = self.ab_aoe(caster, data, "push_distance", level);
        let slow_ticks = self.ab_ticks(caster, data, "slow_duration", level);
        let push_ticks = self.ab_ticks(caster, data, "push_duration", level);
        for enemy in self.enemies_in_line(caster, cast.from, cast.to, radius, true) {
            if enemy == cast.target {
                continue;
            }
            self.push_spell_hit(
                Some(caster),
                AbilityId::PRIMAL_ROAR,
                enemy,
                damage,
                DamageKind::Magical,
                amp,
            );
            self.apply_ability_mod(
                enemy,
                slow,
                Some(caster),
                AbilityId::PRIMAL_ROAR,
                Some(slow_ticks),
            );
            self.refresh_stats_of(enemy);
            self.primal_roar_shove(caster, cast, enemy, push_dist, push_ticks);
        }
    }

    fn primal_roar_shove(
        &mut self,
        caster: Entity,
        cast: UnitCast,
        enemy: Entity,
        distance: i32,
        duration: u32,
    ) {
        if self.is_debuff_immune(enemy)
            || self
                .stats
                .get(enemy)
                .is_some_and(|stats| stats.spell_immune)
            || self.push.contains(enemy)
            || self
                .def
                .get(enemy)
                .is_some_and(|def| def.0.forced_move_immune)
        {
            return;
        }
        let Some(pos) = self.pos(enemy) else { return };
        let dx = i64::from(cast.to.x.raw) - i64::from(cast.from.x.raw);
        let dy = i64::from(cast.to.y.raw) - i64::from(cast.from.y.raw);
        let cross = dx * (i64::from(pos.y.raw) - i64::from(cast.from.y.raw))
            - dy * (i64::from(pos.x.raw) - i64::from(cast.from.x.raw));
        let offset = perp_offset(
            cast.from,
            cast.to,
            distance,
            if cross >= 0 { 1 } else { -1 },
        );
        let aim = clamp_to_map(Vec2 {
            x: pos.x + offset.x,
            y: pos.y + offset.y,
        });
        self.push.insert(
            enemy,
            Push {
                source: caster,
                inflictor: Inflictor::Ability(AbilityId::PRIMAL_ROAR),
                team: cast.side,
                aim,
                speed: Fixed::ZERO,
                clear: pos,
                effect: None,
                phase: PushPhase::Arc {
                    from: pos,
                    started: self.tick,
                    duration,
                    height: 0,
                    tree_radius: 0,
                    landing: None,
                },
                stuns: true,
            },
        );
        self.forget_walk(enemy);
    }

    fn primal_roar_haste_allies(&mut self, caster: Entity, level: usize) {
        let haste_pct =
            self.ab_int(caster, &BEASTMASTER_PRIMAL_ROAR, "movement_speed", level) as i16;
        let haste_ticks = self.ab_ticks(
            caster,
            &BEASTMASTER_PRIMAL_ROAR,
            "movement_speed_duration",
            level,
        );
        let haste_mod = ModifierKind::StatMod {
            effect: EffectId::PRIMAL_ROAR_SPEED,
            dispel: Dispel::Basic,
            delta: StatDelta {
                move_speed_pct: haste_pct,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
            stackable: false,
        };
        let seat = self.owner.get(caster).copied();
        let owned: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&e| {
                self.alive(e)
                    && (e == caster || (seat.is_some() && self.owner.get(e).copied() == seat))
            })
            .collect();
        for unit in owned {
            self.apply_ability_mod(
                unit,
                haste_mod,
                Some(caster),
                AbilityId::PRIMAL_ROAR,
                Some(haste_ticks),
            );
            self.refresh_stats_of(unit);
        }
    }

    fn has_talent_key_for(&self, unit: Entity, key: &str) -> bool {
        self.abilities
            .get(unit)
            .is_some_and(|book| book.has_talent_key(key))
    }

    pub(crate) fn on_attack_landed_beastmaster(&mut self, by: Entity, on: Entity) {
        if self.foes(by, on) && !self.structure(on) {
            self.on_attack_thunderhide_drum(by);
            if self.alive(on) {
                self.on_attack_shard_wild_axes(by, on);
                if !self.broken(by) {
                    self.on_attack_razorback_poison(by, on);
                }
            }
        }
    }

    fn on_attack_shard_wild_axes(&mut self, by: Entity, on: Entity) {
        let level = self.carried_level(by, AbilityId::WILD_AXES);
        if level == 0 || self.wears_illusion(by) || !self.is_hero(on) {
            return;
        }
        let index = usize::from(level - 1);
        let data = &BEASTMASTER_WILD_AXES;
        if self.ab_int(by, data, "apply_debuff_on_attack", index) > 0 {
            let amp = (self.ab_val(by, data, "damage_amp", index).0 / 100) as i16;
            let duration = self.ab_ticks(by, data, "duration", index);
            if let Some(mods) = self.modifiers.get_mut(on) {
                let modifier = wild_axes_stack(mods, by, amp, duration);
                self.put_modifier(on, modifier);
            }
        }
    }

    fn on_attack_razorback_poison(&mut self, by: Entity, on: Entity) {
        let Some(owner) = self
            .timed_summons
            .0
            .iter()
            .find(|s| s.entity == by && s.ability == AbilityId::SUMMON_RAZORBACK)
            .map(|s| s.owner)
        else {
            return;
        };
        let lvl = usize::from(
            self.carried_level(owner, AbilityId::SUMMON_RAZORBACK)
                .saturating_sub(1),
        );
        let slow = self.ab_int(
            owner,
            &BEASTMASTER_SUMMON_RAZORBACK,
            "boar_moveslow_tooltip",
            lvl,
        ) as i16;
        let dur = self.ab_ticks(
            owner,
            &BEASTMASTER_SUMMON_RAZORBACK,
            "boar_poison_duration_tooltip",
            lvl,
        );
        self.apply_ability_mod(
            on,
            ModifierKind::StatMod {
                effect: EffectId::BOAR_POISON,
                dispel: Dispel::Basic,
                delta: StatDelta {
                    move_speed_pct: -slow,
                    attack_speed: -slow,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
                stackable: false,
            },
            Some(by),
            AbilityId::SUMMON_RAZORBACK,
            Some(dur),
        );
        self.refresh_stats_of(on);
    }

    fn on_attack_thunderhide_drum(&mut self, attacker: Entity) {
        if self.wears_illusion(attacker) {
            return;
        }
        let owner = self.controlling_hero(attacker).unwrap_or(attacker);
        let Some(hide) = self.beastmaster.thunderhides.iter().copied().find(|hide| {
            hide.owner == owner && self.alive(hide.entity) && !self.broken(hide.entity)
        }) else {
            return;
        };
        if !self.within_drum_range(hide.entity, attacker) {
            return;
        }
        if let Some(clock) = self
            .beastmaster
            .thunderhides
            .iter_mut()
            .find(|h| h.entity == hide.entity)
        {
            add_drum_stack(clock, self.tick);
        }
    }

    pub(super) fn is_thunderhide(&self, unit: Entity) -> bool {
        self.beastmaster
            .thunderhides
            .iter()
            .any(|hide| hide.entity == unit)
    }

    fn within_drum_range(&self, hide: Entity, unit: Entity) -> bool {
        self.pos(hide)
            .zip(self.pos(unit))
            .is_some_and(|(center, at)| center.within(at, self.widened_of(hide, DRUM_RADIUS)))
    }

    fn refresh_drum_aura(&mut self, hide: ThunderhideClock) {
        let Some(at) = self.pos(hide.entity) else {
            return;
        };
        self.put_modifier(hide.entity, drum_modifier(hide.entity, hide.stacks));
        if self.alive(hide.owner) && self.within_drum_range(hide.entity, hide.owner) {
            self.put_modifier(hide.owner, drum_modifier(hide.entity, hide.stacks));
        }
        for unit in self.allies_in_radius(hide.entity, at, DRUM_RADIUS, false) {
            if unit != hide.owner && self.controls_unit(hide.owner, unit) {
                self.put_modifier(unit, drum_modifier(hide.entity, hide.stacks));
            }
        }
    }

    pub(crate) fn note_thunderhide_damage(&mut self, blows: &[Landed]) {
        for hide in &mut self.beastmaster.thunderhides {
            if blows.iter().any(|blow| {
                blow.target == hide.entity
                    && blow.amount > 0
                    && !blow.removal
                    && blow.source != Some(hide.entity)
            }) {
                hide.last_damaged = Some(self.tick);
            }
        }
    }

    fn owns_beast_summon(&self, owner: Entity, ability: AbilityId) -> bool {
        self.carried_level(owner, ability) > 0
            && (ability != AbilityId::SUMMON_THUNDERHIDE || self.has_scepter(owner))
    }

    fn retire_thunderhide_drums(&mut self, hide: Entity) {
        let units: Vec<Entity> = self.entities.iter().collect();
        for unit in units {
            let had_drum = self.modifiers.get(unit).is_some_and(|mods| {
                mods.active().any(|held| {
                    held.source == Some(hide) && held.kind.effect_id() == EffectId::THUNDERHIDE_DRUM
                })
            });
            if had_drum {
                self.remove_modifiers_where(unit, crate::game::RemovalReason::Teardown, |held| {
                    held.source == Some(hide) && held.kind.effect_id() == EffectId::THUNDERHIDE_DRUM
                });
                self.refresh_stats_of(unit);
            }
        }
    }

    fn retire_ungranted_beasts(&mut self) {
        let mut eggs = std::mem::take(&mut self.beastmaster.eggs);
        eggs.retain(|egg| self.owns_beast_summon(egg.owner, AbilityId::SUMMON_RAPTOR));
        self.beastmaster.eggs = eggs;

        let mut retired = Vec::new();
        let mut summons = std::mem::take(&mut self.timed_summons.0);
        summons.retain(|summon| {
            let beast = matches!(
                summon.ability,
                AbilityId::SUMMON_RAZORBACK
                    | AbilityId::SUMMON_RAPTOR
                    | AbilityId::SUMMON_THUNDERHIDE
            );
            if beast && !self.owns_beast_summon(summon.owner, summon.ability) {
                retired.push((summon.entity, summon.ability));
                false
            } else {
                true
            }
        });
        self.timed_summons.0 = summons;
        for &(entity, ability) in &retired {
            self.beastmaster.raptors.retain(|r| r.entity != entity);
            self.beastmaster.thunderhides.retain(|t| t.entity != entity);
            if ability == AbilityId::SUMMON_THUNDERHIDE {
                self.retire_thunderhide_drums(entity);
            }
            if self.entities.contains(entity) {
                self.despawn(entity);
            }
        }
    }

    /// Per-tick pass for Beastmaster: Wild Axes flights, Inner Beast aura, Raptor orbits/dives,
    /// and Thunderhide Slams.
    pub(crate) fn tick_beastmaster(&mut self) {
        self.retire_ungranted_beasts();
        self.tick_wild_axes();
        self.tick_inner_beast();
        self.tick_raptor_eggs();
        self.tick_raptors();
        self.tick_thunderhides();
    }

    fn axe_bezier_step(&self, axe: &WildAxeFlight) -> Vec2 {
        let half = i64::from(axe.half_ticks.max(1));
        let (p0, p2, num) = if axe.tick_age <= axe.half_ticks {
            (axe.start, axe.target, i64::from(axe.tick_age))
        } else {
            let ret = self
                .pos(axe.owner)
                .filter(|_| self.alive(axe.owner))
                .unwrap_or(axe.start);
            (
                axe.target,
                ret,
                i64::from(axe.tick_age.saturating_sub(axe.half_ticks)).min(half),
            )
        };
        let mid = Vec2 {
            x: Fixed {
                raw: ((i64::from(p0.x.raw) + i64::from(p2.x.raw)) / 2) as i32,
            },
            y: Fixed {
                raw: ((i64::from(p0.y.raw) + i64::from(p2.y.raw)) / 2) as i32,
            },
        };
        let off = perp_offset(p0, p2, axe.spread / 2, axe.side);
        let ctrl = Vec2 {
            x: Fixed {
                raw: mid.x.raw.saturating_add(off.x.raw),
            },
            y: Fixed {
                raw: mid.y.raw.saturating_add(off.y.raw),
            },
        };
        bezier_point(p0, ctrl, p2, num, half)
    }

    fn tick_wild_axes(&mut self) {
        if self.beastmaster.axes.is_empty() {
            return;
        }
        let mut axes = std::mem::take(&mut self.beastmaster.axes);
        let mut keep = Vec::with_capacity(axes.len());
        for mut axe in axes.drain(..) {
            axe.tick_age = axe.tick_age.saturating_add(1);
            let end_pos = self.axe_bezier_step(&axe);
            self.fell_trees_along(axe.prev_pos, end_pos, axe.radius, axe.owner);
            self.strike_with_axe(&mut axe, end_pos);
            axe.prev_pos = end_pos;
            if axe.tick_age < axe.half_ticks.saturating_mul(2) {
                keep.push(axe);
            }
        }
        self.beastmaster.axes = keep;
    }

    fn strike_with_axe(&mut self, axe: &mut WildAxeFlight, at: Vec2) {
        for enemy in self.enemies_in_line(axe.owner, axe.prev_pos, at, axe.radius, true) {
            if axe.hit.contains(&enemy) {
                continue;
            }
            axe.hit.push(enemy);
            self.hits.push_back(
                Hit::spell(
                    Some(axe.owner),
                    Some(Inflictor::Ability(AbilityId::WILD_AXES)),
                    enemy,
                    axe.damage,
                    DamageKind::Magical,
                    axe.amp_bp,
                )
                .with_effect(HitEffect::WildAxes {
                    amp: axe.amp_tenths,
                    duration: axe.debuff_ticks,
                }),
            );
        }
    }

    fn tick_inner_beast(&mut self) {
        let bearers: Vec<Entity> = self
            .seats
            .iter()
            .filter_map(|seat| seat.unit)
            .filter(|&unit| {
                self.alive(unit)
                    && !self.broken(unit)
                    && self.carried_level(unit, AbilityId::INNER_BEAST) > 0
            })
            .collect();
        for bearer in bearers {
            self.apply_inner_beast(bearer);
        }
    }

    fn apply_inner_beast(&mut self, bearer: Entity) {
        let Some(pos) = self.pos(bearer) else { return };
        let data = &BEASTMASTER_INNER_BEAST;
        let speed = self.ab_int(bearer, data, "bonus_attack_speed", 0);
        let radius = self.ab_int(bearer, data, "radius", 0);
        for ally in self.allies_in_radius(bearer, pos, radius, true) {
            if !self.controls_unit(bearer, ally) {
                continue;
            }
            let kind = ModifierKind::StatMod {
                effect: EffectId::INNER_BEAST,
                dispel: Dispel::No,
                delta: StatDelta {
                    attack_speed: speed as i16,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
                stackable: false,
            };
            self.store_modifier(
                ally,
                Modifier {
                    breakable: true,
                    ..Modifier::new(
                        kind,
                        Some(bearer),
                        Some(Inflictor::Ability(AbilityId::INNER_BEAST)),
                        Some(2),
                    )
                },
            );
        }
    }

    fn tick_raptor_eggs(&mut self) {
        let mut eggs = std::mem::take(&mut self.beastmaster.eggs);
        eggs.retain(|&egg| {
            if egg.spawn_at <= self.tick {
                self.hatch_raptor(egg);
                false
            } else {
                true
            }
        });
        self.beastmaster.eggs = eggs;
    }

    fn tick_raptors(&mut self) {
        let mut raptors = std::mem::take(&mut self.beastmaster.raptors);
        raptors.retain_mut(|raptor| {
            if !self.alive(raptor.entity) {
                return false;
            }
            self.tick_raptor(raptor);
            true
        });
        self.beastmaster.raptors = raptors;
    }

    fn tick_raptor(&mut self, raptor: &mut RaptorClock) {
        let level = usize::from(raptor.level);
        let (Some(at), Some(owner_at)) = (self.pos(raptor.entity), self.pos(raptor.owner)) else {
            return;
        };
        raptor.dive_cd = raptor.dive_cd.saturating_sub(1);
        if self.is_spell_blocked(raptor.entity, true)
            || self.push.contains(raptor.entity)
            || self.controlled(raptor.entity, bota_core::Control::Stun)
            || self.rooted(raptor.entity)
            || self.leashed(raptor.entity)
            || self.hexed(raptor.entity)
            || self.feared(raptor.entity)
            || self.taunted(raptor.entity)
        {
            raptor.diving = None;
            return;
        }
        if self.broken(raptor.entity) || self.disarmed(raptor.entity) {
            raptor.diving = None;
        } else if raptor.dive_cd == 0 && raptor.diving.is_none() {
            raptor.diving = self.raptor_victim(raptor, at);
            if raptor.diving.is_some() {
                let interval = self.ab_ticks(
                    raptor.owner,
                    &BEASTMASTER_SUMMON_RAPTOR,
                    "hawk_base_attack_interval",
                    level,
                );
                let speed = self
                    .stats
                    .get(raptor.entity)
                    .map_or(100, |s| s.attack_speed.to_int())
                    .max(1);
                raptor.dive_cd = (interval * 100 / speed as u32).max(1);
            }
        }
        if let Some(victim) = raptor.diving {
            self.advance_raptor_dive(raptor, victim, at);
        } else {
            raptor.angle_step = (raptor.angle_step + 1) % 120;
            let aim = self.raptor_orbit_point(raptor.owner, level, raptor.angle_step, owner_at);
            self.move_raptor(
                raptor.entity,
                at,
                aim,
                raptor.owner,
                level,
                "min_move_speed",
            );
        }
    }

    fn raptor_orbit_point(&self, owner: Entity, level: usize, phase: u16, center: Vec2) -> Vec2 {
        let radius = i64::from(
            rules::units(self.ab_int(owner, &BEASTMASTER_SUMMON_RAPTOR, "roaming_radius", level))
                .raw,
        );
        let entry = usize::from(phase) * 16;
        let sample = |offset: usize| {
            let index = entry / 120 + offset;
            let first = SIN16[index % 16];
            let next = SIN16[(index + 1) % 16];
            first + (next - first) * (entry % 120) as i64 / 120
        };
        clamp_to_map(Vec2 {
            x: center.x
                + Fixed {
                    raw: (sample(4) * radius / 1000) as i32,
                },
            y: center.y
                + Fixed {
                    raw: (sample(0) * radius / 1000) as i32,
                },
        })
    }

    fn move_raptor(
        &mut self,
        entity: Entity,
        at: Vec2,
        aim: Vec2,
        owner: Entity,
        level: usize,
        speed_key: &'static str,
    ) -> bool {
        let data = &BEASTMASTER_SUMMON_RAPTOR;
        let speed = if speed_key == "min_move_speed" {
            self.ab_int(owner, data, "min_move_speed", level)
        } else {
            self.ab_int(owner, data, "max_move_speed", level)
        };
        let next = move_towards(at, aim, per_tick(rules::units(speed)));
        if let Some(transform) = self.transform.get_mut(entity) {
            transform.pos = next;
        }
        next == aim
    }

    fn raptor_victim(&self, raptor: &RaptorClock, at: Vec2) -> Option<Entity> {
        let radius = self.ab_int(
            raptor.owner,
            &BEASTMASTER_SUMMON_RAPTOR,
            "attack_radius",
            usize::from(raptor.level),
        );
        self.enemies_in_radius(raptor.entity, at, radius, true)
            .into_iter()
            .filter(|&victim| self.can_see_of(raptor.entity, victim))
            .min_by_key(|&victim| {
                (
                    !self.is_hero(victim),
                    self.pos(victim)
                        .map_or(i64::MAX, |p| p.distance_squared(at)),
                )
            })
    }

    fn advance_raptor_dive(&mut self, raptor: &mut RaptorClock, victim: Entity, at: Vec2) {
        let Some(aim) = self.pos(victim).filter(|_| {
            !self.is_spell_blocked(victim, true) && self.can_see_of(raptor.entity, victim)
        }) else {
            raptor.diving = None;
            return;
        };
        let level = usize::from(raptor.level);
        if !self.move_raptor(
            raptor.entity,
            at,
            aim,
            raptor.owner,
            level,
            "max_move_speed",
        ) {
            return;
        }
        raptor.diving = None;
        let data = &BEASTMASTER_SUMMON_RAPTOR;
        let damage = self.ab_int(raptor.owner, data, "dive_damage", level);
        let root = self.ab_ticks(raptor.owner, data, "dive_root_duration", level);
        let amp = self.outgoing_spell_amp_bp(Some(raptor.owner), DamageKind::Magical);
        self.push_spell_hit(
            Some(raptor.entity),
            AbilityId::SUMMON_RAPTOR,
            victim,
            damage,
            DamageKind::Magical,
            amp,
        );
        self.apply_ability_mod(
            victim,
            ModifierKind::StatMod {
                effect: EffectId::RAPTOR_ROOT,
                dispel: Dispel::Basic,
                delta: StatDelta::ZERO,
                flags: ModFlags::ROOTED,
                stackable: false,
            },
            Some(raptor.entity),
            AbilityId::SUMMON_RAPTOR,
            Some(root),
        );
        self.refresh_stats_of(victim);
    }

    fn tick_thunderhides(&mut self) {
        let mut hides = std::mem::take(&mut self.beastmaster.thunderhides);
        hides.retain_mut(|hide| {
            if !self.alive(hide.entity) {
                return false;
            }
            if hide.stacks > 0 && self.tick >= hide.decay_at {
                hide.stacks -= 1;
                hide.decay_at += rules::TICKS_PER_SECOND;
            }
            if let Some(&radius) = SLAM_RADII.get(usize::from(hide.next_wave))
                && self.tick >= hide.slam_at
            {
                if self.thunderhide_slam_wave(*hide, radius) && !self.broken(hide.entity) {
                    add_drum_stack(hide, self.tick);
                }
                hide.next_wave += 1;
                hide.slam_at += SLAM_INTERVAL;
            }
            if hide.stacks > 0 && !self.broken(hide.entity) {
                self.refresh_drum_aura(*hide);
            }
            true
        });
        self.beastmaster.thunderhides = hides;
    }

    fn thunderhide_slam_wave(&mut self, hide: ThunderhideClock, radius: i32) -> bool {
        let Some(pos) = self.pos(hide.entity) else {
            return false;
        };
        let duration = self.ab_ticks(
            hide.owner,
            &BEASTMASTER_SUMMON_THUNDERHIDE,
            "thunderhide_slam_duration",
            0,
        );
        let amp = self.outgoing_spell_amp_bp(Some(hide.entity), DamageKind::Magical);
        let mut hit_hero = false;
        for enemy in self.enemies_in_radius(hide.entity, pos, radius, true) {
            hit_hero |= self.is_hero(enemy);
            self.push_spell_hit(
                Some(hide.entity),
                bota_core::NeutralAbility::Slam.id(),
                enemy,
                175,
                DamageKind::Magical,
                amp,
            );
            self.apply_ability_mod(
                enemy,
                ModifierKind::StatMod {
                    effect: EffectId::THUNDERHIDE_SLAM,
                    dispel: Dispel::Basic,
                    delta: StatDelta {
                        move_speed_pct: -50,
                        attack_speed: -50,
                        ..StatDelta::ZERO
                    },
                    flags: ModFlags::NONE,
                    stackable: false,
                },
                Some(hide.entity),
                AbilityId::SUMMON_THUNDERHIDE,
                Some(duration),
            );
            self.refresh_stats_of(enemy);
        }
        hit_hero
    }

    /// Cleans Beastmaster runtime state on `ResetHero` / despawn.
    pub(crate) fn clear_beastmaster_state(&mut self, entity: Entity, full: bool) {
        if full {
            self.beastmaster.eggs.retain(|egg| egg.owner != entity);
            self.beastmaster.axes.retain(|a| a.owner != entity);
            self.beastmaster
                .raptors
                .retain(|r| r.owner != entity && r.entity != entity);
            self.beastmaster
                .thunderhides
                .retain(|t| t.owner != entity && t.entity != entity);
        } else {
            self.beastmaster.raptors.retain(|r| r.entity != entity);
            self.beastmaster.thunderhides.retain(|t| t.entity != entity);
        }
    }
}

pub(super) fn wild_axes_stack(
    mods: &crate::game::Modifiers,
    caster: Entity,
    amp: i16,
    duration: u32,
) -> Modifier {
    let stacks = mods
        .active()
        .find_map(|held| match held.kind {
            ModifierKind::Stacks {
                effect: EffectId::WILD_AXES_AMP,
                stacks,
                ..
            } if held.source == Some(caster) => Some(stacks),
            _ => None,
        })
        .unwrap_or(0);
    Modifier {
        cached_radius: Some(i32::from(amp)),
        ..Modifier::new(
            ModifierKind::Stacks {
                effect: EffectId::WILD_AXES_AMP,
                dispel: Dispel::Basic,
                stacks: stacks.saturating_add(1).min(MAX_AXES_AMP),
                max_stacks: MAX_AXES_AMP,
                per_stack: StatDelta::ZERO,
            },
            Some(caster),
            Some(Inflictor::Ability(AbilityId::WILD_AXES)),
            Some(duration),
        )
    }
}

fn add_drum_stack(hide: &mut ThunderhideClock, tick: u32) {
    hide.decay_at = tick + rules::TICKS_PER_SECOND;
    hide.stacks = (hide.stacks + 1).min(DRUM_MAX_STACKS);
}

pub(super) fn drum_modifier(source: Entity, stacks: u16) -> Modifier {
    Modifier {
        breakable: true,
        ..Modifier::new(
            ModifierKind::Stacks {
                effect: EffectId::THUNDERHIDE_DRUM,
                dispel: Dispel::No,
                stacks,
                max_stacks: DRUM_MAX_STACKS,
                per_stack: StatDelta {
                    damage_pct: 1,
                    ..StatDelta::ZERO
                },
            },
            Some(source),
            Some(Inflictor::Ability(AbilityId::SUMMON_THUNDERHIDE)),
            Some(rules::TICKS_PER_SECOND),
        )
    }
}

pub(super) fn wild_axes_amp(
    hit: Hit,
    owners: &crate::game::Table<bota_proto::SlotId>,
    modifiers: Option<&crate::game::Modifiers>,
) -> i32 {
    let (Some(source), Some(modifiers)) = (hit.source, modifiers) else {
        return 0;
    };
    if hit.removal {
        return 0;
    }
    let seat = owners.get(source);
    let immune = crate::game::has_debuff_immunity(modifiers);
    modifiers
        .active()
        .filter_map(|held| {
            let ModifierKind::Stacks {
                effect: EffectId::WILD_AXES_AMP,
                stacks,
                ..
            } = held.kind
            else {
                return None;
            };
            let caster = held.source?;
            let from_group = caster == source || (seat.is_some() && owners.get(caster) == seat);
            (from_group && !crate::game::modifier_suppressed_by_immunity(held, immune))
                .then_some(i32::from(stacks) * held.cached_radius.unwrap_or(0))
        })
        .sum()
}
