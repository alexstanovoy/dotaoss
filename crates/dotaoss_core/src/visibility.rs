//! Disclosure rules shared by live views and replay projection.

use dotaoss_proto::{
    AbilityId, Angle, EffectId, EntityId, Fixed, GameSpan, GroundZoneView, HeroId, ItemId, Team,
    Ticks, UnitKind, UnitView, Vec2, WorldView,
};

use crate::{Behavior, item_def};

#[derive(Clone, Copy)]
pub struct ItemUseVisibility {
    pub deliver: bool,
    pub caster: bool,
    pub destination: bool,
    pub target: bool,
}

/// A visible recipient cannot authorize delivery. A caster seen before a use
/// that breaks invisibility can authorize delivery without naming the caster.
/// Own-side uses keep their aimed point, but still withhold an unidentifiable
/// or disguised unit target handle.
pub fn item_used_visibility(
    item: ItemId,
    own_caster: bool,
    caster_before: bool,
    caster_after: bool,
    point_visible: bool,
    unit_target_visible: Option<bool>,
) -> ItemUseVisibility {
    let breaks_invisibility =
        item_def(item).is_some_and(|def| !def.behavior.has(Behavior::IGNORE_INVISIBLE));
    let target_visible = unit_target_visible.unwrap_or(true);
    let destination = own_caster || (point_visible && target_visible);
    ItemUseVisibility {
        deliver: own_caster || caster_after || (caster_before && breaks_invisibility),
        caster: own_caster || caster_after,
        destination,
        target: destination && target_visible,
    }
}

pub fn redact_item_used(
    caster: &mut Option<EntityId>,
    at: &mut Option<Vec2>,
    target: &mut Option<EntityId>,
    show_caster: bool,
    show_destination: bool,
    show_target: bool,
) {
    if !show_caster {
        *caster = None;
    }
    if !show_destination {
        *at = None;
    }
    if !show_target {
        *target = None;
    }
}

/// What a side is told of a unit's jump from one spot to another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JumpVisibility {
    /// Whether the side is told of the jump at all.
    pub deliver: bool,
    /// Whether it is told where the unit stood.
    pub from: bool,
    /// Whether it is told where the unit stands now.
    pub to: bool,
}

/// A jump is told, with the end the side saw the unit at, to the unit's own side and to a
/// side that saw the unit stand before it or sees it stand after. Sight of bare ground
/// tells a side nothing: a unit it cannot see is not told of at the spot it left or came to.
pub const fn jump_visibility(own: bool, seen_before: bool, seen_after: bool) -> JumpVisibility {
    JumpVisibility {
        deliver: own || seen_before || seen_after,
        from: own || seen_before,
        to: own || seen_after,
    }
}

/// Blanks the ends of a jump that a side is not told.
pub fn redact_jump(from: &mut Option<Vec2>, to: &mut Option<Vec2>, told: JumpVisibility) {
    if !told.from {
        *from = None;
    }
    if !told.to {
        *to = None;
    }
}

/// Blanks unseen unit handles on an item proc and reports whether the event remains visible.
pub fn redact_item_proc(
    carrier: &mut Option<dotaoss_proto::EntityId>,
    target: &mut Option<dotaoss_proto::EntityId>,
    show_carrier: bool,
    show_target: bool,
) -> bool {
    if !show_carrier {
        *carrier = None;
    }
    if !show_target {
        *target = None;
    }
    carrier.is_some() || target.is_some()
}

/// Opponents need sight of the landing point to learn where a channel goes.
pub fn teleport_visible_to(
    viewer: Team,
    caster: Team,
    sees_destination: impl FnOnce() -> bool,
) -> bool {
    viewer == caster || sees_destination()
}

/// Split Earth ground-zone views represent pending Shard echoes.
pub fn ground_zone_is_public(ability: AbilityId) -> bool {
    ability == AbilityId::SPLIT_EARTH
}

/// Public markers and zones in sight are visible to opponents with their timers removed.
pub fn project_ground_zone(
    zone: &mut GroundZoneView,
    viewer: Team,
    sees_circle: impl FnOnce(Vec2, i32) -> bool,
) -> bool {
    if zone.team == viewer {
        return true;
    }
    if !ground_zone_is_public(zone.ability) && !sees_circle(zone.center, zone.radius) {
        return false;
    }
    zone.remaining_ticks = Ticks::ZERO;
    zone.formation_ticks = Ticks::ZERO;
    true
}

/// Deterministically orders, caps, and viewer-locally numbers `ground_zones` across live views,
/// replay projection, and `.dem` conversion without consulting hidden enemy timers or pool order.
pub fn finalize_ground_zones(viewer: Option<Team>, zones: &mut Vec<GroundZoneView>) {
    use core::cmp::Reverse;

    zones.sort_unstable_by_key(|zone| {
        let priority = if ground_zone_is_public(zone.ability) {
            0u8
        } else if viewer.is_none() || viewer == Some(zone.team) {
            1u8
        } else {
            2u8
        };
        let disclosed_timing = viewer.is_none() || viewer == Some(zone.team);
        let remaining = if disclosed_timing {
            zone.remaining_ticks
        } else {
            Ticks::ZERO
        };
        let formation = if disclosed_timing {
            zone.formation_ticks
        } else {
            Ticks::ZERO
        };
        (
            priority,
            Reverse(remaining),
            Reverse(formation),
            zone.ability.0,
            zone.team as u8,
            zone.center.x.raw,
            zone.center.y.raw,
            Reverse(zone.radius),
        )
    });
    zones.truncate(dotaoss_proto::MAX_GROUND_ZONES_VIEW);
    for (index, zone) in zones.iter_mut().enumerate() {
        debug_assert!(zone.radius >= 0);
        zone.id = index as u32;
    }
}

/// Applies the publication permissions measured when a spatial event happened.
pub fn project_scene_event(event: &mut dotaoss_proto::EventKind, viewer: Team) -> bool {
    use dotaoss_proto::EventKind;
    match event {
        EventKind::AbilityCast {
            point,
            target,
            facing,
            level,
            audience,
            ..
        } => {
            let seen = audience.take();
            if !seen.is_some_and(|seen| seen.point.by(viewer)) {
                *point = None;
            }
            if !seen.is_some_and(|seen| seen.target.by(viewer)) {
                *target = None;
            }
            if !seen.is_some_and(|seen| seen.source.by(viewer)) {
                *facing = None;
            }
            if !seen.is_some_and(|seen| seen.level.by(viewer)) {
                *level = None;
            }
            seen.is_none_or(|seen| seen.event.by(viewer))
        }
        EventKind::ProjectileLaunched {
            source,
            target,
            audience,
            ..
        } => {
            let Some(seen) = audience.take() else {
                return false;
            };
            if !seen.source.by(viewer) {
                *source = None;
            }
            if !seen.target.by(viewer) {
                *target = None;
            }
            seen.event.by(viewer)
        }
        EventKind::ProjectileEnded {
            target, audience, ..
        } => {
            let Some(seen) = audience.take() else {
                return false;
            };
            if !seen.target.by(viewer) {
                *target = None;
            }
            seen.event.by(viewer)
        }
        EventKind::UnitSpawned {
            source,
            inflictor,
            audience,
            ..
        } => {
            let Some(seen) = audience.take() else {
                return false;
            };
            if !seen.source.by(viewer) {
                *source = None;
                *inflictor = None;
            }
            seen.event.by(viewer)
        }
        EventKind::UnitRespawned { audience, .. } | EventKind::UnitDeathPose { audience, .. } => {
            audience.take().is_some_and(|seen| seen.event.by(viewer))
        }
        _ => false,
    }
}

/// A real opposing hero, tower, or fountain close enough sees through Mischief.
pub fn mischief_revealed_to(
    unit: Team,
    viewer: Team,
    enemy_nearby: impl FnOnce(Fixed) -> bool,
) -> bool {
    let radius = crate::heroes::monkey_king::data::MONKEY_KING_MISCHIEF_V.reveal_radius;
    viewer == unit || enemy_nearby(Fixed::from_int(radius.first().int()))
}

pub fn breaks_disguise(kind: UnitKind, real_hero: bool, at: Vec2, pos: Vec2, range: Fixed) -> bool {
    if kind == UnitKind::Tower {
        return pos.distance_squared(at) < range.squared_raw();
    }
    (real_hero || kind == UnitKind::Fountain) && pos.within(at, range)
}

/// The public lane creep sheet shown while an enemy's Mischief disguise holds.
pub fn mischief_disguise(id: EntityId, pos: Vec2, facing: Angle, team: Team) -> UnitView {
    let def = crate::lane_creep_def(UnitKind::CreepMelee).expect("melee lane creep");
    let per_second = |per_tick: Fixed| Fixed {
        raw: per_tick
            .raw
            .saturating_mul(i32::from(dotaoss_proto::TickRate::DOTA.per_second())),
    };
    UnitView {
        activity: Default::default(),
        objective_ready: None,
        deny: None,
        barriers: Vec::new(),
        id,
        kind: def.kind,
        team,
        pos,
        facing,
        hp: def.max_hp,
        max_hp: def.max_hp,
        mana: def.max_mana,
        max_mana: def.max_mana,
        move_speed: Fixed::from_int(def.move_speed),
        attack_damage: def.damage + def.damage_spread / 2,
        attack_damage_min: def.damage,
        attack_damage_max: def.damage + def.damage_spread,
        hp_regen: per_second(def.hp_regen),
        mana_regen: per_second(def.mana_regen),
        attack_range: Fixed::from_int(def.attack_range),
        attack_time: GameSpan::from_millis(def.attack_time),
        attack_point: GameSpan::from_millis(def.attack_point),
        attack_speed: def.attack_speed,
        attack_speed_fraction: 0,
        ability_layout_epoch: 0,
        active_item: None,
        armor: Fixed::from_int(def.armor),
        magic_resist: Fixed::from_ratio(def.magic_resist_pct, 100),
        status_resist: Fixed::ZERO,
        evasion: Fixed::ZERO,
        hit_health: None,
        collision: Fixed::from_int(def.collision),
        bound: Fixed::from_int(def.bound),
        vision_radius: None,
        vision_grant: None,
        true_sight_radius: None,
        statuses: Default::default(),
        attributes: def.attributes,
        primary: def.primary,
        hero: None,
        owner: None,
        level: 0,
        lit_for: None,
        creep_tier: def.tier,
        neutral_creep: None,
        seen_by: None,
        cast_rates: None,
        gathering: None,
        forced: None,
        channel: None,
        action_phase: None,
        cast: None,
        town_portal: None,
        abilities: Vec::new(),
        items: Vec::new(),
        effects: Vec::new(),
        queue: Vec::new(),
        controllable_by: None,
        is_illusion: false,
        model_team_override: None,
        neutral: None,
        control_host: None,
        template: crate::template_key(def, team).and_then(dotaoss_proto::UnitTemplateId::of_key),
        summoned_by: None,
        hidden_abilities: Vec::new(),
    }
}

/// Full snapshots retain the bearer in its unit or dead hero kit. The picked
/// hero also identifies Oracle in source replays without native ability sheets.
pub fn team_knows_prognosticate(view: &WorldView, team: Team) -> bool {
    let carries = |abilities: &[dotaoss_proto::AbilityView]| {
        abilities.iter().any(|ab| {
            ab.id == dotaoss_proto::AbilityId::PROGNOSTICATE
                && ab.level.is_some_and(|level| level > 0)
        })
    };
    view.units.iter().any(|unit| {
        unit.team == team
            && !unit.effects.iter().any(|effect| {
                matches!(
                    effect.id,
                    EffectId::ILLUSION | EffectId::REFLECTION_ILLUSION
                )
            })
            && carries(&unit.abilities)
    }) || view.players.iter().any(|player| {
        player.team == team
            && (player.hero == HeroId::ORACLE
                || player
                    .kit
                    .as_ref()
                    .is_some_and(|kit| carries(&kit.abilities)))
    })
}
