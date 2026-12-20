//! Earth Spirit (`npc_dota_hero_earth_spirit`) abilities: Boulder Smash, Rolling Boulder,
//! Geomagnetic Grip, Stone Remnant (innate), Enchant Remnant (Scepter), and Magnetize.

use dotaoss_core::heroes::earth_spirit::data::{
    EARTH_SPIRIT_BOULDER_SMASH, EARTH_SPIRIT_GEOMAGNETIC_GRIP, EARTH_SPIRIT_PETRIFY,
};
use dotaoss_core::{
    ModFlags, ModifierKind, StatDelta, clamp_to_map, move_towards, per_tick, rules,
};
use dotaoss_proto::{AbilityId, Angle, DamageKind, EffectId, Fixed, Inflictor, Target, Vec2};

use super::ground_wave::unit_dir_milli;
use crate::engine::Entity;
use crate::game::{
    CooldownAdjust, GeomagneticPull, Hit, KickedStone, MAX_EARTH_SPIRIT_KICKS,
    MAX_EARTH_SPIRIT_PETRIFIES, MAX_EARTH_SPIRIT_PULLS, MAX_EARTH_SPIRIT_ROLLS, MAX_STONE_REMNANTS,
    MAX_STONE_REMNANTS_PER_OWNER, MagnetizeClock, Modifier, PetrifyState, RemovalReason,
    RollingBoulderState, StoneRemnant, World, wire_id,
};
use dotaoss_core::heroes::earth_spirit::data::{
    EARTH_SPIRIT_BOULDER_SMASH_V, EARTH_SPIRIT_GEOMAGNETIC_GRIP_V, EARTH_SPIRIT_MAGNETIZE_V,
    EARTH_SPIRIT_PETRIFY_V, EARTH_SPIRIT_ROLLING_BOULDER_V, EARTH_SPIRIT_STONE_CALLER_V,
};

const PETRIFY_EFFECTS: [EffectId; 2] = [
    EffectId::EARTH_SPIRIT_PETRIFIED,
    EffectId::EARTH_SPIRIT_PETRIFIED_ENEMY,
];

#[derive(Clone, Copy)]
struct EarthSpiritUnit {
    entity: Entity,
    allied: bool,
    petrified: bool,
}

impl EarthSpiritUnit {
    fn shieldable(self) -> bool {
        !self.allied && !self.petrified
    }
}

fn step_in_dir(pos: Vec2, dir_x: i32, dir_y: i32, dist: Fixed) -> Vec2 {
    let dx = Fixed {
        raw: ((i64::from(dist.raw) * i64::from(dir_x)) / 1000) as i32,
    };
    let dy = Fixed {
        raw: ((i64::from(dist.raw) * i64::from(dir_y)) / 1000) as i32,
    };
    clamp_to_map(Vec2 {
        x: pos.x + dx,
        y: pos.y + dy,
    })
}

struct KickParams {
    radius: i32,
    damage: i32,
    slow_pct: i16,
    slow_ticks: u32,
    speed: i32,
    rock_dist: i32,
    unit_dist: i32,
    amp: i32,
}

impl World {
    pub(crate) fn earth_spirit_cast_range(
        &self,
        caster: Entity,
        ability: AbilityId,
        level: usize,
        target: Target,
    ) -> Option<i32> {
        let mark = match target {
            Target::Unit(id) => self.of_wire(id),
            _ => None,
        };
        let allied = mark.is_some_and(|on| self.team.get(on) == self.team.get(caster));
        let range = match ability {
            AbilityId::BOULDER_SMASH => {
                let search =
                    self.lv_aoe(caster, &EARTH_SPIRIT_BOULDER_SMASH_V.rock_search_aoe, level);
                if mark.is_some_and(|on| self.earth_spirit_petrified(on)) {
                    search
                } else if matches!(target, Target::Pos(_))
                    && self.pos(caster).is_some_and(|from| {
                        self.find_nearest_stone(from, search).is_some()
                            || self
                                .find_nearest_petrified(caster, ability, from, search)
                                .is_some()
                    })
                {
                    self.lv_int(caster, &EARTH_SPIRIT_BOULDER_SMASH_V.rock_distance, level)
                } else {
                    EARTH_SPIRIT_BOULDER_SMASH.cast_range[0]
                }
            }
            AbilityId::GEOMAGNETIC_GRIP
                if allied && mark.is_some_and(|on| !self.earth_spirit_petrified(on)) =>
            {
                self.lv_int(
                    caster,
                    &EARTH_SPIRIT_GEOMAGNETIC_GRIP_V.cast_range_heroes,
                    level,
                )
            }
            AbilityId::GEOMAGNETIC_GRIP => {
                let ranges = EARTH_SPIRIT_GEOMAGNETIC_GRIP.cast_range;
                ranges[level.min(ranges.len() - 1)]
            }
            AbilityId::PETRIFY if allied => {
                self.lv_int(caster, &EARTH_SPIRIT_PETRIFY_V.ally_cast_range, level)
            }
            AbilityId::PETRIFY => EARTH_SPIRIT_PETRIFY.cast_range[0],
            _ => return None,
        };
        Some(range)
    }

    fn earth_spirit_petrified(&self, unit: Entity) -> bool {
        self.has_effect(unit, EffectId::EARTH_SPIRIT_PETRIFIED)
            || (!self.is_debuff_immune(unit)
                && self.has_effect(unit, EffectId::EARTH_SPIRIT_PETRIFIED_ENEMY))
    }

    pub(crate) fn can_smash_while_petrified(&self, caster: Entity, ability: AbilityId) -> bool {
        ability == AbilityId::BOULDER_SMASH
            && self.earth_spirit.petrifies.iter().any(|p| {
                p.caster == caster && p.target == caster && self.earth_spirit_petrified(caster)
            })
    }

    fn earth_spirit_unit(
        &self,
        caster: Entity,
        ability: AbilityId,
        unit: Entity,
    ) -> Option<EarthSpiritUnit> {
        let allied = self.team.get(unit)? == self.team.get(caster)?;
        let petrified = self.earth_spirit_petrified(unit);
        let status = dotaoss_proto::StatusFlags {
            bits: (u32::from(self.rooted(unit)) * dotaoss_proto::StatusFlags::ROOTED)
                | (u32::from(self.leashed(unit)) * dotaoss_proto::StatusFlags::LEASHED),
        };
        if !self.alive(caster)
            || !self.alive(unit)
            || dotaoss_core::cast_unit_refusal(ability, unit == caster, allied, status).is_some()
            || (!self.item_wave_c.reflecting && !self.can_see_of(caster, unit))
            || (allied && caster != unit && self.blocks_ally_targeting(unit))
            || !self.spell_reaches(ability, unit)
            || self
                .stats
                .get(unit)
                .is_none_or(|s| s.out_of_world || (s.invulnerable && !petrified))
            || !dotaoss_core::ability_def(ability)?
                .targets
                .takes(*self.kind.get(unit)?, allied)
        {
            return None;
        }
        let eligible = match ability {
            AbilityId::BOULDER_SMASH => unit != caster || petrified,
            AbilityId::GEOMAGNETIC_GRIP => {
                unit != caster && (allied || petrified) && !self.locked_in_place(unit)
            }
            AbilityId::PETRIFY => self.is_hero(unit),
            _ => false,
        };
        eligible.then_some(EarthSpiritUnit {
            entity: unit,
            allied,
            petrified,
        })
    }

    pub(crate) fn earth_spirit_target_allowed(
        &self,
        caster: Entity,
        ability: AbilityId,
        target: Target,
    ) -> bool {
        match target {
            Target::Unit(id) => self
                .of_wire(id)
                .and_then(|unit| self.earth_spirit_unit(caster, ability, unit))
                .is_some(),
            Target::Pos(at) if ability == AbilityId::PETRIFY => {
                self.nearby_enchant_stone(caster, at).is_some()
            }
            Target::Pos(_) => true,
            Target::None | Target::Vector { .. } | Target::VectorUnit { .. } => false,
        }
    }

    fn earth_spirit_unit_in_reach(
        &self,
        caster: Entity,
        ability: AbilityId,
        level: usize,
        unit: Entity,
    ) -> Option<EarthSpiritUnit> {
        let target = self.earth_spirit_unit(caster, ability, unit)?;
        let range =
            self.earth_spirit_cast_range(caster, ability, level, Target::Unit(wire_id(unit)))?;
        let reach = self.reach_of(caster, range) + rules::CAST_RANGE_MOTION_BUFFER;
        (self.item_wave_c.reflecting || self.within_reach(caster, unit, rules::units(reach)))
            .then_some(target)
    }

    pub(crate) fn earth_spirit_spell_block(
        &self,
        caster: Entity,
        ability: AbilityId,
        target: Target,
    ) -> Option<Option<Entity>> {
        match target {
            Target::Unit(id) => {
                let level = usize::from(self.carried_level(caster, ability).saturating_sub(1));
                let target =
                    self.earth_spirit_unit_in_reach(caster, ability, level, self.of_wire(id)?)?;
                Some(target.shieldable().then_some(target.entity))
            }
            Target::Pos(_) => self
                .earth_spirit_target_allowed(caster, ability, target)
                .then_some(None),
            Target::None | Target::Vector { .. } | Target::VectorUnit { .. } => None,
        }
    }

    fn find_nearest_stone(&self, center: Vec2, radius: i32) -> Option<usize> {
        let lim = rules::units(radius.max(0));
        self.earth_spirit
            .stones
            .iter()
            .enumerate()
            .filter(|(_, s)| self.alive(s.id) && s.pos.within(center, lim))
            .min_by_key(|(_, s)| (s.pos.distance_squared(center), s.id))
            .map(|(i, _)| i)
    }

    fn find_nearest_petrified(
        &self,
        caster: Entity,
        ability: AbilityId,
        center: Vec2,
        radius: i32,
    ) -> Option<Entity> {
        let reach = rules::units(radius);
        self.earth_spirit
            .petrifies
            .iter()
            .filter_map(|p| {
                let unit = self.earth_spirit_unit(caster, ability, p.target)?;
                let at = self.pos(unit.entity)?;
                (unit.petrified && at.within(center, reach))
                    .then_some((at.distance_squared(center), unit.entity))
            })
            .min()
            .map(|(_, unit)| unit)
    }

    fn grant_stone_used_buff(&mut self, caster: Entity) {
        if self.carried_level(caster, AbilityId::STONE_CALLER) == 0 {
            return;
        }
        let duration = self.lv_ticks(caster, &EARTH_SPIRIT_STONE_CALLER_V.buff_duration, 0);
        self.apply_ability_stat_mod(
            caster,
            ModifierKind::state(EffectId::STONE_CALLER_BUFF, ModFlags::NONE),
            Some(caster),
            AbilityId::STONE_CALLER,
            Some(duration),
        );
    }

    /// D (Innate) — Stone Remnant: spends 1 charge to place an invulnerable Stone Remnant.
    pub(crate) fn cast_stone_caller(
        &mut self,
        caster: Entity,
        _level: usize,
        target: Target,
    ) -> bool {
        let Some((_, aim, _)) =
            self.validate_point_cast(caster, AbilityId::STONE_CALLER, target, None)
        else {
            return false;
        };
        if self
            .consume_ability_charge(caster, AbilityId::STONE_CALLER)
            .is_none()
        {
            return false;
        }
        self.evict_excess_stones(caster);
        let dur = self
            .lv_ticks(caster, &EARTH_SPIRIT_STONE_CALLER_V.duration, 0)
            .max(1);
        let id = self.spawn_remnant_unit(
            caster,
            &dotaoss_core::REMNANT_UNIT,
            AbilityId::STONE_CALLER,
            aim,
            dur,
        );
        self.earth_spirit.stones.push(StoneRemnant {
            id,
            owner: caster,
            pos: aim,
            magnetized: false,
            explosion_left: 0,
        });
        self.ensure_stats(caster);
        true
    }

    fn remove_stone(&mut self, index: usize) {
        let stone = self.earth_spirit.stones.remove(index);
        self.despawn(stone.id);
    }

    fn evict_excess_stones(&mut self, caster: Entity) {
        if self
            .earth_spirit
            .stones
            .iter()
            .filter(|s| s.owner == caster)
            .count()
            >= MAX_STONE_REMNANTS_PER_OWNER
            && let Some(index) = self
                .earth_spirit
                .stones
                .iter()
                .position(|s| s.owner == caster)
        {
            self.remove_stone(index);
        }
        if self.earth_spirit.stones.len() >= MAX_STONE_REMNANTS {
            self.remove_stone(0);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn push_kick(
        &mut self,
        owner: Entity,
        stone_id: Option<Entity>,
        unit: Option<Entity>,
        pos: Vec2,
        dir: (i32, i32),
        dist: i32,
        p: &KickParams,
        hit: Vec<Entity>,
        remnant: bool,
    ) {
        self.replace_earth_spirit_motion(stone_id, unit);
        if self.earth_spirit.kicks.len() >= MAX_EARTH_SPIRIT_KICKS {
            let evicted = self.earth_spirit.kicks.remove(0);
            self.land_earth_spirit_unit(evicted.unit);
        }
        self.earth_spirit.kicks.push(KickedStone {
            owner,
            stone_id,
            unit,
            pos,
            dir_x: dir.0,
            dir_y: dir.1,
            distance_left: rules::units(dist),
            speed_per_tick: per_tick(rules::units(p.speed)),
            radius: p.radius,
            damage: p.damage,
            damage_amp_bp: p.amp,
            slow_pct: p.slow_pct,
            slow_ticks: p.slow_ticks,
            remnant,
            hit,
        });
    }

    pub(crate) fn cast_boulder_smash(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some(from) = self.pos(caster).filter(|_| self.alive(caster)) else {
            return false;
        };
        let data = &EARTH_SPIRIT_BOULDER_SMASH_V;
        let params = KickParams {
            radius: self.lv_int(caster, &data.radius, level),
            damage: self.lv_int(caster, &data.rock_damage, level),
            slow_pct: -self
                .laid_stat(EffectId::BOULDER_SMASH_SLOW, caster, level)
                .delta
                .move_speed_pct,
            slow_ticks: self.lv_ticks(caster, &data.duration, level),
            speed: self.lv_int(caster, &data.speed, level).max(1),
            rock_dist: self.lv_int(caster, &data.rock_distance, level),
            unit_dist: self.lv_int(caster, &data.unit_distance, level),
            amp: self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical),
        };
        match target {
            Target::Pos(aim) => self.kick_at_point(caster, from, clamp_to_map(aim), level, &params),
            Target::Unit(id) => {
                let Some(unit) = self.of_wire(id).and_then(|u| {
                    self.earth_spirit_unit_in_reach(caster, AbilityId::BOULDER_SMASH, level, u)
                }) else {
                    return false;
                };
                if unit.shieldable()
                    && self.item_wave_c.reflecting
                    && !self.resolve_unit_spell_target(
                        caster,
                        unit.entity,
                        AbilityId::BOULDER_SMASH,
                        true,
                    )
                {
                    return true;
                }
                let at = self.pos(unit.entity).unwrap_or(from);
                self.kick_unit(
                    caster,
                    unit,
                    at,
                    self.earth_spirit_direction(caster, from, at),
                    &params,
                );
                true
            }
            Target::None | Target::Vector { .. } | Target::VectorUnit { .. } => false,
        }
    }

    fn earth_spirit_direction(&self, caster: Entity, from: Vec2, aim: Vec2) -> (i32, i32) {
        let facing = self
            .transform
            .get(caster)
            .map_or(Angle::default(), |t| t.facing);
        let (x, y, _) = unit_dir_milli(from, aim, facing);
        (x, y)
    }

    fn kick_at_point(
        &mut self,
        caster: Entity,
        from: Vec2,
        aim: Vec2,
        level: usize,
        p: &KickParams,
    ) -> bool {
        let ability = AbilityId::BOULDER_SMASH;
        let range = self.earth_spirit_cast_range(caster, ability, level, Target::Pos(aim));
        if self
            .validate_point_cast(caster, ability, Target::Pos(aim), range)
            .is_none()
        {
            return false;
        }
        let search = self.lv_aoe(caster, &EARTH_SPIRIT_BOULDER_SMASH_V.rock_search_aoe, level);
        let dir = self.earth_spirit_direction(caster, from, aim);
        if let Some(index) = self.find_nearest_stone(from, search) {
            let stone = self.earth_spirit.stones[index];
            self.push_kick(
                caster,
                Some(stone.id),
                None,
                stone.pos,
                dir,
                p.rock_dist,
                p,
                Vec::new(),
                true,
            );
            self.grant_stone_used_buff(caster);
            return true;
        }
        let unit = self
            .find_nearest_petrified(caster, ability, from, search)
            .or_else(|| self.smash_fallback_unit(caster, aim, level));
        let Some(unit) = unit.and_then(|u| self.earth_spirit_unit(caster, ability, u)) else {
            return false;
        };
        self.kick_unit(caster, unit, self.pos(unit.entity).unwrap_or(from), dir, p);
        true
    }

    fn smash_fallback_unit(&self, caster: Entity, aim: Vec2, level: usize) -> Option<Entity> {
        self.entities
            .iter()
            .filter_map(|entity| {
                let unit = self.earth_spirit_unit_in_reach(
                    caster,
                    AbilityId::BOULDER_SMASH,
                    level,
                    entity,
                )?;
                (!unit.petrified).then_some((self.pos(entity)?.distance_squared(aim), entity))
            })
            .min()
            .map(|(_, entity)| entity)
    }

    fn kick_unit(
        &mut self,
        caster: Entity,
        unit: EarthSpiritUnit,
        at: Vec2,
        dir: (i32, i32),
        p: &KickParams,
    ) {
        let mut hit = Vec::new();
        if unit.shieldable() {
            self.push_spell_hit(
                Some(caster),
                AbilityId::BOULDER_SMASH,
                unit.entity,
                p.damage,
                DamageKind::Magical,
                p.amp,
            );
            hit.push(unit.entity);
            if self.blocks_instant_effect(unit.entity, false) {
                return;
            }
        }
        let distance = if unit.petrified {
            p.rock_dist
        } else {
            p.unit_dist
        };
        self.push_kick(
            caster,
            None,
            Some(unit.entity),
            at,
            dir,
            distance,
            p,
            hit,
            unit.petrified,
        );
        if unit.petrified {
            self.grant_stone_used_buff(caster);
        }
    }

    fn propagate_to_magnetized(
        &mut self,
        caster: Entity,
        victim: Entity,
        ability: AbilityId,
        kind: impl Into<dotaoss_core::DeltaModifier>,
        ticks: u32,
    ) {
        let kind = kind.into();
        if !self.is_magnetized_by(victim, caster) {
            return;
        }
        let others: Vec<Entity> = self
            .earth_spirit
            .magnetize
            .iter()
            .filter(|m| m.source == caster && !m.aura)
            .map(|m| m.unit)
            .filter(|&e| e != victim && self.alive(e) && self.is_magnetized_by(e, caster))
            .collect();
        for other in others {
            self.apply_ability_stat_mod(other, kind, Some(caster), ability, Some(ticks));
        }
    }

    fn apply_boulder_smash_slow(
        &mut self,
        caster: Entity,
        victim: Entity,
        slow_pct: i16,
        slow_ticks: u32,
    ) {
        let slow_mod = ModifierKind::stat_mod(
            EffectId::BOULDER_SMASH_SLOW,
            StatDelta {
                move_speed_pct: -slow_pct.abs(),
                ..StatDelta::ZERO
            },
            ModFlags::NONE,
        );
        self.apply_ability_stat_mod(
            victim,
            slow_mod,
            Some(caster),
            AbilityId::BOULDER_SMASH,
            Some(slow_ticks),
        );
        self.propagate_to_magnetized(
            caster,
            victim,
            AbilityId::BOULDER_SMASH,
            slow_mod,
            slow_ticks,
        );
    }

    fn apply_geomagnetic_silence(&mut self, caster: Entity, victim: Entity, silence_ticks: u32) {
        let sil_mod = ModifierKind::state(EffectId::GEOMAGNETIC_GRIP_SILENCE, ModFlags::NONE);
        self.apply_ability_stat_mod(
            victim,
            sil_mod,
            Some(caster),
            AbilityId::GEOMAGNETIC_GRIP,
            Some(silence_ticks),
        );
        self.propagate_to_magnetized(
            caster,
            victim,
            AbilityId::GEOMAGNETIC_GRIP,
            sil_mod,
            silence_ticks,
        );
    }

    fn is_magnetized_by(&self, unit: Entity, caster: Entity) -> bool {
        self.modifiers.get(unit).is_some_and(|m| {
            m.active().any(|h| {
                h.kind.effect_id() == EffectId::EARTH_SPIRIT_MAGNETIZE && h.source == Some(caster)
            })
        })
    }

    /// W — Rolling Boulder: brief windup then invulnerable roll stopping on first enemy hero
    /// for Stun + Magical damage; consuming a Stone Remnant doubles distance/speed & extends Stun.
    pub(crate) fn cast_rolling_boulder(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some((from, aim, _)) =
            self.validate_point_cast(caster, AbilityId::ROLLING_BOULDER, target, None)
        else {
            return false;
        };
        let d = &EARTH_SPIRIT_ROLLING_BOULDER_V;
        let fallback = self
            .transform
            .get(caster)
            .map_or(Angle::default(), |t| t.facing);
        let (dir_x, dir_y, _) = unit_dir_milli(from, aim, fallback);
        let speed = self.lv_int(caster, &d.speed, level).max(1);
        let rock_speed = self.lv_int(caster, &d.rock_speed, level).max(speed);
        let caster_str = self
            .stats
            .get(caster)
            .map_or(0, |s| s.attributes.strength.to_int().max(0));
        let damage = self.lv_int(caster, &d.damage, level)
            + (caster_str * self.lv_int(caster, &d.damage_str, level)) / 100;

        self.cancel_earth_spirit_roll(caster);
        if self.earth_spirit.rolls.len() >= MAX_EARTH_SPIRIT_ROLLS {
            let evicted = self.earth_spirit.rolls.remove(0);
            self.finish_earth_spirit_roll(evicted.caster);
        }
        let roll = RollingBoulderState {
            caster,
            dir_x,
            dir_y,
            delay_left: self.lv_ticks(caster, &d.delay, level) as u16,
            distance_left: rules::units(self.lv_int(caster, &d.distance, level)),
            speed_per_tick: per_tick(rules::units(speed)),
            rock_speed_per_tick: per_tick(rules::units(rock_speed)),
            rock_dist_mult: self
                .lv_int(caster, &d.rock_distance_multiplier, level)
                .max(1),
            radius: self.lv_int(caster, &d.radius, level),
            damage,
            damage_amp_bp: self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical),
            stun_ticks: self.lv_ticks(caster, &d.stun_duration, level),
            rock_bonus_stun_ticks: self.lv_ticks(caster, &d.rock_bonus_duration, level),
            boosted: false,
            hit: Vec::new(),
        };
        self.earth_spirit.rolls.push(roll);
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn push_pull(
        &mut self,
        owner: Entity,
        stone_id: Option<Entity>,
        unit: Option<Entity>,
        pos: Vec2,
        target_pos: Vec2,
        level: usize,
        remnant: bool,
    ) {
        self.replace_earth_spirit_motion(stone_id, unit);
        if self.earth_spirit.pulls.len() >= MAX_EARTH_SPIRIT_PULLS {
            let evicted = self.earth_spirit.pulls.remove(0);
            self.land_earth_spirit_unit(evicted.unit);
        }
        let pull_speed = if remnant {
            &EARTH_SPIRIT_GEOMAGNETIC_GRIP_V.pull_units_per_second
        } else {
            &EARTH_SPIRIT_GEOMAGNETIC_GRIP_V.pull_units_per_second_heroes
        };
        let pull = GeomagneticPull {
            owner,
            stone_id,
            unit,
            pos,
            target_pos,
            remnant,
            distance_left: rules::units(self.lv_int(
                owner,
                &EARTH_SPIRIT_GEOMAGNETIC_GRIP_V.total_pull_distance,
                level,
            )),
            speed_per_tick: per_tick(rules::units(self.lv_int(owner, pull_speed, level).max(1))),
            radius: self.lv_int(owner, &EARTH_SPIRIT_GEOMAGNETIC_GRIP_V.radius, level),
            damage: if remnant {
                self.lv_int(owner, &EARTH_SPIRIT_GEOMAGNETIC_GRIP_V.rock_damage, level)
            } else {
                0
            },
            damage_amp_bp: self.outgoing_spell_amp_bp(Some(owner), DamageKind::Magical),
            silence_ticks: self.lv_ticks(owner, &EARTH_SPIRIT_GEOMAGNETIC_GRIP_V.duration, level),
            hit: Vec::new(),
        };
        self.earth_spirit.pulls.push(pull);
        if remnant {
            self.grant_stone_used_buff(owner);
        }
    }

    pub(crate) fn cast_geomagnetic_grip(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some(from) = self.pos(caster) else {
            return false;
        };
        let ability = AbilityId::GEOMAGNETIC_GRIP;
        if let Target::Unit(id) = target {
            let Some(unit) = self
                .of_wire(id)
                .and_then(|u| self.earth_spirit_unit_in_reach(caster, ability, level, u))
            else {
                return false;
            };
            self.push_pull(
                caster,
                None,
                Some(unit.entity),
                self.pos(unit.entity).unwrap_or(from),
                from,
                level,
                unit.petrified,
            );
            return true;
        }
        let range = self.earth_spirit_cast_range(caster, ability, level, target);
        let Some((_, aim, _)) = self.validate_point_cast(caster, ability, target, range) else {
            return false;
        };
        let search = self.lv_aoe(caster, &EARTH_SPIRIT_GEOMAGNETIC_GRIP_V.radius, level);
        if let Some(index) = self.find_nearest_stone(aim, search) {
            let stone = self.earth_spirit.stones[index];
            self.push_pull(caster, Some(stone.id), None, stone.pos, from, level, true);
        } else if let Some(unit) = self
            .find_nearest_petrified(caster, ability, aim, search)
            .filter(|&u| {
                self.earth_spirit_unit_in_reach(caster, ability, level, u)
                    .is_some()
            })
        {
            self.push_pull(
                caster,
                None,
                Some(unit),
                self.pos(unit).unwrap_or(aim),
                from,
                level,
                true,
            );
        } else {
            return false;
        }
        true
    }

    fn nearby_enchant_stone(&self, caster: Entity, aim: Vec2) -> Option<usize> {
        let radius = self.lv_aoe(caster, &EARTH_SPIRIT_BOULDER_SMASH_V.rock_search_aoe, 0);
        self.find_nearest_stone(clamp_to_map(aim), radius)
    }

    pub(crate) fn enchant_stone_pos(&self, caster: Entity, aim: Vec2) -> Option<Vec2> {
        let index = self.nearby_enchant_stone(caster, aim)?;
        Some(self.earth_spirit.stones[index].pos)
    }

    pub(crate) fn cast_petrify(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> Option<CooldownAdjust> {
        if let Target::Pos(aim) = target {
            let index = self.nearby_enchant_stone(caster, aim)?;
            let stone = self.earth_spirit.stones[index];
            let cooldown = self.cooldown_after_rate(caster, 5 * rules::TICKS_PER_SECOND);
            self.validate_point_cast(caster, AbilityId::PETRIFY, Target::Pos(stone.pos), None)?;
            self.remove_stone(index);
            self.grant_stone_used_buff(caster);
            self.shatter_petrify(caster, stone.pos, self.petrify_shatter(caster, caster));
            return Some(CooldownAdjust::Set(cooldown));
        }
        let Target::Unit(id) = target else {
            return None;
        };
        let unit =
            self.earth_spirit_unit_in_reach(caster, AbilityId::PETRIFY, level, self.of_wire(id)?)?;
        if unit.shieldable()
            && self.item_wave_c.reflecting
            && !self.resolve_unit_spell_target(caster, unit.entity, AbilityId::PETRIFY, true)
        {
            return Some(CooldownAdjust::None);
        }
        self.petrify_hero(caster, unit);
        Some(CooldownAdjust::None)
    }

    fn petrify_shatter(&self, caster: Entity, target: Entity) -> PetrifyState {
        PetrifyState {
            caster,
            target,
            engaged: self.earth_spirit_petrified(target),
            damage: self.lv_int(caster, &EARTH_SPIRIT_PETRIFY_V.damage, 0),
            damage_amp_bp: self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical),
            aoe: self.lv_int(caster, &EARTH_SPIRIT_PETRIFY_V.aoe, 0),
        }
    }

    fn petrify_hero(&mut self, caster: Entity, unit: EarthSpiritUnit) {
        self.finish_petrify(unit.entity, false);
        if self.earth_spirit.petrifies.len() >= MAX_EARTH_SPIRIT_PETRIFIES {
            self.finish_petrify(self.earth_spirit.petrifies[0].target, false);
        }
        let effect = if unit.allied {
            PETRIFY_EFFECTS[0]
        } else {
            PETRIFY_EFFECTS[1]
        };
        let duration = self.lv_ticks(caster, &EARTH_SPIRIT_PETRIFY_V.duration, 0);
        let flags = ModFlags::REVEALED.when(!unit.allied);
        self.apply_ability_mod(
            unit.entity,
            ModifierKind::state(effect, flags),
            Some(caster),
            AbilityId::PETRIFY,
            Some(duration),
        );
        let shatter = self.petrify_shatter(caster, unit.entity);
        self.earth_spirit.petrifies.push(shatter);
        self.ensure_stats(unit.entity);
    }

    pub(crate) fn finish_petrify(&mut self, target: Entity, expired: bool) {
        let Some(index) = self
            .earth_spirit
            .petrifies
            .iter()
            .position(|p| p.target == target)
        else {
            return;
        };
        let petrify = self.earth_spirit.petrifies.remove(index);
        self.remove_modifiers_where(target, RemovalReason::Teardown, |h| {
            PETRIFY_EFFECTS.contains(&h.kind.effect_id())
        });
        if petrify.engaged {
            self.land_after_petrify(target);
        }
        if expired
            && petrify.engaged
            && self.alive(target)
            && let Some(at) = self.pos(target)
        {
            self.shatter_petrify(petrify.caster, at, petrify);
        }
    }

    fn land_after_petrify(&mut self, unit: Entity) {
        self.replace_earth_spirit_motion(None, Some(unit));
        self.ensure_stats(unit);
        self.land_earth_spirit_unit(Some(unit));
    }

    fn shatter_petrify(&mut self, caster: Entity, at: Vec2, petrify: PetrifyState) {
        for enemy in
            self.enemy_area_targets(caster, at, crate::game::Radius::aoe(petrify.aoe), true)
        {
            self.push_spell_hit(
                Some(caster),
                AbilityId::PETRIFY,
                enemy,
                petrify.damage,
                DamageKind::Magical,
                petrify.damage_amp_bp,
            );
        }
    }

    pub(crate) fn cast_magnetize(&mut self, caster: Entity, level: usize) -> bool {
        let Some(from) = self.pos(caster) else {
            return false;
        };
        let data = &EARTH_SPIRIT_MAGNETIZE_V;
        let radius = self.lv_int(caster, &data.cast_radius, level);
        for enemy in self.enemy_area_targets(caster, from, crate::game::Radius::aoe(radius), true) {
            self.apply_magnetize(caster, enemy, level, false, None);
        }
        if self.lv_int(caster, &data.magnetize_self, level) > 0 {
            self.apply_magnetize(caster, caster, level, true, None);
        }
        true
    }

    fn apply_magnetize(
        &mut self,
        source: Entity,
        unit: Entity,
        level: usize,
        aura: bool,
        duration_override: Option<u32>,
    ) {
        let data = &EARTH_SPIRIT_MAGNETIZE_V;
        let effect = if aura {
            EffectId::EARTH_SPIRIT_MAGNETIZE_SELF
        } else {
            EffectId::EARTH_SPIRIT_MAGNETIZE
        };
        let duration = duration_override
            .unwrap_or_else(|| self.lv_ticks(source, &data.damage_duration, level));
        let interval = self.lv_ticks(source, &data.damage_interval, level).max(1);
        let dps = self.lv_int(source, &data.damage_per_second, level);
        let prior = self
            .earth_spirit
            .magnetize
            .iter_mut()
            .find(|m| m.source == source && m.unit == unit);
        if let Some(clock) = prior {
            clock.dps = dps;
            clock.level = level as u8;
        } else {
            self.earth_spirit.magnetize.push(MagnetizeClock {
                source,
                unit,
                level: level as u8,
                dps,
                next_beat: self.tick.saturating_add(interval),
                aura,
            });
        }
        // Status resistance applies to Magnetize's propagated disables, while its damage runs
        // on its own clock and the full duration is refreshed by each stone.
        self.apply_modifier(
            super::modifiers::ApplyCtx::fixed(unit),
            Modifier::new(
                ModifierKind::state(effect, ModFlags::NONE),
                Some(source),
                Some(Inflictor::Ability(AbilityId::MAGNETIZE)),
                Some(duration),
            ),
        );
    }

    fn land_earth_spirit_unit(&mut self, unit: Option<Entity>) {
        let Some(unit) = unit.filter(|&u| self.alive(u)) else {
            return;
        };
        if let Some(at) = self.pos(unit) {
            let landed = self.resolve_landing_for(unit, at).at;
            if let Some(transform) = self.transform.get_mut(unit) {
                transform.step_to(landed);
            }
        }
    }

    fn replace_earth_spirit_motion(&mut self, stone: Option<Entity>, unit: Option<Entity>) {
        let matches = |stone_id, moved| {
            (stone.is_some() && stone_id == stone) || (unit.is_some() && moved == unit)
        };
        self.earth_spirit
            .kicks
            .retain(|k| !matches(k.stone_id, k.unit));
        self.earth_spirit
            .pulls
            .retain(|p| !matches(p.stone_id, p.unit));
    }

    fn cancel_earth_spirit_roll(&mut self, caster: Entity) {
        if let Some(index) = self
            .earth_spirit
            .rolls
            .iter()
            .position(|r| r.caster == caster)
        {
            self.earth_spirit.rolls.remove(index);
            self.finish_earth_spirit_roll(caster);
        }
    }

    fn finish_earth_spirit_roll(&mut self, caster: Entity) {
        self.remove_stat_modifiers_where(caster, RemovalReason::Teardown, |h| {
            h.kind.effect_id() == EffectId::ROLLING_BOULDER_CASTER
        });
        self.land_earth_spirit_unit(Some(caster));
    }

    #[inline(never)]
    pub(crate) fn teardown_earth_spirit(&mut self, entity: Entity, full: bool) {
        self.cancel_earth_spirit_roll(entity);
        let victims: Vec<_> = self
            .earth_spirit
            .petrifies
            .iter()
            .filter(|p| p.target == entity || (full && p.caster == entity))
            .map(|p| p.target)
            .collect();
        for victim in victims {
            self.finish_petrify(victim, false);
        }
        self.teardown_earth_spirit_motion(entity, full);
        let clocks = std::mem::take(&mut self.earth_spirit.magnetize);
        for clock in clocks {
            if clock.unit == entity || (full && clock.source == entity) {
                self.remove_modifiers_where(clock.unit, RemovalReason::Teardown, |h| {
                    h.source == Some(clock.source) && magnetize_effect(h.kind.effect_id())
                });
            } else {
                self.earth_spirit.magnetize.push(clock);
            }
        }
        if full {
            for index in (0..self.earth_spirit.stones.len()).rev() {
                if self.earth_spirit.stones[index].owner == entity {
                    self.remove_stone(index);
                }
            }
            self.death_prophet
                .charges
                .retain(|c| !(c.owner == entity && c.ability == AbilityId::STONE_CALLER));
        }
    }

    fn teardown_earth_spirit_motion(&mut self, entity: Entity, full: bool) {
        let remove = |owner, unit| unit == Some(entity) || (full && owner == entity);
        let units: Vec<_> = self
            .earth_spirit
            .kicks
            .iter()
            .map(|k| (k.owner, k.unit))
            .chain(self.earth_spirit.pulls.iter().map(|p| (p.owner, p.unit)))
            .filter(|&(owner, unit)| remove(owner, unit))
            .filter_map(|(_, unit)| unit)
            .collect();
        self.earth_spirit.kicks.retain(|k| !remove(k.owner, k.unit));
        self.earth_spirit.pulls.retain(|p| !remove(p.owner, p.unit));
        for unit in units {
            self.land_earth_spirit_unit(Some(unit));
        }
    }

    #[inline(never)]
    pub(crate) fn tick_earth_spirit(&mut self) {
        self.tick_earth_spirit_petrifies();
        self.tick_earth_spirit_rolls();
        self.tick_earth_spirit_kicks();
        self.tick_earth_spirit_pulls();
        self.tick_earth_spirit_magnetize();
        self.tick_earth_spirit_stones();
    }

    fn move_earth_spirit_subject(
        &mut self,
        stone: Option<Entity>,
        unit: Option<Entity>,
        at: Vec2,
        remnant: bool,
    ) -> bool {
        if let Some(id) = stone {
            let Some(stone) = self.earth_spirit.stones.iter_mut().find(|s| s.id == id) else {
                return false;
            };
            if let Some(transform) = self.transform.get_mut(id) {
                transform.step_to(at);
                stone.pos = at;
                return true;
            }
            return false;
        }
        let Some(unit) =
            unit.filter(|&u| self.alive(u) && (!remnant || self.earth_spirit_petrified(u)))
        else {
            return false;
        };
        let Some(transform) = self.transform.get_mut(unit) else {
            return false;
        };
        transform.step_to(at);
        true
    }

    fn tick_earth_spirit_kicks(&mut self) {
        let kicks = std::mem::take(&mut self.earth_spirit.kicks);
        for mut kick in kicks {
            let step = kick.speed_per_tick.min(kick.distance_left);
            kick.pos = step_in_dir(kick.pos, kick.dir_x, kick.dir_y, step);
            kick.distance_left -= step;
            if self.move_earth_spirit_subject(kick.stone_id, kick.unit, kick.pos, kick.remnant) {
                self.hit_boulder_smash_enemies(&mut kick);
                if kick.distance_left.raw > 0 {
                    self.earth_spirit.kicks.push(kick);
                    continue;
                }
            }
            self.land_earth_spirit_unit(kick.unit);
        }
    }

    fn hit_boulder_smash_enemies(&mut self, kick: &mut KickedStone) {
        for enemy in self.enemy_area_targets(
            kick.owner,
            kick.pos,
            crate::game::Radius::aoe(kick.radius),
            true,
        ) {
            if kick.hit.contains(&enemy) || Some(enemy) == kick.unit {
                continue;
            }
            kick.hit.push(enemy);
            self.push_spell_hit(
                Some(kick.owner),
                AbilityId::BOULDER_SMASH,
                enemy,
                kick.damage,
                DamageKind::Magical,
                kick.damage_amp_bp,
            );
            if kick.remnant {
                self.apply_boulder_smash_slow(kick.owner, enemy, kick.slow_pct, kick.slow_ticks);
            }
        }
    }

    fn start_rolling_boulder_cooldown(&mut self, caster: Entity) {
        if self.wtf {
            return;
        }
        let level = self.carried_level(caster, AbilityId::ROLLING_BOULDER);
        if level == 0 {
            return;
        }
        let cooldown = self.ability_cooldown(caster, AbilityId::ROLLING_BOULDER, level);
        if let Some(book) = self.abilities.get_mut(caster)
            && let Some(slot) = book
                .slots
                .iter_mut()
                .find(|slot| slot.id == AbilityId::ROLLING_BOULDER)
        {
            slot.cooldown = cooldown;
        }
    }

    fn tick_earth_spirit_rolls(&mut self) {
        let rolls = std::mem::take(&mut self.earth_spirit.rolls);
        for mut roll in rolls {
            if self.step_rolling_boulder(&mut roll) {
                self.start_rolling_boulder_cooldown(roll.caster);
                self.earth_spirit.rolls.push(roll);
            } else {
                self.finish_earth_spirit_roll(roll.caster);
                self.start_rolling_boulder_cooldown(roll.caster);
            }
        }
    }

    fn step_rolling_boulder(&mut self, roll: &mut RollingBoulderState) -> bool {
        if !self.alive(roll.caster) || self.held(roll.caster) {
            return false;
        }
        if roll.delay_left > 0 {
            roll.delay_left -= 1;
            if roll.delay_left == 0 {
                self.start_rolling_boulder_travel(roll.caster);
            }
            return true;
        }
        let Some(at) = self.pos(roll.caster) else {
            return false;
        };
        if !roll.boosted
            && let Some(index) = self.find_nearest_stone(at, roll.radius)
        {
            self.remove_stone(index);
            self.grant_stone_used_buff(roll.caster);
            roll.boosted = true;
            roll.distance_left.raw = roll.distance_left.raw.saturating_mul(roll.rock_dist_mult);
            roll.speed_per_tick = roll.rock_speed_per_tick;
            roll.stun_ticks = roll.stun_ticks.saturating_add(roll.rock_bonus_stun_ticks);
        }
        let step = roll.speed_per_tick.min(roll.distance_left);
        let next = step_in_dir(at, roll.dir_x, roll.dir_y, step);
        roll.distance_left -= step;
        if let Some(transform) = self.transform.get_mut(roll.caster) {
            transform.step_to(next);
        }
        !self.hit_rolling_boulder_enemies(roll, next) && roll.distance_left.raw > 0
    }

    fn start_rolling_boulder_travel(&mut self, caster: Entity) {
        self.apply_ability_stat_mod(
            caster,
            ModifierKind::state(EffectId::ROLLING_BOULDER_CASTER, ModFlags::NONE),
            Some(caster),
            AbilityId::ROLLING_BOULDER,
            None,
        );
    }

    fn hit_rolling_boulder_enemies(&mut self, roll: &mut RollingBoulderState, at: Vec2) -> bool {
        for enemy in
            self.enemy_area_targets(roll.caster, at, crate::game::Radius::aoe(roll.radius), true)
        {
            if roll.hit.contains(&enemy) {
                continue;
            }
            roll.hit.push(enemy);
            self.push_spell_hit(
                Some(roll.caster),
                AbilityId::ROLLING_BOULDER,
                enemy,
                roll.damage,
                DamageKind::Magical,
                roll.damage_amp_bp,
            );
            self.apply_ability_stat_mod(
                enemy,
                ModifierKind::Stunned,
                Some(roll.caster),
                AbilityId::ROLLING_BOULDER,
                Some(roll.stun_ticks),
            );
            if self.is_hero(enemy) {
                return true;
            }
        }
        false
    }

    fn tick_earth_spirit_pulls(&mut self) {
        let pulls = std::mem::take(&mut self.earth_spirit.pulls);
        for mut pull in pulls {
            if pull.unit.is_some_and(|unit| self.locked_in_place(unit)) {
                self.land_earth_spirit_unit(pull.unit);
                continue;
            }
            pull.target_pos = self.pos(pull.owner).unwrap_or(pull.target_pos);
            let step = pull.speed_per_tick.min(pull.distance_left);
            pull.pos = move_towards(pull.pos, pull.target_pos, step);
            pull.distance_left -= step;
            if self.move_earth_spirit_subject(pull.stone_id, pull.unit, pull.pos, pull.remnant) {
                self.hit_geomagnetic_grip_enemies(&mut pull);
                if pull.pos != pull.target_pos && pull.distance_left.raw > 0 {
                    self.earth_spirit.pulls.push(pull);
                    continue;
                }
            }
            self.land_earth_spirit_unit(pull.unit);
        }
    }

    fn hit_geomagnetic_grip_enemies(&mut self, pull: &mut GeomagneticPull) {
        for enemy in self.enemy_area_targets(
            pull.owner,
            pull.pos,
            crate::game::Radius::aoe(pull.radius),
            true,
        ) {
            if pull.hit.contains(&enemy) || Some(enemy) == pull.unit {
                continue;
            }
            pull.hit.push(enemy);
            if pull.damage > 0 {
                self.push_spell_hit(
                    Some(pull.owner),
                    AbilityId::GEOMAGNETIC_GRIP,
                    enemy,
                    pull.damage,
                    DamageKind::Magical,
                    pull.damage_amp_bp,
                );
            }
            self.apply_geomagnetic_silence(pull.owner, enemy, pull.silence_ticks);
        }
    }

    fn tick_earth_spirit_petrifies(&mut self) {
        for index in (0..self.earth_spirit.petrifies.len()).rev() {
            let state = self.earth_spirit.petrifies[index];
            let target = state.target;
            if !self.alive(target)
                || !PETRIFY_EFFECTS
                    .iter()
                    .any(|&effect| self.has_effect(target, effect))
            {
                self.finish_petrify(target, false);
                continue;
            }
            let engaged = self.earth_spirit_petrified(target);
            if state.engaged && !engaged {
                self.land_after_petrify(target);
            }
            self.earth_spirit.petrifies[index].engaged = engaged;
        }
    }

    fn tick_earth_spirit_magnetize(&mut self) {
        let clocks = std::mem::take(&mut self.earth_spirit.magnetize);
        for mut clock in clocks {
            if !self.alive(clock.unit) || !self.magnetize_active(clock) {
                continue;
            }
            if !clock.aura && self.tick >= clock.next_beat {
                self.hit_magnetize(clock);
                let interval = self
                    .lv_ticks(
                        clock.source,
                        &EARTH_SPIRIT_MAGNETIZE_V.damage_interval,
                        usize::from(clock.level),
                    )
                    .max(1);
                clock.next_beat = self.tick.saturating_add(interval);
            }
            self.earth_spirit.magnetize.push(clock);
        }
        let clocks = self.earth_spirit.magnetize.clone();
        for clock in clocks {
            if let Some(at) = self.pos(clock.unit) {
                if clock.aura {
                    self.spread_magnetize_aura(clock, at);
                }
                self.trigger_magnetized_stones(clock, at);
            }
        }
    }

    pub(crate) fn finish_magnetize(&mut self, unit: Entity, source: Entity, expired: bool) {
        if let Some(index) = self
            .earth_spirit
            .magnetize
            .iter()
            .position(|m| m.unit == unit && m.source == source)
        {
            let clock = self.earth_spirit.magnetize.remove(index);
            if expired && !clock.aura && self.alive(unit) && self.tick >= clock.next_beat {
                self.hit_magnetize(clock);
            }
        }
    }

    fn magnetize_active(&self, clock: MagnetizeClock) -> bool {
        if clock.aura {
            self.has_effect(clock.unit, EffectId::EARTH_SPIRIT_MAGNETIZE_SELF)
        } else {
            self.is_magnetized_by(clock.unit, clock.source)
        }
    }

    fn hit_magnetize(&mut self, clock: MagnetizeClock) {
        let amp = self.outgoing_spell_amp_bp(Some(clock.source), DamageKind::Magical);
        self.hits.push_back(
            Hit::spell(
                Some(clock.source),
                Some(Inflictor::Ability(AbilityId::MAGNETIZE)),
                clock.unit,
                clock.dps,
                DamageKind::Magical,
                amp,
            )
            .with_pierces_immunity(true),
        );
    }

    fn magnetize_ticks_left(&self, unit: Entity, source: Entity, effect: EffectId) -> Option<u32> {
        self.modifiers.get(unit)?.active().find_map(|held| {
            (held.kind.effect_id() == effect && held.source == Some(source))
                .then_some(held.ticks_left.get())
                .flatten()
        })
    }

    fn spread_magnetize_aura(&mut self, clock: MagnetizeClock, at: Vec2) {
        let Some(self_left) = self
            .magnetize_ticks_left(
                clock.unit,
                clock.source,
                EffectId::EARTH_SPIRIT_MAGNETIZE_SELF,
            )
            .filter(|&left| left > 0)
        else {
            return;
        };
        let radius = self.lv_int(
            clock.source,
            &EARTH_SPIRIT_MAGNETIZE_V.cast_radius,
            usize::from(clock.level),
        );
        for enemy in
            self.enemy_area_targets(clock.source, at, crate::game::Radius::aoe(radius), true)
        {
            if self.is_hero(enemy) {
                let existing = self.magnetize_ticks_left(
                    enemy,
                    clock.source,
                    EffectId::EARTH_SPIRIT_MAGNETIZE,
                );
                if existing.is_none_or(|left| left < self_left) {
                    self.apply_magnetize(
                        clock.source,
                        enemy,
                        usize::from(clock.level),
                        false,
                        Some(self_left),
                    );
                }
            }
        }
    }

    fn trigger_magnetized_stones(&mut self, clock: MagnetizeClock, at: Vec2) {
        let data = &EARTH_SPIRIT_MAGNETIZE_V;
        let level = usize::from(clock.level);
        let search = rules::units(self.lv_aoe(clock.source, &data.rock_search_radius, level));
        let delay = self
            .lv_ticks(clock.source, &data.rock_explosion_delay, level)
            .max(1);
        let radius = self.lv_int(clock.source, &data.rock_explosion_radius, level);
        let mut triggered = Vec::new();
        for stone in &mut self.earth_spirit.stones {
            if stone.owner == clock.source && !stone.magnetized && stone.pos.within(at, search) {
                stone.magnetized = true;
                stone.explosion_left = delay;
                triggered.push(stone.pos);
            }
        }
        let reach = self.widened_of(clock.source, radius);
        let self_hull = self.hull.get(clock.source).map_or(Fixed::ZERO, |h| h.bound);
        for at in triggered {
            self.grant_stone_used_buff(clock.source);
            for enemy in
                self.enemy_area_targets(clock.source, at, crate::game::Radius::aoe(radius), true)
            {
                self.apply_magnetize(clock.source, enemy, level, false, None);
            }
            if self.alive(clock.source)
                && self.has_effect(clock.source, EffectId::EARTH_SPIRIT_MAGNETIZE_SELF)
                && self
                    .pos(clock.source)
                    .is_some_and(|pos| pos.within(at, reach + self_hull))
            {
                self.apply_magnetize(clock.source, clock.source, level, true, None);
            }
        }
    }

    fn tick_earth_spirit_stones(&mut self) {
        for index in (0..self.earth_spirit.stones.len()).rev() {
            let stone = &mut self.earth_spirit.stones[index];
            if !self.entities.contains(stone.id) {
                self.earth_spirit.stones.remove(index);
            } else if stone.magnetized {
                stone.explosion_left = stone.explosion_left.saturating_sub(1);
                if stone.explosion_left == 0 {
                    self.remove_stone(index);
                }
            }
        }
    }
}

fn magnetize_effect(effect: EffectId) -> bool {
    matches!(
        effect,
        EffectId::EARTH_SPIRIT_MAGNETIZE | EffectId::EARTH_SPIRIT_MAGNETIZE_SELF
    )
}
