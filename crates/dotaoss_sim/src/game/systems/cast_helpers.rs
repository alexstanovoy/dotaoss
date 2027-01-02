//! Reusable cast validation, target spell-shield resolution, and deterministic spatial queries.

use dotaoss_core::{
    ability_def, isqrt64, kind_def, point_ahead, point_along, rules, segment_distance_squared,
};
use dotaoss_proto::{AbilityId, Angle, Fixed, Target, Team, Vec2};

use super::ground_wave::unit_dir_milli;
use crate::engine::Entity;
use crate::game::{CastCx, World};
use dotaoss_core::heroes::chaos_knight::data::CHAOS_KNIGHT_REALITY_RIFT_V as RIFT_V;
use dotaoss_core::heroes::naga_siren::data::NAGA_SIREN_ENSNARE_V;
use dotaoss_core::heroes::skywrath_mage::data::SKYWRATH_MAGE_ARCANE_BOLT_V;

/// Unit vector from `from` to `to`, or along `facing` when they coincide.
pub fn unit_dir_or_facing(from: Vec2, to: Vec2, facing: Angle) -> Vec2 {
    if from == to {
        point_ahead(Vec2::ZERO, facing, Fixed::ONE)
    } else {
        point_along(Vec2::ZERO, to - from, Fixed::ONE)
    }
}

/// How far apart two spots are, in whole units.
pub fn dist_units(a: Vec2, b: Vec2) -> i32 {
    (isqrt64(a.distance_squared(b)) >> Fixed::FRAC_BITS) as i32
}

/// How a wall aimed by a drag lies to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WallRun {
    /// On from where the drag began, the way it went (Kinetic Fence).
    Along,
    /// At a right angle to it (Wall of Replica).
    Across,
}

pub fn wall_endpoints(center: Vec2, normal: Vec2, width: Fixed) -> (Vec2, Vec2) {
    let half_width = i64::from(width.raw / 2);
    let offset = Vec2 {
        x: Fixed {
            raw: ((-i64::from(normal.y.raw) * half_width) >> Fixed::FRAC_BITS) as i32,
        },
        y: Fixed {
            raw: ((i64::from(normal.x.raw) * half_width) >> Fixed::FRAC_BITS) as i32,
        },
    };
    (
        dotaoss_core::clamp_to_map(center - offset),
        dotaoss_core::clamp_to_map(center + offset),
    )
}

/// Validated unit-target cast context returned by [`World::validate_unit_cast`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitCast {
    pub target: Entity,
    pub from: Vec2,
    pub to: Vec2,
    pub side: Team,
}

impl World {
    /// Validates a unit-targeted ability cast: checks alive caster & target, fog of war
    /// (bypassed during Lotus Orb reflection), team & [`dotaoss_core::TargetFilter`], disable-help,
    /// invulnerability (unless `allow_invulnerable`), courier spell immunity, and cast reach
    /// (including motion buffer, bypassed during reflection).
    pub fn validate_unit_cast(
        &self,
        caster: Entity,
        ability: AbilityId,
        target: Target,
        range_override: Option<i32>,
        allow_invulnerable: bool,
    ) -> Option<UnitCast> {
        let id = match target {
            Target::Unit(id) => id,
            Target::VectorUnit { unit, .. }
                if ability_def(ability).is_some_and(|def| {
                    def.behavior.has(dotaoss_core::Behavior::VECTOR_TARGETING)
                }) =>
            {
                unit
            }
            _ => return None,
        };
        let on = self.of_wire(id).filter(|&u| self.alive(u))?;
        if !self.alive(caster) || self.is_escape_boxed(on) {
            return None;
        }
        if !self.unrestricted_cast_target()
            && !self.can_see_of(caster, on)
            && !self.knows_disrupted_target(caster, ability, on)
        {
            return None;
        }
        let (from, to, side, target_side, target_kind, def) = (
            self.pos(caster)?,
            self.pos(on)?,
            self.team.get(caster).copied()?,
            self.team.get(on).copied()?,
            self.effective_target_kind(on)?,
            ability_def(ability)?,
        );
        let def = self.targeting(caster, def, false);
        let own = target_side == side;
        if matches!(ability, AbilityId::FROST_SHIELD | AbilityId::DEATH_CHARGE)
            && !self.valid_lich_friendly_target(caster, ability, on)
        {
            return None;
        }
        if matches!(ability, AbilityId::BLOODLUST | AbilityId::FIRE_SHIELD)
            && !self.valid_ogre_friendly_target(caster, ability, on)
        {
            return None;
        }
        let special_own = self.can_frostbite_own_clone(caster, ability, on)
            || self.can_target_own_ice_spire(caster, ability, on)
            || self.can_target_nether_ward(caster, ability, on)
            || self.can_shackle_ward(caster, ability, on)
            || (ability == AbilityId::DEATH_PACT && own && self.is_skeleton_archer(on))
            || (ability == AbilityId::REACTIVE_TAZER && own && self.is_creep_hero(on));
        if !special_own
            && self.planar_redirect != Some((caster, ability))
            && ((def.at_an_enemy && own)
                || !dotaoss_core::ability_target_kind(&def, Some(target_kind), own)
                || (own && on != caster && self.blocks_ally_targeting(on)))
        {
            return None;
        }
        if own
            && def
                .target_flags
                .has(dotaoss_core::TargetFlags::NOT_MAGIC_IMMUNE_ALLIES)
            && if matches!(
                dotaoss_core::admission::native_filter(&def).debuff_immune,
                dotaoss_core::admission::Native::Allow
            ) {
                self.magic_immune(on)
            } else {
                self.blocks_instant_effect(on, false)
            }
        {
            return None;
        }
        if !own
            && self.is_untargetable(on)
            && !self.can_target_disrupted(ability, on)
            && (ability != AbilityId::ENSNARE || self.ensnare_excludes_target(on))
        {
            return None;
        }
        if self.stats.get(on).is_none_or(|s| {
            !self.can_target_disrupted(ability, on)
                && (s.out_of_world
                    || (!allow_invulnerable
                        && dotaoss_core::ability_blocked_by_invulnerability(
                            ability,
                            s.invulnerable,
                            s.song_sleep_only,
                        )))
        }) {
            return None;
        }
        let pierces_talent = self.has_courier_piercing_upgrade(caster, ability)
            || (ability == AbilityId::REALITY_RIFT
                && self.lv_int(caster, &RIFT_V.pierces_immunity, 0) > 0);
        if !own && !pierces_talent && !self.spell_reaches(ability, on) {
            return None;
        }
        let range = range_override.unwrap_or_else(|| {
            self.ability_cast_range(caster, ability, self.carried_level(caster, ability), own)
        });
        if !self.unrestricted_cast_target()
            && !self.within_reach(
                caster,
                on,
                rules::units(
                    self.reach_of(caster, range) + dotaoss_core::ability_cast_range_buffer(ability),
                ),
            )
        {
            return None;
        }
        Some(UnitCast {
            target: on,
            from,
            to,
            side,
        })
    }

    /// [`World::validate_unit_cast`] of a cast at its own target.
    pub fn unit_aimed(&self, cast: CastCx) -> Option<UnitCast> {
        self.validate_unit_cast(cast.caster, cast.ability, cast.target, None, false)
    }

    /// [`World::validate_point_cast`] of a cast at its own target.
    pub fn point_aimed(&self, cast: CastCx) -> Option<(Vec2, Vec2, Team)> {
        self.validate_point_cast(cast.caster, cast.ability, cast.target, None)
    }

    fn has_courier_piercing_upgrade(&self, caster: Entity, ability: AbilityId) -> bool {
        match ability {
            AbilityId::ARCANE_BOLT => {
                self.lv_int(
                    caster,
                    &SKYWRATH_MAGE_ARCANE_BOLT_V.pierce_spell_immunity,
                    0,
                ) > 0
            }
            AbilityId::ENSNARE => {
                self.lv_int(caster, &NAGA_SIREN_ENSNARE_V.can_target_magic_immune, 0) > 0
            }
            _ => false,
        }
    }

    /// Resolves the center and normal of a wall that lies to its drag as `run` has it. One aimed at
    /// a point alone lies across the cast line.
    pub fn resolve_wall_cast(
        &self,
        caster: Entity,
        ability: AbilityId,
        target: Target,
        run: WallRun,
    ) -> Option<(Vec2, Vec2, Team)> {
        let vector = dotaoss_core::resolve_vector_cast(target, |_| None);
        let point = vector.map_or(target, |(start, _)| Target::Pos(start));
        let (from, center, side) = self.validate_point_cast(caster, ability, point, None)?;
        let (start, end) = vector.unwrap_or((from, center));
        let way = unit_dir_or_facing(start, end, self.facing_of(caster));
        let normal = match run {
            WallRun::Along if vector.is_some() => Vec2 {
                x: Fixed::ZERO - way.y,
                y: way.x,
            },
            WallRun::Along | WallRun::Across => way,
        };
        Some((center, normal, side))
    }

    /// Validates a point-targeted (or point-or-unit) ability cast: accepts `Target::Pos` or
    /// `Target::Unit` (resolving to the unit's position), checks alive caster, clamps target
    /// coordinates to the map, and verifies cast reach. Returns `(from, to, side)`.
    pub fn validate_point_cast(
        &self,
        caster: Entity,
        ability: AbilityId,
        target: Target,
        range_override: Option<i32>,
    ) -> Option<(Vec2, Vec2, Team)> {
        if !self.alive(caster) {
            return None;
        }
        let (from, side) = (self.pos(caster)?, self.team.get(caster).copied()?);
        let range = range_override.unwrap_or_else(|| {
            self.ability_cast_range(caster, ability, self.carried_level(caster, ability), false)
        });
        match target {
            Target::Pos(raw_to) => {
                let mut to = dotaoss_core::clamp_to_map(raw_to);
                if range > 0 && !self.is_reflecting_cast() {
                    let reach = rules::units(self.reach_of(caster, range));
                    if !from.within(to, reach) {
                        if range_override.is_none()
                            && ability_def(ability).is_some_and(|def| {
                                def.behavior.has(dotaoss_core::Behavior::OVERSHOOT)
                            })
                        {
                            to = dotaoss_core::clamp_to_map(dotaoss_core::move_towards(
                                from, to, reach,
                            ));
                        } else {
                            return None;
                        }
                    }
                }
                Some((from, to, side))
            }
            Target::Unit(id) => {
                let on = self.of_wire(id).filter(|&u| self.alive(u))?;
                if !self.is_reflecting_cast() && !self.can_see_of(caster, on) {
                    return None;
                }
                if let Some(def) = ability_def(ability) {
                    let own = self.team.get(on) == Some(&side);
                    let kind = self.kind.get(on).copied()?;
                    if (def.at_an_enemy && own)
                        || !def.targets.takes(kind, own)
                        || (!own && self.is_untargetable(on))
                    {
                        return None;
                    }
                }
                if self
                    .stats
                    .get(on)
                    .is_none_or(|s| s.out_of_world || s.invulnerable)
                {
                    return None;
                }
                let to = dotaoss_core::clamp_to_map(self.pos(on)?);
                if range > 0
                    && !self.is_reflecting_cast()
                    && !self.within_reach(
                        caster,
                        on,
                        rules::units(
                            self.reach_of(caster, range)
                                + dotaoss_core::ability_cast_range_buffer(ability),
                        ),
                    )
                {
                    return None;
                }
                Some((from, to, side))
            }
            Target::None | Target::Vector { .. } | Target::VectorUnit { .. } => None,
        }
    }

    /// Runs the Lotus Orb reflection and Linken's Sphere / Spell Block absorption pipeline for
    /// a unit-targeted spell on `target`.
    ///
    /// Returns `true` if the spell is NOT blocked and should apply its effects to `target`, or
    /// `false` if absorbed by Linken's Sphere / Spell Block (or if `target` is dead/invulnerable).
    pub fn resolve_unit_spell_target(
        &mut self,
        caster: Entity,
        target: Entity,
        ability: AbilityId,
        reflected: bool,
    ) -> bool {
        if !self.alive(target)
            || self.stats.get(target).is_none_or(|s| {
                !self.can_target_disrupted(ability, target) && (s.out_of_world || s.invulnerable)
            })
        {
            return false;
        }
        let source_team = self.team.get(caster).copied().unwrap_or(Team::Neutral);
        let level = self.carried_level(caster, ability).max(1);
        !self.check_ability_spell_shield(caster, target, ability, level, source_team, reflected)
    }

    /// Whether `other` is a living, targetable enemy area-spell victim for `caster_side`,
    /// respecting invulnerability, banish, and Debuff Immunity (`pierces_bkb`).
    pub fn valid_area_enemy(&self, caster_side: Team, other: Entity, pierces_bkb: bool) -> bool {
        self.valid_spell_hit_enemy(caster_side, other, pierces_bkb)
            && !self.blocks_instant_effect(other, pierces_bkb)
    }

    /// Whether `other` can receive a spell hit or timed modifier from `caster_side`, enforcing
    /// invulnerability, banish, and courier spell-protection without pre-filtering Debuff Immune
    /// heroes whose damage resistance and dormant debuffs resolve downstream.
    pub fn valid_spell_hit_enemy(
        &self,
        caster_side: Team,
        other: Entity,
        pierces_bkb: bool,
    ) -> bool {
        self.alive(other)
            && self.team.get(other).is_some_and(|&t| t != caster_side)
            && self
                .kind
                .get(other)
                .is_some_and(|&k| kind_def(k).struck_by_area_spells && kind_def(k).selectable)
            && !self.is_spell_blocked(other, pierces_bkb)
    }

    /// Deterministic entity-order spatial query returning all living, non-invulnerable allied
    /// units (heroes and basic units, excluding couriers/structures/wards) within `radius`
    /// (widened by `caster`'s AoE bonuses + ally hull bound) of `center`.
    pub fn allies_in_radius(
        &self,
        caster: Entity,
        center: Vec2,
        radius: i32,
        include_self: bool,
    ) -> Vec<Entity> {
        self.allies_in_area(
            caster,
            center,
            crate::game::Radius::aoe(radius),
            include_self,
        )
    }

    /// [`World::allies_in_radius`] over a radius that says itself whether the caster's AoE bonus
    /// is yet to widen it.
    pub fn allies_in_area(
        &self,
        caster: Entity,
        center: Vec2,
        radius: crate::game::Radius,
        include_self: bool,
    ) -> Vec<Entity> {
        let Some(query) = self.area_query(
            caster,
            crate::game::Allegiance::Allies,
            center,
            radius,
            crate::game::Pierce::NoBkb,
        ) else {
            return Vec::new();
        };
        let mut allies = self.area_targets(query);
        allies.retain(|&ally| {
            (include_self || ally != caster)
                && self.kind.get(ally) != Some(&dotaoss_proto::UnitKind::Courier)
        });
        allies.to_vec()
    }

    /// Deterministic entity-order spatial query matching [`World::allies_in_radius`], plus living,
    /// non-invulnerable, non-banished allied couriers within `radius` (widened by `caster`'s AoE
    /// bonuses + courier hull bound) of `center`.
    pub fn allies_and_couriers_in_radius(
        &self,
        caster: Entity,
        center: Vec2,
        radius: i32,
        include_self: bool,
    ) -> Vec<Entity> {
        self.allies_and_couriers_in_area(
            caster,
            center,
            crate::game::Radius::aoe(radius),
            include_self,
        )
    }

    /// [`World::allies_and_couriers_in_radius`] over a radius that says itself whether the
    /// caster's AoE bonus is yet to widen it.
    pub fn allies_and_couriers_in_area(
        &self,
        caster: Entity,
        center: Vec2,
        radius: crate::game::Radius,
        include_self: bool,
    ) -> Vec<Entity> {
        let Some(query) = self.area_query(
            caster,
            crate::game::Allegiance::Allies,
            center,
            radius,
            crate::game::Pierce::NoBkb,
        ) else {
            return Vec::new();
        };
        let mut allies = self.area_targets(query);
        allies.retain(|&ally| include_self || ally != caster);
        let side = query.side;
        self.for_each_area_candidate(center, query.reach, |unit| {
            if self.kind.get(unit) == Some(&dotaoss_proto::UnitKind::Courier)
                && self.team.get(unit) == Some(&side)
                && (include_self || unit != caster)
                && !self.is_spell_blocked(unit, true)
                && self
                    .pos(unit)
                    .is_some_and(|at| at.within(center, query.reach + self.area_bound(unit)))
            {
                allies.push_unique(unit);
            }
        });
        allies.sort_unstable();
        allies.to_vec()
    }

    /// Deterministic entity-order spatial query returning all valid enemies inside an expanding
    /// cone from `origin` along `dir` of `length`, interpolating width from `start_radius` to
    /// `end_radius` (both widened by `caster`'s AoE bonuses).
    #[allow(clippy::too_many_arguments)]
    pub fn enemies_in_cone(
        &self,
        caster: Entity,
        origin: Vec2,
        dir: Vec2,
        length: i32,
        start_radius: i32,
        end_radius: i32,
        pierces_bkb: bool,
    ) -> Vec<Entity> {
        let Some(side) = self.team.get(caster).copied() else {
            return Vec::new();
        };
        let fallback = self.facing_of(caster);
        let (dx_milli, dy_milli, _) = unit_dir_milli(origin, origin + dir, fallback);
        let start_r = self
            .resolve_radius(caster, crate::game::Radius::aoe(start_radius))
            .to_int();
        let end_r = self
            .resolve_radius(caster, crate::game::Radius::aoe(end_radius))
            .to_int();
        let len = i64::from(length.max(1));

        self.entities
            .iter()
            .filter(|&other| {
                if !self.valid_spell_hit_enemy(side, other, pierces_bkb) {
                    return false;
                }
                let Some(vpos) = self.pos(other) else {
                    return false;
                };
                let hull = i64::from(self.hull.get(other).map_or(0, |h| h.bound.to_int()));
                let rx = i64::from(vpos.x.to_int()) - i64::from(origin.x.to_int());
                let ry = i64::from(vpos.y.to_int()) - i64::from(origin.y.to_int());
                let dx = i64::from(dx_milli);
                let dy = i64::from(dy_milli);
                let fwd = (rx.saturating_mul(dx) + ry.saturating_mul(dy)) / 1000;
                let perp = (rx.saturating_mul(-dy) + ry.saturating_mul(dx)).abs() / 1000;
                if fwd < -hull || fwd > len + hull {
                    return false;
                }
                let t = fwd.clamp(0, len);
                let allowed_r = i64::from(start_r) + i64::from(end_r - start_r) * t / len + hull;
                if perp > allowed_r {
                    return false;
                }
                if fwd < 0 {
                    isqrt64(rx * rx + ry * ry) <= i64::from(start_r) + hull
                } else if fwd > len {
                    let ex = fwd - len;
                    isqrt64(ex * ex + perp * perp) <= i64::from(end_r) + hull
                } else {
                    true
                }
            })
            .collect()
    }

    /// Deterministic entity-order spatial query returning all valid enemies within `width`
    /// (widened by `caster`'s AoE bonuses + victim hull bound) of the segment `[start, end]`.
    pub fn enemies_in_line(
        &self,
        caster: Entity,
        start: Vec2,
        end: Vec2,
        width: i32,
        pierces_bkb: bool,
    ) -> Vec<Entity> {
        let Some(side) = self.team.get(caster).copied() else {
            return Vec::new();
        };
        let reach = self.resolve_radius(caster, crate::game::Radius::aoe(width));
        self.entities
            .iter()
            .filter(|&other| {
                if !self.valid_spell_hit_enemy(side, other, pierces_bkb) {
                    return false;
                }
                let Some(vpos) = self.pos(other) else {
                    return false;
                };
                let hull = self.hull.get(other).map_or(Fixed::ZERO, |h| h.bound);
                segment_distance_squared(vpos, start, end) <= (reach + hull).squared_raw()
            })
            .collect()
    }
}

/// Unit vector from `from` to `to`, or the caster’s facing when they coincide.
pub fn unit_direction(from: Vec2, to: Vec2, fallback: Angle) -> Vec2 {
    if to == from {
        return dotaoss_core::point_ahead(Vec2::ZERO, fallback, Fixed::ONE);
    }
    let delta = to - from;
    let len = isqrt64(delta.length_squared()).max(1);
    Vec2 {
        x: Fixed {
            raw: (i64::from(delta.x.raw) * i64::from(Fixed::ONE.raw) / len) as i32,
        },
        y: Fixed {
            raw: (i64::from(delta.y.raw) * i64::from(Fixed::ONE.raw) / len) as i32,
        },
    }
}

/// Advance along an already normalized direction, rounding the offsets toward zero.
pub fn step_in_direction(pos: Vec2, dir: Vec2, step: Fixed) -> Vec2 {
    Vec2 {
        x: Fixed {
            raw: pos.x.raw.saturating_add(
                (i64::from(dir.x.raw) * i64::from(step.raw) / i64::from(Fixed::ONE.raw)) as i32,
            ),
        },
        y: Fixed {
            raw: pos.y.raw.saturating_add(
                (i64::from(dir.y.raw) * i64::from(step.raw) / i64::from(Fixed::ONE.raw)) as i32,
            ),
        },
    }
}
