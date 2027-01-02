//! Disclosure rules shared by live views and replay projection.

use std::collections::BTreeMap;

use dotaoss_proto::{
    AbilityId, Angle, CooldownView, CreepTier, EffectId, EffectView, EntityId, Fixed, GameSpan,
    GroundZoneView, HeroId, Inflictor, ItemId, LaterFact, LaterFactAudience, PortalView, Team,
    Ticks, UnitKind, UnitUpgrades, UnitView, Vec2, WorldView, ZoneShape,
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

/// Blanks unseen unit handles on a proc event and reports whether the event remains visible.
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

/// Shared [`LaterFact`] visibility filter used by both live projection and replay projection.
pub fn project_later_facts(
    viewer: Option<Team>,
    src: &[LaterFact],
    out: &mut Vec<LaterFact>,
    mut sees_point: impl FnMut(Vec2) -> bool,
    mut sees_unit: impl FnMut(EntityId) -> bool,
) {
    out.clear();
    for fact in src {
        let keep = match fact.audience() {
            LaterFactAudience::Drop => false,
            LaterFactAudience::SpectatorOnly => viewer.is_none(),
            LaterFactAudience::Public => true,
            LaterFactAudience::Team(team) => viewer.is_none_or(|v| v == team),
            LaterFactAudience::Point(at) => viewer.is_none() || sees_point(at),
            LaterFactAudience::Units(id, also) => {
                viewer.is_none() || (sees_unit(id) && also.is_none_or(&mut sees_unit))
            }
        };
        if keep {
            out.push(fact.clone());
        }
    }
}

/// Shared [`PortalView`] visibility check used by both live projection and replay projection.
///
/// A portal pair is disclosed to `viewer` only when `viewer` is fogless, owns the portal, sees
/// either endpoint's ground spot, or carries either portal endpoint entity.
pub fn portal_visible_to(
    viewer: Option<Team>,
    portal: &PortalView,
    sees_point: impl FnMut(Vec2) -> bool,
    sees_endpoint: impl FnMut(EntityId) -> bool,
) -> bool {
    project_portal_for_viewer(viewer, *portal, sees_point, sees_endpoint).is_some()
}

/// Projects one [`PortalView`] for `viewer`, withholding any opposing endpoint whose ground spot
/// and entity are unseen by replacing the unseen endpoint's coordinates with the seen endpoint's
/// coordinates and clearing its endpoint handle.
#[must_use]
pub fn project_portal_for_viewer(
    viewer: Option<Team>,
    mut portal: PortalView,
    mut sees_point: impl FnMut(Vec2) -> bool,
    mut sees_endpoint: impl FnMut(EntityId) -> bool,
) -> Option<PortalView> {
    let Some(team) = viewer else {
        return Some(portal);
    };
    if portal.team == team {
        for endpoint in &mut portal.endpoints {
            if endpoint.is_some_and(|id| !sees_endpoint(id)) {
                *endpoint = None;
            }
        }
        return Some(portal);
    }
    let carried_entry = portal.endpoints[0].is_some_and(&mut sees_endpoint);
    let carried_exit = portal.endpoints[1].is_some_and(&mut sees_endpoint);
    let sees_entry = carried_entry || sees_point(portal.entry);
    let sees_exit = carried_exit || sees_point(portal.exit);
    if !sees_entry && !sees_exit {
        return None;
    }
    if !carried_entry {
        portal.endpoints[0] = None;
    }
    if !carried_exit {
        portal.endpoints[1] = None;
    }
    if !sees_entry {
        portal.entry = portal.exit;
    } else if !sees_exit {
        portal.exit = portal.entry;
    }
    Some(portal)
}

/// Opponents need sight of the landing point to learn where a channel goes.
pub fn teleport_visible_to(
    viewer: Team,
    caster: Team,
    sees_destination: impl FnOnce() -> bool,
) -> bool {
    viewer == caster || sees_destination()
}

/// Whether a ground zone is disclosed through fog without sight. All zones are disclosed by sight.
pub fn ground_zone_is_public(_inflictor: Inflictor) -> bool {
    false
}

/// Clips a wall segment `start..end` (half-width `half_width`) to its contiguous visible
/// sub-segments under `sees_circle`, invoking `on_segment` for each visible sub-segment without
/// heap allocation. Every emitted endpoint satisfies `sees_circle(p, half_width)` so fogged
/// origins and ends never leak, and dense sampling avoids gaps along long walls.
fn clip_wall_segments(
    start: Vec2,
    end: Vec2,
    half_width: i32,
    mut sees_circle: impl FnMut(Vec2, i32) -> bool,
    mut on_segment: impl FnMut(Vec2, Vec2),
) {
    let max_steps: usize = 64;
    let step_world_units: i64 = 48;
    let refine_scale: i64 = 32;

    let dx = i64::from(end.x.raw) - i64::from(start.x.raw);
    let dy = i64::from(end.y.raw) - i64::from(start.y.raw);
    let span_units = (dx.abs().max(dy.abs()) >> Fixed::FRAC_BITS).max(1);
    let steps = (span_units / step_world_units).clamp(1, max_steps as i64) as usize;
    let den = (steps as i64) * refine_scale;
    let point_at = |num: i64| -> Vec2 {
        Vec2 {
            x: Fixed {
                raw: (i64::from(start.x.raw) + dx * num / den) as i32,
            },
            y: Fixed {
                raw: (i64::from(start.y.raw) + dy * num / den) as i32,
            },
        }
    };

    let mut vis = [false; 65];
    for (i, slot) in vis.iter_mut().take(steps + 1).enumerate() {
        *slot = sees_circle(point_at((i as i64) * refine_scale), half_width);
    }

    let mut i = 0usize;
    while i <= steps {
        if !vis[i] {
            i += 1;
            continue;
        }
        let first = i;
        while i < steps && vis[i + 1] {
            i += 1;
        }
        let last = i;
        i += 1;

        let start_param = if first == 0 {
            0
        } else {
            let mut lo = ((first - 1) as i64) * refine_scale;
            let mut hi = (first as i64) * refine_scale;
            while lo + 1 < hi {
                let mid = (lo + hi) / 2;
                if sees_circle(point_at(mid), half_width) {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            hi
        };

        let end_param = if last == steps {
            den
        } else {
            let mut lo = (last as i64) * refine_scale;
            let mut hi = ((last + 1) as i64) * refine_scale;
            while lo + 1 < hi {
                let mid = (lo + hi) / 2;
                if sees_circle(point_at(mid), half_width) {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            lo
        };

        on_segment(point_at(start_param), point_at(end_param));
    }
}

/// Projects one ground zone for `viewer`, withholding hosted enemy areas while their host is
/// unseen, clipping enemy [`ZoneShape::Wall`] zones to their contiguous visible sub-segment(s),
/// and zeroing enemy timers, pushing all disclosed rows into `out`.
pub fn project_ground_zones_into(
    mut zone: GroundZoneView,
    viewer: Team,
    mut sees_circle: impl FnMut(Vec2, i32) -> bool,
    sees_host: impl FnOnce(EntityId) -> bool,
    out: &mut Vec<GroundZoneView>,
) {
    if let Some(host) = zone.host
        && !sees_host(host)
    {
        if zone.team != viewer {
            return;
        }
        zone.host = None;
    }
    if zone.team == viewer {
        out.push(zone);
        return;
    }
    if ground_zone_is_public(zone.inflictor) {
        zone.remaining = Ticks::ZERO;
        zone.formation = Ticks::ZERO;
        out.push(zone);
        return;
    }
    match zone.shape {
        ZoneShape::Circle { radius } | ZoneShape::Ring { outer: radius, .. } => {
            if !sees_circle(zone.at, radius) {
                return;
            }
            zone.remaining = Ticks::ZERO;
            zone.formation = Ticks::ZERO;
            out.push(zone);
        }
        ZoneShape::Wall { end, half_width } => {
            let base_id = zone.id;
            let mut seg_idx = 0u32;
            clip_wall_segments(
                zone.at,
                end,
                half_width,
                sees_circle,
                |seg_start, seg_end| {
                    let mut part = zone;
                    if seg_idx > 0 {
                        // `clip_wall_segments` samples at most 65 points (at most 33 disjoint
                        // visible segments), so the upper 8 bits avoid wrap collisions cleanly.
                        part.id = (seg_idx << 24) | (base_id & 0x00FF_FFFF);
                    }
                    part.at = seg_start;
                    part.shape = ZoneShape::Wall {
                        end: seg_end,
                        half_width,
                    };
                    part.remaining = Ticks::ZERO;
                    part.formation = Ticks::ZERO;
                    out.push(part);
                    seg_idx += 1;
                },
            );
        }
    }
}

fn inflictor_sort_key(inflictor: Inflictor) -> (u8, u16) {
    match inflictor {
        Inflictor::Ability(id) => (0, id.0),
        Inflictor::Item(id) => (1, id.0),
        Inflictor::MapRule(id) => (2, id as u16),
    }
}

fn shape_sort_key(shape: ZoneShape) -> (u8, i32, i32, i32) {
    match shape {
        ZoneShape::Circle { radius } => (0, -radius, 0, 0),
        ZoneShape::Ring { inner, outer } => (1, -outer, -inner, 0),
        ZoneShape::Wall { end, half_width } => (2, end.x.raw, end.y.raw, -half_width),
    }
}

/// Deterministically orders and caps `ground_zones` across live views, replay projection, and
/// `.dem` conversion without consulting hidden enemy timers or pool order, preserving each zone's
/// stable creation identity (`zone.id`) for viewer-local remapping.
pub fn finalize_ground_zones(viewer: Option<Team>, zones: &mut Vec<GroundZoneView>) {
    use core::cmp::Reverse;

    zones.sort_unstable_by_key(|zone| {
        let priority = if ground_zone_is_public(zone.inflictor) {
            0u8
        } else if viewer.is_none() || viewer == Some(zone.team) {
            1u8
        } else {
            2u8
        };
        let disclosed_timing = viewer.is_none() || viewer == Some(zone.team);
        let remaining = if disclosed_timing {
            zone.remaining
        } else {
            Ticks::ZERO
        };
        let formation = if disclosed_timing {
            zone.formation
        } else {
            Ticks::ZERO
        };
        (
            priority,
            Reverse(remaining),
            Reverse(formation),
            inflictor_sort_key(zone.inflictor),
            zone.team as u8,
            zone.at.x.raw,
            zone.at.y.raw,
            shape_sort_key(zone.shape),
            zone.id,
        )
    });
    zones.truncate(dotaoss_proto::MAX_GROUND_ZONES_VIEW);
}

/// Applies the publication permissions measured when a spatial event happened.
pub fn project_scene_event(event: &mut dotaoss_proto::EventKind, viewer: Team) -> bool {
    use dotaoss_proto::EventKind;
    match event {
        EventKind::AbilityCast {
            point,
            aim_end,
            target,
            facing,
            level,
            audience,
            ..
        } => {
            let seen = audience.take();
            if !seen.as_deref().is_some_and(|seen| seen.point.by(viewer)) {
                *point = None;
                *aim_end = None;
            }
            if !seen.as_deref().is_some_and(|seen| seen.target.by(viewer)) {
                *target = None;
            }
            if !seen.as_deref().is_some_and(|seen| seen.source.by(viewer)) {
                *facing = None;
            }
            if !seen.as_deref().is_some_and(|seen| seen.level.by(viewer)) {
                *level = None;
            }
            seen.as_deref().is_none_or(|seen| seen.event.by(viewer))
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
        EventKind::UnitRespawned { audience, .. } => {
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

/// Radius within which Monkey King's Mischief mimics a nearby lane creep instead of an open-ground
/// disguise.
///
/// Valve's `monkey_king_mischief` KV exports only `reveal_radius` (200) and no separate
/// creep-mimic search radius, so the mimic radius is assumed equal to `reveal_radius` until
/// measured directly in live Dota.
#[must_use]
pub fn mischief_creep_mimic_radius() -> Fixed {
    let radius = crate::heroes::monkey_king::data::MONKEY_KING_MISCHIEF_V.reveal_radius;
    Fixed::from_int(radius.first().int())
}

/// Captured creep tier and combat upgrade count frozen when Monkey King disguises beside a lane
/// creep, kept constant until the disguise ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MischiefCreepForm {
    pub tier: CreepTier,
    pub upgrades: u32,
}

/// Flagbearer Inspiration Aura active at a disguised creep's spot, matching what a real allied
/// melee lane creep standing at that position receives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MischiefFlagbearerAura {
    /// Visible Flagbearer emitting the aura, or `None` when the carrier is in fog.
    pub caster: Option<EntityId>,
    /// Whether the Flagbearer is Broken (shows the aura icon with 0 stacks and grants no stats).
    pub broken: bool,
    /// Wave-scaled magic resistance percentage granted by the aura (`4%` per 7:30, capped).
    pub magic_resist_pct: i32,
}

/// The public melee lane-creep sheet shown while an enemy's Mischief disguise holds beside a lane
/// creep, matching the captured creep's tier and wave upgrades, movement activity, Flagbearer
/// Inspiration Aura, level, passive ability book, timings, and template.
pub fn mischief_creep_disguise(
    id: EntityId,
    pos: Vec2,
    facing: Angle,
    team: Team,
    form: MischiefCreepForm,
    moving: bool,
    flagbearer_aura: Option<MischiefFlagbearerAura>,
) -> UnitView {
    let def =
        crate::lane_creep_def_for_tier(UnitKind::CreepMelee, form.tier).expect("melee lane creep");
    let steps = form.upgrades.min(crate::rules::WAVE_UPGRADE_CAP) as i32;
    let rate = dotaoss_proto::TickRate::DOTA;
    let per_second = |per_tick: Fixed| Fixed {
        raw: per_tick.raw.saturating_mul(i32::from(rate.per_second())),
    };
    let max_hp = def
        .max_hp
        .saturating_add(def.per_upgrade.hp.saturating_mul(steps));
    let max_mana = def
        .max_mana
        .saturating_add(def.per_upgrade.mana.saturating_mul(steps));
    let dmg_min = def
        .damage
        .saturating_add(def.per_upgrade.damage.saturating_mul(steps));
    let dmg_max = dmg_min.saturating_add(def.damage_spread);
    let attack_speed = Fixed::from_int(
        def.attack_speed
            .saturating_add(def.per_upgrade.attack_speed.saturating_mul(steps)),
    );
    let move_speed = Fixed::from_int(
        def.move_speed
            .saturating_add(def.per_upgrade.move_speed.saturating_mul(steps)),
    );
    let armor = Fixed::from_ratio(
        def.armor
            .saturating_mul(2)
            .saturating_add(def.per_upgrade.armor_halves.saturating_mul(steps)),
        2,
    );
    let mut hp_regen_per_tick = def.hp_regen;
    let mut magic_resist = crate::MagicResist::basis_points(def.magic_resist_pct * 100);
    let mut effects = Vec::new();
    if let Some(aura) = flagbearer_aura {
        effects.push(EffectView {
            id: EffectId::INSPIRED,
            key: 0x8000_0000 | u32::from(EffectId::INSPIRED.0),
            time: Some(CooldownView {
                left: Ticks::new(crate::rules::AURA_LINGER_TICKS),
                total: Ticks::new(crate::rules::AURA_LINGER_TICKS),
            }),
            stacks: aura.broken.then_some(0),
            caster: aura.caster,
            inflictor: None,
            effective_controls: 0,
        });
        if !aura.broken {
            hp_regen_per_tick += Fixed::from_ratio(
                crate::rules::FLAGBEARER_AURA_REGEN,
                100 * i32::from(rate.per_second()),
            );
            if aura.magic_resist_pct != 0 {
                let resist_bp = (aura.magic_resist_pct * crate::rules::NOMINAL_BP / 100)
                    .clamp(crate::rules::MIN_MAGIC_RESIST_BP, crate::rules::NOMINAL_BP);
                magic_resist = magic_resist.both(crate::MagicResist::basis_points(resist_bp));
            }
        }
    }
    let attributes = def.attributes + def.per_upgrade.attributes.over(steps);
    let min_as = Fixed::from_int(crate::rules::MIN_ATTACK_SPEED);
    let max_as = Fixed::from_int(crate::rules::MAX_ATTACK_SPEED);
    let activity = crate::derive_activity(crate::ActivityFacts {
        move_speed,
        base_move_speed: def.move_speed,
        moving,
        hasted: false,
        flies: false,
        move_speed_modifiers: crate::move_speed_activity_modifiers(None, def.kind),
        action_phase: None,
        attack_speed: attack_speed.clamp(min_as, max_as),
        cast_speed_pct: 0,
        cast_time_reduction_pct: 0,
    });
    let template = crate::template_key(def, team).and_then(dotaoss_proto::UnitTemplateId::of_key);
    let abilities = def
        .abilities
        .iter()
        .map(|&ab_id| {
            let mut view = dotaoss_proto::AbilityView {
                id: ab_id,
                level: None,
                max_level: 0,
                aim: dotaoss_proto::Aim::Own,
                passive: false,
                on: false,
                own: None,
            };
            crate::redact_enemy_ability_for_look(&mut view, 0);
            view
        })
        .collect();
    UnitView {
        activity,
        objective_ready: None,
        barriers: Vec::new(),
        id,
        kind: def.kind,
        team,
        pos,
        facing,
        hp: max_hp,
        max_hp,
        mana: max_mana,
        max_mana,
        move_speed,
        attack_damage: (dmg_min + dmg_max) / 2,
        attack_damage_min: dmg_min,
        attack_damage_max: dmg_max,
        hp_regen: per_second(hp_regen_per_tick),
        mana_regen: per_second(def.mana_regen),
        attack_range: Fixed::from_int(def.attack_range),
        attack_time: GameSpan::from_millis(crate::attack_duration(def.attack_time, attack_speed)),
        attack_point: GameSpan::from_millis(crate::attack_duration(def.attack_point, attack_speed)),
        attack_speed,
        armor,
        magic_resist: magic_resist.shown(),
        status_resist: Fixed::ZERO,
        evasion: Fixed::ZERO,
        hit_health: def.hit_count.map(|_| Fixed::from_int(max_hp)),
        collision: Fixed::from_int(def.collision),
        bound: Fixed::from_int(def.bound),
        statuses: Default::default(),
        attributes,
        primary: def.primary,
        hero: None,
        owner: None,
        level: if def.base_level > 1 {
            def.base_level
        } else {
            0
        },
        lit_for: None,
        creep_tier: def.tier,
        neutral_creep: None,
        seen_by: None,
        vision_grant: None,
        gathering: None,
        forced: None,
        action: None,
        town_portal: None,
        abilities,
        items: Vec::new(),
        effects,
        is_illusion: false,
        neutral: None,
        host: None,
        look: 0,
        upgrades: UnitUpgrades::default(),
        template,
        summoned_by: None,
        own: None,
    }
}

/// Shared merge helper that orders visible open-ground Mischief tree disguises by entity ID,
/// resolves each disguise's viewer-local planted-tree ID via `id_for`, skips duplicates and entries
/// past `MAX_PLANTED_TREES`, and keeps `planted` sorted by ID.
pub fn merge_mischief_trees(
    planted: &mut Vec<dotaoss_proto::PlantedTreeView>,
    visible_disguises: &mut [(EntityId, Vec2)],
    mut id_for: impl FnMut(EntityId) -> u32,
) {
    if visible_disguises.is_empty() {
        return;
    }
    if visible_disguises.len() > 1 {
        visible_disguises.sort_unstable_by_key(|(entity, _)| *entity);
    }
    let mut added = false;
    for &(entity, pos) in visible_disguises.iter() {
        let id = id_for(entity);
        if planted.len() >= dotaoss_proto::limits::MAX_PLANTED_TREES
            || planted.iter().any(|tree| tree.pos == pos)
        {
            continue;
        }
        planted.push(dotaoss_proto::PlantedTreeView {
            id,
            pos,
            kind: dotaoss_proto::TreeKind::Ordinary,
        });
        added = true;
    }
    if added {
        planted.sort_unstable_by_key(|tree| tree.id);
    }
}

/// Updates stable viewer-local IDs for open-ground Mischief tree disguises from the viewer's
/// shared `next_planted_id` counter, then merges them into `planted` sorted by ID.
///
/// Unlike real planted trees (which stay remembered in fog until their spot is seen empty again),
/// a disguised hero is a living unit and vanishes from `planted_trees` immediately on losing
/// sight, so re-spotting him after fog assigns a fresh tree ID.
pub fn project_mischief_trees(
    known: &mut BTreeMap<EntityId, u32>,
    next_id: &mut u32,
    planted: &mut Vec<dotaoss_proto::PlantedTreeView>,
    visible_disguises: &mut [(EntityId, Vec2)],
) {
    known.retain(|entity, _| visible_disguises.iter().any(|(id, _)| id == entity));
    merge_mischief_trees(planted, visible_disguises, |entity| {
        *known.entry(entity).or_insert_with(|| {
            let id = *next_id;
            *next_id = id.saturating_add(1);
            id
        })
    });
}

/// Whether a unit-targeted homing spell or item projectile always withholds its flight and
/// landing from the caster's team when the target is in fog, invisible, or hidden by disguise.
///
/// Mirrors the statically fog-hiding arms of `TrackingPayload::hides_fogged_target()`; dynamic
/// secondary, bounce, and ally flights are additionally governed by `ProjectileEnded`'s audience
/// and `ProjectileView::seen_by`.
#[must_use]
pub fn inflictor_hides_fogged_target(inflictor: Inflictor) -> bool {
    match inflictor {
        Inflictor::Ability(ab) => {
            matches!(
                ab,
                AbilityId::DEATH_PULSE
                    | AbilityId::SCREAM_OF_PAIN
                    | AbilityId::ECHO_SLAM
                    | AbilityId::MALEDICT
                    | AbilityId::DEATH_WARD
                    | AbilityId::GRAPPLING_CLAW
                    | AbilityId::ENSNARE
                    | AbilityId::CONCUSSIVE_GRENADE
                    | AbilityId::FIRESNAP_COOKIE
                    | AbilityId::SHURIKEN_TOSS
                    | AbilityId::FIRE_SHIELD
                    | AbilityId::STRONGMAN_TONIC
                    | AbilityId::CONCUSSIVE_SHOT
                    | AbilityId::POISON_TOUCH
                    | AbilityId::BERSERK_POTION
                    | AbilityId::LIQUID_COURAGE
                    | AbilityId::SPARK_WRAITH
            ) || crate::NeutralAbility::of(ab).is_some()
        }
        Inflictor::Item(item) => item == ItemId::HARPOON || crate::is_neutral_item(item),
        Inflictor::MapRule(_) => false,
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
                || player.kit().is_some_and(|kit| carries(&kit.abilities)))
    })
}

#[cfg(test)]
mod wall_clip_tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn wall_part_ids_remain_distinct_beyond_sixteen_visible_segments() {
        let base_id = 42u32;
        let zone = GroundZoneView {
            id: base_id,
            team: Team::Dire,
            host: None,
            inflictor: Inflictor::Ability(AbilityId::MACROPYRE),
            at: Vec2::from_ints(0, 0),
            shape: ZoneShape::Wall {
                end: Vec2::from_ints(64 * 48, 0),
                half_width: 20,
            },
            remaining: Ticks::new(300),
            formation: Ticks::ZERO,
        };
        // Alternating 48-unit visibility bands along 64*48 units yield 33 disjoint visible parts.
        let mut out = Vec::new();
        project_ground_zones_into(
            zone,
            Team::Radiant,
            |p, _| (p.x.to_int().div_euclid(48)) % 2 == 0,
            |_| false,
            &mut out,
        );
        assert!(
            out.len() > 16,
            "expected more than 16 disjoint wall segments, got {}",
            out.len()
        );
        assert_eq!(out[0].id, base_id);
        let ids: BTreeSet<u32> = out.iter().map(|z| z.id).collect();
        assert_eq!(
            ids.len(),
            out.len(),
            "every clipped wall segment must have a unique id: {:?}",
            out.iter().map(|z| z.id).collect::<Vec<_>>()
        );
    }
}
