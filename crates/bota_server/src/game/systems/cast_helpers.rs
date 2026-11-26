//! Reusable cast validation, target spell-shield resolution, and deterministic spatial queries.

use bota_core::{
    ability_def, isqrt64, kind_def, point_ahead, point_along, rules, segment_distance_squared,
};
use bota_proto::{AbilityId, Angle, Fixed, Target, Team, Vec2};

use super::ground_wave::unit_dir_milli;
use crate::engine::Entity;
use crate::game::{World, wire_id};

/// Unit vector from `from` to `to`, or along `facing` when they coincide.
pub(super) fn unit_dir_or_facing(from: Vec2, to: Vec2, facing: Angle) -> Vec2 {
    if from == to {
        point_ahead(Vec2::ZERO, facing, Fixed::ONE)
    } else {
        point_along(Vec2::ZERO, to - from, Fixed::ONE)
    }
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
    /// (bypassed during Lotus Orb reflection), team & [`bota_core::TargetFilter`], disable-help,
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
                if ability_def(ability).is_some_and(|def| def.aim == bota_proto::Aim::Vector) =>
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
            self.kind.get(on).copied()?,
            ability_def(ability)?,
        );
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
            || (ability == AbilityId::DEATH_PACT && own && self.is_skeleton_archer(on));
        if !special_own
            && ((def.at_an_enemy && own)
                || !def.targets.takes(target_kind, own)
                || (own && on != caster && self.blocks_ally_targeting(on)))
        {
            return None;
        }
        if own && ability == AbilityId::NIGHTMARE && self.is_debuff_immune(on) {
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
                        && bota_core::ability_blocked_by_invulnerability(
                            ability,
                            s.invulnerable,
                            s.song_sleep_only,
                        )))
        }) {
            return None;
        }
        let pierces_talent = self.has_courier_piercing_upgrade(caster, ability)
            || (ability == AbilityId::REALITY_RIFT
                && self.ab_int(
                    caster,
                    bota_core::heroes::chaos_knight::D_RIFT,
                    "pierces_immunity",
                    0,
                ) > 0);
        if !self.valid_disruption_target(caster, ability, on)
            || (!own && !pierces_talent && !self.spell_reaches(ability, on))
        {
            return None;
        }
        let range = range_override.unwrap_or_else(|| {
            self.ability_cast_range(caster, ability, self.carried_level(caster, ability), own)
        });
        if !self.unrestricted_cast_target()
            && !self.within_reach(
                caster,
                on,
                rules::units(self.reach_of(caster, range) + rules::CAST_RANGE_MOTION_BUFFER),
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

    fn has_courier_piercing_upgrade(&self, caster: Entity, ability: AbilityId) -> bool {
        match ability {
            AbilityId::ARCANE_BOLT => {
                self.ab_int(
                    caster,
                    &bota_core::heroes::skywrath_mage::data::SKYWRATH_MAGE_ARCANE_BOLT,
                    "pierce_spell_immunity",
                    0,
                ) > 0
            }
            AbilityId::ENSNARE => {
                self.ab_int(
                    caster,
                    &bota_core::heroes::naga_siren::data::NAGA_SIREN_ENSNARE,
                    "can_target_magic_immune",
                    0,
                ) > 0
            }
            _ => false,
        }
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
                let to = bota_core::clamp_to_map(raw_to);
                if range > 0
                    && !self.item_wave_c.reflecting
                    && !from.within(to, rules::units(self.reach_of(caster, range)))
                {
                    return None;
                }
                Some((from, to, side))
            }
            Target::Unit(id) => {
                let on = self.of_wire(id).filter(|&u| self.alive(u))?;
                if !self.item_wave_c.reflecting && !self.can_see_of(caster, on) {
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
                let to = bota_core::clamp_to_map(self.pos(on)?);
                if range > 0
                    && !self.item_wave_c.reflecting
                    && !self.within_reach(
                        caster,
                        on,
                        rules::units(
                            self.reach_of(caster, range) + rules::CAST_RANGE_MOTION_BUFFER,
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
        if self.team.get(target).copied() == Some(source_team) {
            return true;
        }
        let level = self.carried_level(caster, ability).max(1);
        if !reflected && self.alive(caster) {
            self.reflect_ability_if_echo_shell(
                caster,
                ability,
                level,
                Target::Unit(wire_id(target)),
            );
        }
        !self.try_spell_block(target, source_team)
    }

    /// Whether `other` is a living, targetable enemy area-spell victim for `caster_side`,
    /// respecting invulnerability, banish, and Debuff Immunity (`pierces_bkb`).
    pub(crate) fn valid_area_enemy(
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
            && (pierces_bkb
                || (!self.is_debuff_immune(other)
                    && !self.stats.get(other).is_some_and(|s| s.spell_immune)))
    }

    /// Deterministic entity-order spatial query returning all valid enemies within `radius`
    /// (widened by `caster`'s AoE bonuses + victim hull bound) of `center`.
    pub fn enemies_in_radius(
        &self,
        caster: Entity,
        center: Vec2,
        radius: i32,
        pierces_bkb: bool,
    ) -> Vec<Entity> {
        let Some(side) = self.team.get(caster).copied() else {
            return Vec::new();
        };
        let reach = self.widened_of(caster, radius);
        self.entities
            .iter()
            .filter(|&other| {
                let hull = self.hull.get(other).map_or(Fixed::ZERO, |h| h.bound);
                self.valid_area_enemy(side, other, pierces_bkb)
                    && self
                        .pos(other)
                        .is_some_and(|p| p.within(center, reach + hull))
            })
            .collect()
    }

    /// Area-spell victims from the movement index using their current positions.
    pub(crate) fn enemies_near_point(&self, side: Team, center: Vec2, reach: Fixed) -> Vec<Entity> {
        let mut enemies = Vec::new();
        self.bodies.near(center, reach, |body| {
            if self.valid_area_enemy(side, body.entity, true)
                && self
                    .pos(body.entity)
                    .is_some_and(|at| at.within(center, reach + body.bound))
            {
                enemies.push(body.entity);
            }
        });
        enemies.sort_unstable();
        enemies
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
        let Some(side) = self.team.get(caster).copied() else {
            return Vec::new();
        };
        let reach = self.widened_of(caster, radius);
        self.entities
            .iter()
            .filter(|&ally| {
                if !include_self && ally == caster {
                    return false;
                }
                let hull = self.hull.get(ally).map_or(Fixed::ZERO, |h| h.bound);
                self.alive(ally)
                    && self.team.get(ally) == Some(&side)
                    && self.kind.get(ally).is_some_and(|&k| {
                        k == bota_proto::UnitKind::Hero
                            || (kind_def(k).struck_by_area_spells
                                && kind_def(k).selectable
                                && k != bota_proto::UnitKind::Courier)
                    })
                    && self
                        .stats
                        .get(ally)
                        .is_some_and(|s| !s.out_of_world && !s.invulnerable)
                    && self
                        .pos(ally)
                        .is_some_and(|p| p.within(center, reach + hull))
            })
            .collect()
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
        let fallback = self
            .transform
            .get(caster)
            .map_or(Angle::default(), |t| t.facing);
        let (dx_milli, dy_milli, _) = unit_dir_milli(origin, origin + dir, fallback);
        let start_r = self.widened_of(caster, start_radius).to_int();
        let end_r = self.widened_of(caster, end_radius).to_int();
        let len = i64::from(length.max(1));

        self.entities
            .iter()
            .filter(|&other| {
                if !self.valid_area_enemy(side, other, pierces_bkb) {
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
        let reach = self.widened_of(caster, width);
        self.entities
            .iter()
            .filter(|&other| {
                if !self.valid_area_enemy(side, other, pierces_bkb) {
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
pub(super) fn unit_direction(from: Vec2, to: Vec2, fallback: Angle) -> Vec2 {
    if to == from {
        return bota_core::point_ahead(Vec2::ZERO, fallback, Fixed::ONE);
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
pub(super) fn step_in_direction(pos: Vec2, dir: Vec2, step: Fixed) -> Vec2 {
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
