//! Beastmaster (`npc_dota_hero_beastmaster`) abilities: Wild Axes, Call of the Wild
//! (Razorback, Raptor, Scepter Thunderhide), Inner Beast (innate), and Primal Roar.

use dotaoss_core::bounded_pool::SUMMON_BUDGET;
use dotaoss_core::heroes::beastmaster::data::{
    BEASTMASTER_INNER_BEAST_V, BEASTMASTER_PRIMAL_ROAR_V, BEASTMASTER_SUMMON_RAPTOR_V,
    BEASTMASTER_SUMMON_RAZORBACK_V, BEASTMASTER_SUMMON_THUNDERHIDE_V, BEASTMASTER_THUNDERHIDE_DRUM,
    BEASTMASTER_THUNDERHIDE_DRUM_V, BEASTMASTER_WILD_AXES_V,
};
use dotaoss_core::heroes::beastmaster::{
    HAWK_DIVE, RAPTOR_UNITS, RAZORBACK_UNITS, THUNDERHIDE_UNIT,
};
use dotaoss_core::{
    Dispel, Laying, ModFlags, ModifierKind, StatDelta, clamp_to_map, isqrt64, move_towards,
    per_tick, rules,
};
use dotaoss_proto::{AbilityId, DamageKind, EffectId, Fixed, Inflictor, Target, Team, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::{Entity, Hit, HitEffect, Landed, Modifier, Prefer, UnitCast, World};

/// Hard per-owner cap on active Scepter Thunderhides.
pub(crate) const MAX_THUNDERHIDES_PER_OWNER: usize = 1;

/// Global cap on concurrent Wild Axes boomerang flights.
const MAX_WILD_AXES: usize = 32;

const MAX_AXES_AMP: u16 = 64;
const SLAM_RADII: [i32; 3] = [550, 450, 350];
const SLAM_INTERVAL: u32 = 3 * rules::TICKS_PER_SECOND / 10;
const RESUMMON_LOCK: u32 = 3 * rules::TICKS_PER_SECOND;

#[inline]
const fn drum_max_stacks() -> u16 {
    BEASTMASTER_THUNDERHIDE_DRUM_V.max_stacks.first().int() as u16
}

#[inline]
const fn drum_radius() -> i32 {
    BEASTMASTER_THUNDERHIDE_DRUM_V.aura_radius.first().int()
}

#[inline]
const fn drum_decay_ticks() -> u32 {
    dotaoss_core::ticks_of_ms(BEASTMASTER_THUNDERHIDE_DRUM_V.stack_decay_time.first().0)
}

/// One in-flight boomerang axe from Wild Axes.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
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
    pub hit: Vec<Entity>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct RaptorEgg {
    owner: Entity,
    level: u8,
    spawn_at: u32,
    phase: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct RaptorClock {
    entity: Entity,
    owner: Entity,
    level: u8,
    angle_step: u16,
    dive_cd: u32,
    diving: Option<Entity>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ThunderhideClock {
    pub entity: Entity,
    pub owner: Entity,
    pub stacks: u16,
    decay_at: u32,
    last_damaged: Option<u32>,
    slam_at: u32,
    next_wave: u8,
}

/// Match-scoped Beastmaster runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0x7e)]
pub struct BeastmasterState {
    pub axes: Vec<WildAxeFlight>,
    pub eggs: Vec<RaptorEgg>,
    pub raptors: Vec<RaptorClock>,
    pub thunderhides: Vec<ThunderhideClock>,
}

impl BeastmasterState {
    pub fn is_idle(&self) -> bool {
        let Self {
            axes,
            eggs,
            raptors,
            thunderhides,
        } = self;
        axes.is_empty() && eggs.is_empty() && raptors.is_empty() && thunderhides.is_empty()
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
        let radius = self.lv_int(caster, &BEASTMASTER_WILD_AXES_V.radius, level);
        let spread = self.lv_int(caster, &BEASTMASTER_WILD_AXES_V.spread, level);
        let max_range = self
            .lv_int(caster, &BEASTMASTER_WILD_AXES_V.range, level)
            .max(1);
        let damage = self.lv_int(caster, &BEASTMASTER_WILD_AXES_V.axe_damage, level);
        let debuff_ticks = self.lv_ticks(caster, &BEASTMASTER_WILD_AXES_V.duration, level);
        // `damage_amp` can be fractional (e.g. +1.5% from L10L talent) -> store in tenths of %.
        let amp_tenths = (self
            .lv(caster, &BEASTMASTER_WILD_AXES_V.damage_amp, level)
            .0
            / 100) as i16;
        let min_ticks = self
            .lv_ticks(caster, &BEASTMASTER_WILD_AXES_V.min_throw_duration, level)
            .max(4);
        let max_ticks = self
            .lv_ticks(caster, &BEASTMASTER_WILD_AXES_V.max_throw_duration, level)
            .max(min_ticks);
        let dist = (isqrt64(origin.distance_squared(aim)) >> Fixed::FRAC_BITS) as i32;
        let half_ticks = (min_ticks
            + ((max_ticks - min_ticks) * dist.clamp(0, max_range) as u32) / max_range as u32)
            .clamp(4, u32::from(u16::MAX / 2)) as u16;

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
        let dur = self.lv_ticks(caster, &BEASTMASTER_SUMMON_RAZORBACK_V.duration, lvl);
        let pos = clamp_to_map(Vec2 {
            x: origin.x + rules::units(120),
            y: origin.y,
        });
        let boar = self.spawn_timed_summon(
            caster,
            AbilityId::SUMMON_RAZORBACK,
            &RAZORBACK_UNITS[lvl],
            pos,
            dur,
            None,
            // No cap on one caster's: the budget of all summons bounds them.
            0,
        );
        let damage = self.lv_int(
            caster,
            &BEASTMASTER_SUMMON_RAZORBACK_V.boar_bonus_damage,
            lvl,
        );
        self.raise_beast_damage(boar, damage);
        true
    }

    /// Damage a talent gives a beast as it is summoned. Dota 7.42a (build 7029): a beast already
    /// out when the talent is learned stays as it was.
    fn raise_beast_damage(&mut self, beast: Entity, damage: i32) {
        if damage > 0 {
            let bonus = crate::game::StatBonus {
                damage,
                ..Default::default()
            };
            self.stat_bonus.insert(beast, bonus);
        }
    }

    pub(crate) fn cast_summon_raptor(&mut self, caster: Entity, level: usize) -> bool {
        if self.pos(caster).is_none() {
            return false;
        }
        let data = &BEASTMASTER_SUMMON_RAPTOR_V;
        let level = level.min(RAPTOR_UNITS.len() - 1);
        let count = self
            .lv_int(caster, &data.hawk_count, level)
            .clamp(1, SUMMON_BUDGET.total() as i32) as u16;
        let interval = self.lv_ticks(caster, &data.hawk_spawn_interval, level);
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
        let duration = self.lv_ticks(egg.owner, &BEASTMASTER_SUMMON_RAPTOR_V.duration, level);
        let entity = self.spawn_summon_with(
            egg.owner,
            AbilityId::SUMMON_RAPTOR,
            &RAPTOR_UNITS[level],
            pos,
            duration,
            None,
            // No cap on one caster's: the budget of all summons bounds them.
            0,
            super::spawn::SummonSpec {
                // It hides with Beastmaster and has no fade of its own on top of his.
                mirror: crate::game::specialist::SummonMirror::Concealment { fade_ticks: 0 },
                ..Default::default()
            },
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
        let cooldown = self.lv_ticks(
            caster,
            &BEASTMASTER_SUMMON_THUNDERHIDE_V.thunderhide_slam_spawn_cooldown,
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
        self.give_summon_spell(entity, dotaoss_core::NeutralAbility::Slam.id(), cooldown);
        let damage = self.lv_int(
            caster,
            &BEASTMASTER_SUMMON_THUNDERHIDE_V.thunderhide_bonus_damage,
            0,
        );
        self.raise_beast_damage(entity, damage);
        self.beastmaster.thunderhides.push(ThunderhideClock {
            entity,
            owner: caster,
            stacks: 0,
            decay_at: 0,
            last_damaged: None,
            slam_at: 0,
            next_wave: SLAM_RADII.len() as u8,
        });
        self.ensure_stats(entity);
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
        let stun_ticks = self.lv_ticks(caster, &BEASTMASTER_PRIMAL_ROAR_V.duration, level);
        let damage = self.lv_int(caster, &BEASTMASTER_PRIMAL_ROAR_V.damage, level);

        // Primary target: BKB-piercing stun and Magical damage.
        self.apply_ability_stat_mod(
            uc.target,
            ModifierKind::Stunned,
            Some(caster),
            AbilityId::PRIMAL_ROAR,
            Some(stun_ticks),
        );
        let primary_hit = Hit::spell_damage(
            Some(caster),
            Some(Inflictor::Ability(AbilityId::PRIMAL_ROAR)),
            uc.target,
            damage,
            DamageKind::Magical,
        );
        self.hits.push_back(primary_hit);

        self.primal_roar_push_secondaries(caster, level, uc);
        self.primal_roar_haste_allies(caster, level);
        true
    }

    fn primal_roar_push_secondaries(&mut self, caster: Entity, level: usize, cast: UnitCast) {
        let data = &BEASTMASTER_PRIMAL_ROAR_V;
        let damage = self.lv_int(caster, &data.side_damage, level);
        let radius = self.lv_int(caster, &data.damage_radius, level);
        let slow = ModifierKind::stat_mod(
            EffectId::PRIMAL_ROAR_SLOW,
            self.laid_stat(EffectId::PRIMAL_ROAR_SLOW, caster, level)
                .delta,
            ModFlags::NONE,
        );
        let push_dist = self.lv_aoe(caster, &data.push_distance, level);
        let slow_ticks = self.lv_ticks(caster, &data.slow_duration, level);
        let push_ticks = self.lv_ticks(caster, &data.push_duration, level);
        // Nobody farther away than the one he roars at.
        let distance = Fixed {
            raw: isqrt64(cast.from.distance_squared(cast.to)) as i32,
        };
        for enemy in self.enemies_in_line(caster, cast.from, cast.to, radius, true) {
            if enemy == cast.target || !self.reaches_hull(cast.from, enemy, distance) {
                continue;
            }
            self.push_spell_hit(
                Some(caster),
                AbilityId::PRIMAL_ROAR,
                enemy,
                damage,
                DamageKind::Magical,
            );
            self.apply_ability_stat_mod(
                enemy,
                slow,
                Some(caster),
                AbilityId::PRIMAL_ROAR,
                Some(slow_ticks),
            );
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
        if self.blocks_instant_effect(enemy, true)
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
        self.start_ability_motion(enemy, caster, AbilityId::PRIMAL_ROAR, aim, duration, 0);
    }

    fn primal_roar_haste_allies(&mut self, caster: Entity, level: usize) {
        let haste_ticks = self.lv_ticks(
            caster,
            &BEASTMASTER_PRIMAL_ROAR_V.movement_speed_duration,
            level,
        );
        let haste_mod = ModifierKind::stat_mod(
            EffectId::PRIMAL_ROAR_SPEED,
            self.laid_stat(EffectId::PRIMAL_ROAR_SPEED, caster, level)
                .delta,
            ModFlags::NONE,
        );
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
            self.apply_ability_stat_mod(
                unit,
                haste_mod,
                Some(caster),
                AbilityId::PRIMAL_ROAR,
                Some(haste_ticks),
            );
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
        let data = &BEASTMASTER_WILD_AXES_V;
        if self.lv_int(by, &data.apply_debuff_on_attack, index) > 0 {
            let amp = (self.lv(by, &data.damage_amp, index).0 / 100) as i16;
            let duration = self.lv_ticks(by, &data.duration, index);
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
        let dur = self.lv_ticks(
            owner,
            &BEASTMASTER_SUMMON_RAZORBACK_V.boar_poison_duration_tooltip,
            lvl,
        );
        self.apply_ability_stat_mod(
            on,
            ModifierKind::stat_mod(
                EffectId::BOAR_POISON,
                self.laid_stat(EffectId::BOAR_POISON, owner, lvl).delta,
                ModFlags::NONE,
            ),
            Some(by),
            AbilityId::SUMMON_RAZORBACK,
            Some(dur),
        );
    }

    /// Whether the drum of a Thunderhide works.
    fn drums(&self, hide: Entity) -> bool {
        self.summon_passive_active(hide, &BEASTMASTER_THUNDERHIDE_DRUM)
    }

    fn on_attack_thunderhide_drum(&mut self, attacker: Entity) {
        if self.wears_illusion(attacker) {
            return;
        }
        let owner = self.controlling_hero(attacker).unwrap_or(attacker);
        let Some(hide) =
            self.beastmaster.thunderhides.iter().copied().find(|hide| {
                hide.owner == owner && self.alive(hide.entity) && self.drums(hide.entity)
            })
        else {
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
            .is_some_and(|(center, at)| {
                center.within(
                    at,
                    self.resolve_radius(hide, crate::game::Radius::aoe(drum_radius())),
                )
            })
    }

    fn refresh_drum_aura(&mut self, hide: ThunderhideClock) {
        let Some(at) = self.pos(hide.entity) else {
            return;
        };
        self.put_modifier(hide.entity, drum_modifier(hide.entity, hide.stacks));
        if self.alive(hide.owner) && self.within_drum_range(hide.entity, hide.owner) {
            self.put_modifier(hide.owner, drum_modifier(hide.entity, hide.stacks));
        }
        for unit in self.allies_in_radius(hide.entity, at, drum_radius(), false) {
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

    /// Whether `owner` still has the ability its beast came from.
    fn owns_beast_summon(&self, owner: Entity, ability: AbilityId) -> bool {
        // Without the Scepter its ability is at level zero, and the Thunderhide it called stays.
        if ability == AbilityId::SUMMON_THUNDERHIDE {
            return self.has_ability_slot(owner, ability);
        }
        self.carried_level(owner, ability) > 0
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
                self.remove_stat_modifiers_where(
                    unit,
                    crate::game::RemovalReason::Teardown,
                    |held| {
                        held.source == Some(hide)
                            && held.kind.effect_id() == EffectId::THUNDERHIDE_DRUM
                    },
                );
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
    #[inline(never)]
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
                Hit::spell_damage(
                    Some(axe.owner),
                    Some(Inflictor::Ability(AbilityId::WILD_AXES)),
                    enemy,
                    axe.damage,
                    DamageKind::Magical,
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
            .kit_carrying_heroes()
            .into_iter()
            .filter(|&unit| {
                self.alive(unit)
                    && self.passive_active(unit, AbilityId::INNER_BEAST)
                    && self.carried_level(unit, AbilityId::INNER_BEAST) > 0
            })
            .collect();
        for bearer in bearers {
            self.apply_inner_beast(bearer);
        }
    }

    fn apply_inner_beast(&mut self, bearer: Entity) {
        let Some(pos) = self.pos(bearer) else { return };
        let data = &BEASTMASTER_INNER_BEAST_V;
        let speed = self.laid_stat(EffectId::INNER_BEAST, bearer, 0).delta;
        let radius = self.lv_int(bearer, &data.radius, 0);
        for ally in self.allies_in_radius(bearer, pos, radius, true) {
            if !self.controls_unit(bearer, ally) {
                continue;
            }
            let kind = ModifierKind::stat_mod(EffectId::INNER_BEAST, speed, ModFlags::NONE);
            self.apply_modifier(
                super::modifiers::ApplyCtx::fixed(ally),
                Modifier::from_delta(
                    kind,
                    Some(bearer),
                    Some(Inflictor::Ability(AbilityId::INNER_BEAST)),
                    Some(2),
                )
                .with_breakable(true),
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
            || self.controlled(raptor.entity, dotaoss_core::Control::Stun)
            || self.rooted(raptor.entity)
            || self.leashed(raptor.entity)
            || self.hexed(raptor.entity)
            || self.feared(raptor.entity)
            || self.taunted(raptor.entity)
        {
            raptor.diving = None;
            return;
        }
        if self.disarmed(raptor.entity)
            || self
                .stats
                .get(raptor.entity)
                .is_some_and(|stats| stats.hides)
        {
            raptor.diving = None;
        } else if raptor.dive_cd == 0 && raptor.diving.is_none() {
            raptor.diving = self.raptor_victim(raptor, at);
            if raptor.diving.is_some() {
                let interval = self.lv_ticks(
                    raptor.owner,
                    &BEASTMASTER_SUMMON_RAPTOR_V.hawk_base_attack_interval,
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
            rules::units(self.lv_int(owner, &BEASTMASTER_SUMMON_RAPTOR_V.roaming_radius, level))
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
        let data = &BEASTMASTER_SUMMON_RAPTOR_V;
        let speed = if speed_key == "min_move_speed" {
            self.lv_int(owner, &data.min_move_speed, level)
        } else {
            self.lv_int(owner, &data.max_move_speed, level)
        };
        let next = move_towards(at, aim, per_tick(rules::units(speed)));
        if let Some(transform) = self.transform.get_mut(entity) {
            transform.step_to(next);
        }
        next == aim
    }

    fn raptor_victim(&self, raptor: &RaptorClock, at: Vec2) -> Option<Entity> {
        let radius = self.lv_int(
            raptor.owner,
            &BEASTMASTER_SUMMON_RAPTOR_V.attack_radius,
            usize::from(raptor.level),
        );
        let query =
            self.enemy_area_query(raptor.entity, at, crate::game::Radius::aoe(radius), true)?;
        self.acquire(raptor.entity, query, Prefer::HeroThenNearest)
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
        let data = &BEASTMASTER_SUMMON_RAPTOR_V;
        let damage = self.lv_int(raptor.owner, &data.dive_damage, level);
        let root = self.lv_ticks(raptor.owner, &data.dive_root_duration, level);
        self.push_spell_hit(
            Some(raptor.entity),
            HAWK_DIVE,
            victim,
            damage,
            DamageKind::Magical,
        );
        self.apply_ability_stat_mod(
            victim,
            ModifierKind::state(EffectId::RAPTOR_ROOT, ModFlags::ROOTED),
            Some(raptor.entity),
            AbilityId::SUMMON_RAPTOR,
            Some(root),
        );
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
                if self.thunderhide_slam_wave(*hide, radius) && self.drums(hide.entity) {
                    add_drum_stack(hide, self.tick);
                }
                hide.next_wave += 1;
                hide.slam_at += SLAM_INTERVAL;
            }
            if hide.stacks > 0 && self.drums(hide.entity) {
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
        let duration = self.lv_ticks(
            hide.owner,
            &BEASTMASTER_SUMMON_THUNDERHIDE_V.thunderhide_slam_duration,
            0,
        );
        let mut hit_hero = false;
        for enemy in
            self.enemy_area_targets(hide.entity, pos, crate::game::Radius::aoe(radius), true)
        {
            hit_hero |= self.is_hero(enemy);
            self.push_spell_hit(
                Some(hide.entity),
                dotaoss_core::NeutralAbility::Slam.id(),
                enemy,
                175,
                DamageKind::Magical,
            );
            self.apply_ability_stat_mod(
                enemy,
                ModifierKind::stat_mod(
                    EffectId::THUNDERHIDE_SLAM,
                    self.laid_stat(EffectId::THUNDERHIDE_SLAM, hide.owner, 0)
                        .delta,
                    ModFlags::NONE,
                ),
                Some(hide.entity),
                AbilityId::SUMMON_THUNDERHIDE,
                Some(duration),
            );
        }
        hit_hero
    }

    /// Cleans Beastmaster runtime state on `ResetHero` / despawn.
    #[inline(never)]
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
) -> crate::game::ModifierWithExtra {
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
    Modifier::from_delta(
        ModifierKind::stacks_mod(
            EffectId::WILD_AXES_AMP,
            Dispel::Basic,
            stacks.saturating_add(1).min(MAX_AXES_AMP),
            MAX_AXES_AMP,
            StatDelta::ZERO,
        ),
        Some(caster),
        Some(Inflictor::Ability(AbilityId::WILD_AXES)),
        Some(duration),
    )
    .with_cached_radius(Some(i32::from(amp)))
}

fn add_drum_stack(hide: &mut ThunderhideClock, tick: u32) {
    hide.decay_at = tick + drum_decay_ticks();
    hide.stacks = (hide.stacks + 1).min(drum_max_stacks());
}

pub(super) fn drum_modifier(source: Entity, stacks: u16) -> crate::game::ModifierWithExtra {
    Modifier::from_delta(
        ModifierKind::stacks_mod(
            EffectId::THUNDERHIDE_DRUM,
            Dispel::No,
            stacks,
            drum_max_stacks(),
            World::effect_stat(EffectId::THUNDERHIDE_DRUM, &Laying::unbonused(0)).delta,
        ),
        Some(source),
        Some(Inflictor::Ability(AbilityId::SUMMON_THUNDERHIDE)),
        Some(drum_decay_ticks()),
    )
    .with_breakable(true)
}

pub(super) fn wild_axes_amp(
    hit: Hit,
    owners: &crate::game::Table<dotaoss_proto::SlotId>,
    table: &crate::game::ModifierTable,
) -> i32 {
    let (Some(source), Some(modifiers)) = (hit.source, table.get(hit.target)) else {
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
                .then_some(i32::from(stacks) * table.cached_radius(held).unwrap_or(0))
        })
        .sum()
}
