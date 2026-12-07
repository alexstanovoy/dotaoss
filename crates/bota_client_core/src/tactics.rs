//! Public tactical queries over observed snapshots and static rule catalogues.
//!
//! Covers linear projectile motion and intercept geometry, static/evaluated ability summaries,
//! barrier and effective-health totals, and hostile ground-hazard proximity. Every function reads
//! only caller-supplied public views and [`bota_core`] definitions; no hidden state is inferred.
#![expect(
    clippy::float_arithmetic,
    reason = "kinematic intercept geometry and millisecond-to-second projections use floats"
)]

use bota_core::{Behavior, TargetTeam, UseSpec, rules};
use bota_proto::{
    AbilityId, BarrierKind, DamageKind, Fixed, Inflictor, ProjectileView, StatusFlags, Team,
    UnitKind, UnitView, Vec2, WorldView,
};

use crate::{AbilityEvalContext, MissileTrack, ability_area_radius, ability_base_damage};

/// Default collision radius in world units for linear projectiles whose ability data carries no
/// explicit width or radius key.
pub const DEFAULT_LINEAR_PROJECTILE_RADIUS: f64 = 100.0;

/// Ability data keys naming a linear projectile's collision width/radius, in priority order.
const LINEAR_RADIUS_KEYS: &[&str] = &[
    "arrow_width",
    "spear_width",
    "hook_width",
    "dragon_slave_width_initial",
    "blast_width_initial",
    "requiem_line_width_start",
    "wave_width",
    "shock_width",
    "dagger_width",
    "axe_width",
    "ghostship_width",
    "crack_width",
    "projectile_width",
    "missile_width",
    "start_width",
    "width",
    "start_radius",
    "radius_start",
    "starting_aoe",
    "collision_radius",
    "latch_radius",
    "dagger_radius",
    "twister_radius",
    "path_radius",
    "radius",
];

/// Ability data keys naming a linear projectile's travel speed, in priority order.
const LINEAR_SPEED_KEYS: &[&str] = &[
    "arrow_speed",
    "spear_speed",
    "hook_speed",
    "dragon_slave_speed",
    "orb_speed",
    "wave_speed",
    "shock_speed",
    "dagger_speed",
    "axe_speed",
    "blast_speed",
    "ghostship_speed",
    "requiem_line_speed",
    "projectile_speed",
    "travel_speed",
    "speed",
];

/// Ability data keys naming a primary effect or disable duration in seconds.
const DURATION_KEYS: &[&str] = &[
    "stun_duration",
    "duration",
    "slow_duration",
    "debuff_duration",
    "buff_duration",
    "silence_duration",
    "root_duration",
    "hex_duration",
    "AbilityDuration",
];

/// Estimated linear projectile motion in world units per second and collision radius.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LinearProjectileMotion {
    /// Velocity vector `[vx, vy]` in world units per second.
    pub velocity: [f64; 2],
    /// Euclidean travel speed in world units per second (`velocity[0].hypot(velocity[1])`).
    pub speed: f64,
    /// Estimated collision radius in world units.
    pub radius: f64,
}

/// Closest-approach geometry between a linear projectile ray and a stationary circular target over
/// a finite time horizon.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProjectileThreat {
    /// Seconds until closest approach (`0.0..=horizon_s`).
    pub time_to_closest_s: f64,
    /// Centre-to-centre distance at closest approach in world units.
    pub miss_distance: f64,
    /// Whether `miss_distance <= projectile_radius + target_bound`.
    pub hits: bool,
}

/// Static and context-evaluated tactical properties of one ability at a given level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AbilityTacticalFacts {
    pub damage_kind: Option<DamageKind>,
    pub base_damage: i32,
    pub cast_point_ms: u32,
    pub channel_time_ms: u32,
    pub full_cooldown_ms: u32,
    pub aoe_radius: i32,
    pub duration_ms: u32,
    pub is_aoe: bool,
    pub is_channelled: bool,
    pub is_immediate: bool,
    pub is_toggle: bool,
    pub is_passive: bool,
    pub is_ultimate: bool,
    pub root_disables: bool,
    pub pierces_bkb: bool,
    pub targets_allies: bool,
    pub targets_enemies: bool,
}

/// Summed remaining barrier absorption on a unit, kept strictly separated by [`BarrierKind`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BarrierTotals {
    pub physical: i32,
    pub magical: i32,
    pub all: i32,
}

/// Proximity of a position to the nearest hostile ground hazard in the snapshot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroundHazardProximity {
    /// True when the unit's bounding circle overlaps the ground zone.
    pub inside: bool,
    /// Signed distance in world units from the unit's outer hull to the zone edge (negative when
    /// overlapping, positive outside).
    pub distance_to_edge: f64,
    /// Ticks remaining before the zone activates (zero once active).
    pub formation_ticks: u32,
    /// Remaining active ticks if disclosed by the snapshot.
    pub ticks_left: Option<u32>,
    /// Radius of the ground hazard in world units.
    pub radius: i32,
}

/// Collision radius in world units for a linear projectile, read from observed ability/item data.
#[must_use]
pub fn linear_projectile_radius(view: &WorldView, proj: &ProjectileView) -> f64 {
    match proj.inflictor {
        Some(Inflictor::Ability(_)) => ability_float_value(view, proj, LINEAR_RADIUS_KEYS)
            .unwrap_or(DEFAULT_LINEAR_PROJECTILE_RADIUS),
        Some(Inflictor::Item(id)) => bota_core::item_def(id)
            .and_then(|def| match def.effect {
                UseSpec::Grenade(grenade) if grenade.radius > 0 => Some(f64::from(grenade.radius)),
                _ => None,
            })
            .unwrap_or(DEFAULT_LINEAR_PROJECTILE_RADIUS),
        _ => DEFAULT_LINEAR_PROJECTILE_RADIUS,
    }
}

/// Linear projectile velocity `[vx, vy]` in world units per second.
///
/// Prefers observed two-snapshot displacement from `track` when available; falls back to the
/// projectile's static data speed projected along `proj.facing`.
#[must_use]
pub fn linear_projectile_velocity(
    view: &WorldView,
    proj: &ProjectileView,
    track: Option<&MissileTrack>,
) -> [f64; 2] {
    if let Some(track) = track
        && let Some(prev_tick) = track.previous_tick
        && let Some(dt_ticks) = track.last_tick.checked_sub(prev_tick)
        && dt_ticks > 0
    {
        let scale = f64::from(rules::TICKS_PER_SECOND) / (f64::from(dt_ticks) * 65_536.0);
        let vx = (i64::from(track.position.x.raw) - i64::from(track.previous_position.x.raw))
            as f64
            * scale;
        let vy = (i64::from(track.position.y.raw) - i64::from(track.previous_position.y.raw))
            as f64
            * scale;
        if vx.is_finite() && vy.is_finite() {
            return [vx, vy];
        }
    }
    let speed = match proj.inflictor {
        Some(Inflictor::Ability(_)) => ability_float_value(view, proj, LINEAR_SPEED_KEYS),
        Some(Inflictor::Item(id)) => bota_core::item_def(id).and_then(|def| match def.effect {
            UseSpec::Grenade(grenade) if grenade.speed > 0 => Some(f64::from(grenade.speed)),
            _ => None,
        }),
        _ => None,
    };
    let Some(speed) = speed.filter(|&s| s.is_finite() && s > 0.0) else {
        return [0.0, 0.0];
    };
    let fixed_speed = Fixed {
        raw: (speed * 65_536.0)
            .round_ties_even()
            .clamp(0.0, f64::from(i32::MAX)) as i32,
    };
    let delta = bota_core::point_ahead(Vec2::ZERO, proj.facing, fixed_speed);
    [
        f64::from(delta.x.raw) / 65_536.0,
        f64::from(delta.y.raw) / 65_536.0,
    ]
}

/// Combined linear projectile velocity, scalar speed, and collision radius.
#[must_use]
pub fn linear_projectile_motion(
    view: &WorldView,
    proj: &ProjectileView,
    track: Option<&MissileTrack>,
) -> LinearProjectileMotion {
    let velocity = linear_projectile_velocity(view, proj, track);
    let speed = velocity[0].hypot(velocity[1]);
    let radius = linear_projectile_radius(view, proj);
    LinearProjectileMotion {
        velocity,
        speed,
        radius,
    }
}

/// Evaluates whether a linear projectile travelling from `proj_pos` with `motion` threatens a
/// circular target at `target_pos` (radius `target_bound`) over `0..=horizon_s` seconds.
///
/// Returns `None` if `horizon_s <= 0.0`, `motion` has zero speed, or inputs are non-finite.
#[must_use]
pub fn projectile_threat(
    proj_pos: Vec2,
    motion: LinearProjectileMotion,
    target_pos: Vec2,
    target_bound: f64,
    horizon_s: f64,
) -> Option<ProjectileThreat> {
    if !horizon_s.is_finite() || horizon_s <= 0.0 || !target_bound.is_finite() || target_bound < 0.0
    {
        return None;
    }
    let [vx, vy] = motion.velocity;
    let speed_sq = vx * vx + vy * vy;
    if !speed_sq.is_finite() || speed_sq <= 1e-6 {
        return None;
    }
    let rx = (i64::from(target_pos.x.raw) - i64::from(proj_pos.x.raw)) as f64 / 65_536.0;
    let ry = (i64::from(target_pos.y.raw) - i64::from(proj_pos.y.raw)) as f64 / 65_536.0;
    let t = ((rx * vx + ry * vy) / speed_sq).clamp(0.0, horizon_s);
    let cx = rx - vx * t;
    let cy = ry - vy * t;
    let miss_distance = cx.hypot(cy);
    let hits = miss_distance <= motion.radius.max(0.0) + target_bound;
    Some(ProjectileThreat {
        time_to_closest_s: t,
        miss_distance,
        hits,
    })
}

/// Tactical summary of `id` at `level` evaluated under `ctx`.
///
/// Returns `None` if `id` has no catalogue definition. When `level == 0`, level-indexed values
/// evaluate at rank 1 (`level = 1`) so unlearned abilities still expose their tactical shape.
#[must_use]
pub fn ability_tactical_facts(
    id: AbilityId,
    level: u8,
    ctx: &AbilityEvalContext<'_>,
) -> Option<AbilityTacticalFacts> {
    let def = bota_core::ability_def(id)?;
    let eval_level = level.max(1);
    let rank = usize::from(eval_level - 1);
    let data = bota_core::ability_data(def.key);

    let damage_kind = def.damage.or_else(|| data.and_then(|d| d.damage));
    let base_damage = ability_base_damage(id, eval_level).max(0);
    let cast_point_ms = data
        .and_then(|d| d.cast_point.get(rank).or_else(|| d.cast_point.last()))
        .map_or(def.point, |ms| ms.0);
    let channel_time_ms = bota_core::ability_channel_time(id, eval_level).map_or(0, |ms| ms.0);
    let full_cooldown_ms = data
        .and_then(|d| d.cooldown.get(rank).or_else(|| d.cooldown.last()))
        .map(|ms| ms.0)
        .filter(|&ms| ms > 0)
        .unwrap_or_else(|| {
            let ticks = bota_core::ability_cooldown(id, eval_level);
            ticks.saturating_mul(1000) / rules::TICKS_PER_SECOND
        });
    let aoe_radius = ability_area_radius(id, eval_level, ctx).max(0);
    let duration_ms = data
        .and_then(|d| {
            DURATION_KEYS
                .iter()
                .find_map(|&key| {
                    let entry = d.find(key)?;
                    let dec = crate::eval_ability_value(entry, rank, ctx);
                    (dec.0 > 0).then_some(dec.0 as u32)
                })
                .or_else(|| {
                    d.values.iter().find_map(|entry| {
                        (entry.name.ends_with("_duration") && entry.name != "fade_duration")
                            .then(|| crate::eval_ability_value(entry, rank, ctx))
                            .and_then(|dec| (dec.0 > 0).then_some(dec.0 as u32))
                    })
                })
        })
        .unwrap_or_else(|| def.duration.saturating_mul(1000) / rules::TICKS_PER_SECOND);

    let behavior = def.behavior;
    let target_team = def.target_team.or_else(|| data.and_then(|d| d.target_team));
    let targets_allies = matches!(target_team, Some(TargetTeam::Friendly | TargetTeam::Both));
    let targets_enemies = matches!(target_team, Some(TargetTeam::Enemy | TargetTeam::Both))
        || (target_team.is_none() && def.at_an_enemy);
    let pierces_bkb = def.pierces.reaches(Some(UnitKind::Hero))
        || data.and_then(|d| d.pierces_immunity).unwrap_or(false);

    Some(AbilityTacticalFacts {
        damage_kind,
        base_damage,
        cast_point_ms,
        channel_time_ms,
        full_cooldown_ms,
        aoe_radius,
        duration_ms,
        is_aoe: behavior.has(Behavior::AOE) || aoe_radius > 0,
        is_channelled: behavior.has(Behavior::CHANNELLED) || channel_time_ms > 0,
        is_immediate: behavior.has(Behavior::IMMEDIATE),
        is_toggle: behavior.has(Behavior::TOGGLE),
        is_passive: def.passive || behavior.has(Behavior::PASSIVE),
        is_ultimate: def.ultimate,
        root_disables: behavior.has(Behavior::ROOT_DISABLES),
        pierces_bkb,
        targets_allies,
        targets_enemies,
    })
}

/// Convenience wrapper for [`ability_tactical_facts`] with default (un-upgraded) hero context.
#[must_use]
pub fn ability_static_facts(id: AbilityId, level: u8) -> Option<AbilityTacticalFacts> {
    ability_tactical_facts(id, level, &AbilityEvalContext::default())
}

/// Sums the visible barriers worn by `unit`, separated by [`BarrierKind`].
#[must_use]
pub fn barrier_totals(unit: &UnitView) -> BarrierTotals {
    let mut totals = BarrierTotals::default();
    for barrier in &unit.barriers {
        let amount = i32::try_from(barrier.remaining).unwrap_or(i32::MAX);
        match barrier.kind {
            BarrierKind::Physical => totals.physical = totals.physical.saturating_add(amount),
            BarrierKind::Magical => totals.magical = totals.magical.saturating_add(amount),
            BarrierKind::All => totals.all = totals.all.saturating_add(amount),
        }
    }
    totals
}

/// Effective raw pre-mitigation damage of `kind` required to kill `unit`, combining its current
/// health, mitigation (`armor` / `magic_resist`), and applicable barriers.
///
/// Returns `0` for a dead unit and `i32::MAX` for an invulnerable or 100%-resistant unit.
#[must_use]
pub fn effective_hp(unit: &UnitView, kind: DamageKind) -> i32 {
    if unit.hp <= 0 {
        return 0;
    }
    if unit.statuses.bits & StatusFlags::INVULNERABLE != 0 {
        return i32::MAX;
    }
    let barriers = barrier_totals(unit);
    let post_mitigation_pool = match kind {
        DamageKind::Physical => i64::from(unit.hp)
            .saturating_add(i64::from(barriers.physical))
            .saturating_add(i64::from(barriers.all)),
        DamageKind::Magical => i64::from(unit.hp)
            .saturating_add(i64::from(barriers.magical))
            .saturating_add(i64::from(barriers.all)),
        DamageKind::Pure => i64::from(unit.hp).saturating_add(i64::from(barriers.all)),
    };
    let factor = bota_core::mitigate(
        1_000_000,
        kind,
        unit.armor,
        bota_core::magic_resist_bp(unit.magic_resist),
    );
    if factor <= 0 {
        return i32::MAX;
    }
    let raw = (post_mitigation_pool.saturating_mul(1_000_000) / i64::from(factor))
        .clamp(0, i64::from(i32::MAX));
    raw as i32
}

/// Whether `unit` cannot currently be targeted or damaged by plain attacks.
#[must_use]
pub fn is_attack_immune(unit: &UnitView) -> bool {
    const IMMUNE: u32 = StatusFlags::ETHEREAL
        | StatusFlags::INVULNERABLE
        | StatusFlags::UNTARGETABLE
        | StatusFlags::OUT_OF_GAME;
    unit.statuses.bits & IMMUNE != 0
}

/// Nearest visible hostile ground hazard to a circular body at `pos` with collision hull `bound`.
///
/// Prefers overlapping hazards (`distance_to_edge <= 0`), breaking ties by smallest
/// `distance_to_edge` and earliest `formation_ticks`.
#[must_use]
pub fn nearest_hostile_ground_hazard(
    view: &WorldView,
    viewer: Team,
    pos: Vec2,
    bound: f64,
) -> Option<GroundHazardProximity> {
    let bound = bound.max(0.0);
    let mut best: Option<GroundHazardProximity> = None;
    for zone in &view.ground_zones {
        if zone.team == viewer {
            continue;
        }
        let dx = (i64::from(pos.x.raw) - i64::from(zone.center.x.raw)) as f64 / 65_536.0;
        let dy = (i64::from(pos.y.raw) - i64::from(zone.center.y.raw)) as f64 / 65_536.0;
        let edge = dx.hypot(dy) - f64::from(zone.radius.max(0)) - bound;
        let candidate = GroundHazardProximity {
            inside: edge <= 0.0,
            distance_to_edge: edge,
            formation_ticks: zone.formation_ticks,
            ticks_left: (zone.remaining_ticks > 0).then_some(zone.remaining_ticks),
            radius: zone.radius,
        };
        let replaces = best.is_none_or(|cur| {
            candidate
                .distance_to_edge
                .total_cmp(&cur.distance_to_edge)
                .then(candidate.formation_ticks.cmp(&cur.formation_ticks))
                .is_lt()
        });
        if replaces {
            best = Some(candidate);
        }
    }
    best
}

fn ability_float_value(view: &WorldView, proj: &ProjectileView, keys: &[&str]) -> Option<f64> {
    let Inflictor::Ability(id) = proj.inflictor? else {
        return None;
    };
    let def = bota_core::ability_def(id)?;
    let data = bota_core::ability_data(def.key)?;
    let level_idx = proj
        .source
        .and_then(|src| view.unit(src))
        .and_then(|unit| unit.abilities.iter().find(|ab| ab.id == id))
        .map_or(0, |ab| usize::from(ab.level.unwrap_or(0).saturating_sub(1)));
    for &key in keys {
        let Some(entry) = data.find(key) else {
            continue;
        };
        if entry.levels.is_empty() {
            continue;
        }
        let dec = entry.levels[level_idx.min(entry.levels.len() - 1)];
        if dec.0 > 0 {
            return Some(f64::from(dec.0) / 1000.0);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use bota_proto::{Angle, Attributes, BarrierView, EntityId, GroundZoneView, ItemId};

    fn empty_view() -> WorldView {
        WorldView {
            tick: 10,
            viewer: Some(Team::Radiant),
            ..WorldView::default()
        }
    }

    fn stub_unit() -> UnitView {
        UnitView {
            id: EntityId {
                idx: 1,
                generation: 1,
            },
            kind: UnitKind::Hero,
            team: Team::Radiant,
            pos: Vec2::from_ints(5000, 5000),
            facing: Angle { brads: 0 },
            hp: 1000,
            max_hp: 1000,
            mana: 400,
            max_mana: 400,
            move_speed: Fixed::from_int(300),
            attack_damage: 60,
            attack_damage_min: 55,
            attack_damage_max: 65,
            attack_range: Fixed::from_int(500),
            attack_speed: 100,
            attack_speed_fraction: 0,
            attack_time: 1000,
            attack_point: 300,
            armor: Fixed::from_int(10),
            magic_resist: Fixed::from_ratio(25, 100),
            vision_radius: Some(Fixed::from_int(1800)),
            true_sight_radius: None,
            bound: Fixed::from_int(24),
            collision: Fixed::from_int(24),
            statuses: StatusFlags { bits: 0 },
            active_item: None,
            activity: bota_proto::ActivityView::default(),
            barriers: Vec::new(),
            attributes: Attributes {
                strength: Fixed::from_int(20),
                agility: Fixed::from_int(20),
                intelligence: Fixed::from_int(20),
            },
            primary: None,
            hero: None,
            owner: None,
            level: 1,
            abilities: Vec::new(),
            items: Vec::new(),
            effects: Vec::new(),
            hp_regen: Fixed::ZERO,
            mana_regen: Fixed::ZERO,
            town_portal: None,
            neutral_creep: None,
            cast: None,
            queue: Vec::new(),
            status_resist: Fixed::ZERO,
            evasion: Fixed::ZERO,
            seen_by: None,
            hit_health: None,
            vision_grant: None,
            cast_rates: None,
            gathering: None,
            lit_for: None,
            forced: None,
            channel: None,
            creep_tier: None,
            action_phase: None,
            controllable_by: None,
            is_illusion: false,
            model_team_override: None,
            neutral: None,
            control_host: None,
            template: None,
            summoned_by: None,
            deny: None,
            objective_ready: None,
            ability_layout_epoch: 0,
        }
    }

    #[test]
    fn linear_projectile_uses_observed_track_or_catalogue_fallback_and_detects_intercept() {
        let view = empty_view();
        let proj = ProjectileView {
            id: EntityId {
                idx: 7,
                generation: 1,
            },
            pos: Vec2::from_ints(1000, 1000),
            facing: Angle { brads: 0 },
            team: Team::Dire,
            source: None,
            target: None,
            inflictor: Some(Inflictor::Ability(AbilityId::MEAT_HOOK)),
            seen_by: None,
            model: None,
            disjointable: false,
            homing: false,
        };
        let fallback = linear_projectile_motion(&view, &proj, None);
        assert!(fallback.speed > 1000.0, "hook speed={}", fallback.speed);
        assert!(fallback.radius > 0.0, "hook radius={}", fallback.radius);

        let track = MissileTrack {
            id: proj.id,
            first_tick: 8,
            last_tick: 10,
            previous_tick: Some(9),
            position: Vec2::from_ints(1050, 1000),
            previous_position: Vec2::from_ints(1000, 1000),
        };
        let observed = linear_projectile_motion(&view, &proj, Some(&track));
        assert!((observed.velocity[0] - 1500.0).abs() < 1e-3);
        assert!(observed.velocity[1].abs() < 1e-3);

        let direct = projectile_threat(proj.pos, observed, Vec2::from_ints(1750, 1020), 24.0, 2.0)
            .expect("direct threat");
        assert!(direct.hits);
        assert!((direct.time_to_closest_s - 0.5).abs() < 1e-3);
        assert!((direct.miss_distance - 20.0).abs() < 1e-3);

        let wide_miss =
            projectile_threat(proj.pos, observed, Vec2::from_ints(1750, 1500), 24.0, 2.0)
                .expect("miss geometry");
        assert!(!wide_miss.hits);
        assert!((wide_miss.miss_distance - 500.0).abs() < 1e-3);

        let grenade = ProjectileView {
            inflictor: Some(Inflictor::Item(ItemId::BLOOD_GRENADE)),
            ..proj
        };
        let grenade_motion = linear_projectile_motion(&view, &grenade, None);
        assert!(grenade_motion.speed > 0.0);
        assert!(grenade_motion.radius > 0.0);
    }

    #[test]
    fn ability_tactical_facts_extracts_damage_aoe_channel_and_flags() {
        let hook = ability_static_facts(AbilityId::MEAT_HOOK, 4).expect("meat hook");
        assert_eq!(hook.damage_kind, Some(DamageKind::Pure));
        assert_eq!(hook.base_damage, 360);
        assert!(hook.cast_point_ms > 0);
        assert!(hook.pierces_bkb);
        assert!(!hook.is_passive);

        let bolt = ability_static_facts(AbilityId::STORM_BOLT, 4).expect("storm bolt");
        assert_eq!(bolt.damage_kind, Some(DamageKind::Magical));
        assert_eq!(bolt.base_damage, 320);
        assert!(bolt.is_aoe);
        assert!(bolt.aoe_radius > 0);
        assert!(bolt.duration_ms > 0);
        assert!(bolt.targets_enemies);

        let raze = ability_static_facts(AbilityId::RAZE_NEAR, 4).expect("raze");
        assert_eq!(raze.damage_kind, Some(DamageKind::Magical));
        assert_eq!(raze.base_damage, 280);
        assert!(raze.cast_point_ms > 0);
    }

    #[test]
    fn barrier_totals_effective_hp_and_attack_immunity_reflect_unit_state() {
        let mut unit = stub_unit();
        unit.barriers.push(BarrierView {
            kind: BarrierKind::Physical,
            remaining: 200,
            maximum: 200,
            effect: None,
            inflictor: None,
        });
        unit.barriers.push(BarrierView {
            kind: BarrierKind::Magical,
            remaining: 300,
            maximum: 300,
            effect: None,
            inflictor: None,
        });
        unit.barriers.push(BarrierView {
            kind: BarrierKind::All,
            remaining: 100,
            maximum: 100,
            effect: None,
            inflictor: None,
        });
        let totals = barrier_totals(&unit);
        assert_eq!(
            totals,
            BarrierTotals {
                physical: 200,
                magical: 300,
                all: 100,
            }
        );
        // 10 armor => 1/(1 + 0.6) = 0.625 taken => 1300 / 0.625 = 2080 EHP.
        assert!((effective_hp(&unit, DamageKind::Physical) - 2080).abs() <= 2);
        // 25% magic resist => 1400 / 0.75 = 1866 EHP.
        assert!((effective_hp(&unit, DamageKind::Magical) - 1866).abs() <= 2);
        // Pure ignores armor & magic resist and only All barrier applies => 1100.
        assert_eq!(effective_hp(&unit, DamageKind::Pure), 1100);

        assert!(!is_attack_immune(&unit));
        unit.statuses.bits |= StatusFlags::ETHEREAL;
        assert!(is_attack_immune(&unit));
        unit.statuses.bits = StatusFlags::INVULNERABLE;
        assert_eq!(effective_hp(&unit, DamageKind::Pure), i32::MAX);
    }

    #[test]
    fn nearest_hostile_ground_hazard_ignores_allied_zones_and_orders_by_edge_distance() {
        let mut view = empty_view();
        view.ground_zones.push(GroundZoneView {
            id: 1,
            ability: AbilityId::ACID_SPRAY,
            team: Team::Radiant,
            center: Vec2::from_ints(5000, 5000),
            radius: 400,
            remaining_ticks: 120,
            formation_ticks: 0,
        });
        view.ground_zones.push(GroundZoneView {
            id: 2,
            ability: AbilityId::ACID_SPRAY,
            team: Team::Dire,
            center: Vec2::from_ints(5600, 5000),
            radius: 300,
            remaining_ticks: 90,
            formation_ticks: 0,
        });
        view.ground_zones.push(GroundZoneView {
            id: 3,
            ability: AbilityId::ACID_SPRAY,
            team: Team::Dire,
            center: Vec2::from_ints(5100, 5000),
            radius: 250,
            remaining_ticks: 45,
            formation_ticks: 12,
        });
        let hazard =
            nearest_hostile_ground_hazard(&view, Team::Radiant, Vec2::from_ints(5000, 5000), 24.0)
                .expect("hostile hazard");
        assert!(hazard.inside);
        assert_eq!(hazard.formation_ticks, 12);
        assert_eq!(hazard.ticks_left, Some(45));
        assert!((hazard.distance_to_edge - (-174.0)).abs() < 1e-3);
    }
}
