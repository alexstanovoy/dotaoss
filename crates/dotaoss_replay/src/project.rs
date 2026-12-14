//! Team-perspective Fog-of-War projection for spectator [`WorldView`] snapshots and [`ServerMsg`]
//! streams (e.g. `.drp` replay playback and pretrain dataset projection).
//!
//! Mirrors `dotaoss_server`'s side-projection rules so no enemy private cooldowns, mutes, cast rates,
//! economy, aggro, tethers, talents, fogged forest/pool changes, global entity handles, or fogged
//! units leak across teams.

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use dotaoss_core::disclosure::{
    attack_target, enemy_seat_hero_visible, has_sighted_state, infer_lotuses, knows_unit_event,
    lotus_next_growth, objective_actor, project_planted_trees, redact_fogged_objective,
    sees_rooted_tree, unit_attack_animation_ms, wear_disguise_activity, wear_sheet,
    wearer_only_stun, wearer_statuses, worn_attack_phase,
};
use dotaoss_core::visibility::{
    breaks_disguise, finalize_ground_zones, item_used_visibility, jump_visibility,
    mischief_disguise, mischief_revealed_to, project_ground_zone, redact_item_used, redact_jump,
    team_knows_prognosticate, teleport_visible_to,
};
use dotaoss_proto::{
    AbilityId, AbilityView, Aim, Audience, Body, EffectId, EntityId, EventKind, Fixed, Heard,
    LotusTier, PlantedTreeView, PoolView, ProjectileView, ReplayRecord, SeenBy, ServerMsg,
    SideFacts, SlotId, SlotOrder, Speaker, Team, TeleportView, Tick, Ticks, UnitKind, UnitView,
    Vec2, WorldView,
};

use crate::match_info::MatchGeometry;
use crate::sight::{ExtraSight, GroundDistillerTracker, SightGround, SightViewers};

/// Visibility query abstraction: uses geometric [`SightGround`] (terrain cliffs, `SightBlock`
/// opaque walls and standing trees, Roshan pit, flying vision, `vision_grant`, and `all_vision`)
/// when match static geometry is available, falling back to circular viewer sight otherwise.
enum SightOracle<'a> {
    Geometric {
        ground: &'a SightGround,
        raw: &'a WorldView,
        team: Team,
        extra: &'a [ExtraSight],
        viewers: OnceCell<SightViewers>,
    },
    Prepared {
        ground: &'a SightGround,
        viewers: SightViewers,
    },
    Fallback {
        sources: Vec<(Vec2, Fixed, Option<dotaoss_core::SightCone>)>,
    },
}

impl<'a> SightOracle<'a> {
    fn from_view(
        raw: &'a WorldView,
        team: Team,
        ground: Option<&'a SightGround>,
        extra: &'a [ExtraSight],
    ) -> Self {
        if let Some(ground) = ground {
            return Self::Geometric {
                ground,
                raw,
                team,
                extra,
                viewers: OnceCell::new(),
            };
        }
        Self::Fallback {
            sources: Self::fallback_sources(raw, team, extra),
        }
    }

    fn from_last(
        last: &LastRawSnapshot,
        team: Team,
        ground: Option<&'a SightGround>,
        extra: &[ExtraSight],
    ) -> Self {
        if let (Some(ground), Some(base)) = (ground, &last.unit_viewers) {
            let mut viewers = base.clone();
            if !extra.is_empty() {
                SightGround::<MatchGeometry>::extend_viewers_with_extra(
                    &mut viewers,
                    team,
                    last.all_vision,
                    extra,
                );
            }
            return Self::Prepared { ground, viewers };
        }
        let mut sources = last.fallback_sources.clone();
        if !extra.is_empty() {
            let max_vis = Fixed::from_int(dotaoss_core::MAX_VISION);
            for sight in extra {
                let serves = sight.team == team
                    || (last.all_vision
                        && team != Team::Neutral
                        && matches!(sight.team, Team::Radiant | Team::Dire));
                if serves && sight.radius > 0 {
                    sources.push((sight.at, Fixed::from_int(sight.radius).min(max_vis), None));
                }
            }
        }
        Self::Fallback { sources }
    }

    fn fallback_sources(
        raw: &WorldView,
        team: Team,
        extra: &[ExtraSight],
    ) -> Vec<(Vec2, Fixed, Option<dotaoss_core::SightCone>)> {
        let all_vision = raw.cheats.is_some_and(|c| c.all_vision);
        let max_vis = Fixed::from_int(dotaoss_core::MAX_VISION);
        let mut sources = Vec::new();
        for u in &raw.units {
            let serves = u.team == team
                || (all_vision
                    && team != Team::Neutral
                    && matches!(u.team, Team::Radiant | Team::Dire));
            if serves && let Some(radius) = u.vision_radius.filter(|&radius| radius > Fixed::ZERO) {
                sources.push((
                    u.pos,
                    radius.min(max_vis),
                    dotaoss_core::SightCone::from_unit(u),
                ));
            }
            if let Some((side, rad)) = u.vision_grant {
                let grant_serves = side == team
                    || (all_vision
                        && team != Team::Neutral
                        && matches!(side, Team::Radiant | Team::Dire));
                if grant_serves && rad > Fixed::ZERO {
                    sources.push((u.pos, rad.min(max_vis), None));
                }
            }
        }
        for sight in extra {
            let serves = sight.team == team
                || (all_vision
                    && team != Team::Neutral
                    && matches!(sight.team, Team::Radiant | Team::Dire));
            if serves && sight.radius > 0 {
                sources.push((sight.at, Fixed::from_int(sight.radius).min(max_vis), None));
            }
        }
        sources
    }

    fn sees_point(&self, at: Vec2) -> bool {
        self.sees_circle(at, 0)
    }

    /// Exact action coordinates need terrain sight or a viewer at that point.
    fn sees_action_point(&self, at: Vec2) -> bool {
        match self {
            Self::Geometric { .. } | Self::Prepared { .. } => self.sees_circle(at, 0),
            Self::Fallback { sources } => sources.iter().any(|&(pos, _, _)| pos == at),
        }
    }

    fn sees_circle(&self, center: Vec2, radius: i32) -> bool {
        match self {
            Self::Geometric {
                ground,
                raw,
                team,
                extra,
                viewers,
            } => ground.sees_with_viewers(
                viewers.get_or_init(|| ground.prepare_viewers_with_extra(raw, *team, extra)),
                center,
                radius,
            ),
            Self::Prepared { ground, viewers } => ground.sees_with_viewers(viewers, center, radius),
            Self::Fallback { sources } => sources.iter().any(|&(from, reach, cone)| {
                dotaoss_core::circle_sight_probe(from, reach, center, radius)
                    .is_some_and(|at| dotaoss_core::SightCone::permits(cone, from, at))
            }),
        }
    }

    fn static_trees(&self) -> Option<&[Vec2]> {
        match self {
            Self::Geometric { ground, .. } | Self::Prepared { ground, .. } => {
                Some(ground.geometry().trees())
            }
            Self::Fallback { .. } => None,
        }
    }

    fn schedule(&self) -> Option<dotaoss_core::rules::MatchSchedule> {
        match self {
            Self::Geometric { ground, .. } | Self::Prepared { ground, .. } => {
                Some(ground.geometry().schedule())
            }
            Self::Fallback { .. } => None,
        }
    }
}

fn unit_is_illusion(unit: &UnitView) -> bool {
    unit.is_illusion || dotaoss_core::disclosure::shown_illusion(&unit.effects)
}

fn is_unrevealable_enemy(unit: &UnitView, team: Team, all_vision: bool) -> bool {
    unit.team != team
        && (!unit.has_world_body()
            || (!all_vision
                && unit.effects.iter().any(|e| {
                    matches!(
                        e.id,
                        EffectId::SHADOW_DANCE | EffectId::BLUR_ACTIVE | EffectId::RUNE_DISGUISE
                    )
                })))
}

fn is_mischief_enemy(unit: &UnitView, team: Team, raw: &WorldView) -> bool {
    unit.team != team
        && unit.effects.iter().any(|effect| match effect.id {
            EffectId::WUKONGS_COMMAND_SOLDIER => true,
            EffectId::MISCHIEF_TRANSFORM => !mischief_revealed_to(unit.team, team, |radius| {
                raw.units.iter().any(|enemy| {
                    enemy.team != unit.team
                        && enemy.team != Team::Neutral
                        && enemy.hp > 0
                        && breaks_disguise(
                            enemy.kind,
                            (enemy.kind == UnitKind::Hero && !unit_is_illusion(enemy))
                                || (enemy.kind == UnitKind::CreepHero
                                    && enemy.abilities.iter().any(|ability| {
                                        ability.id == AbilityId::SPIRIT_BEAR_RETURN
                                    })),
                            unit.pos,
                            enemy.pos,
                            radius,
                        )
                })
            }),
            _ => false,
        })
}

fn is_public_enemy_illusion(unit: &UnitView) -> bool {
    unit.effects
        .iter()
        .any(|effect| dotaoss_core::disclosure::public_illusion_effect(effect.id, effect.inflictor))
}

#[derive(Clone, Copy, Debug)]
struct RawUnitMeta {
    team: Team,
    kind: UnitKind,
    pos: Vec2,
    is_illusion: bool,
}

/// Optional stateful memory carried across ticks by [`TeamProjector`].
struct StatefulMemory<'a> {
    enemy_sightings: &'a mut BTreeMap<SlotId, (u8, u32)>,
    known_felled: &'a mut BTreeSet<u32>,
    known_planted: &'a mut Vec<Vec2>,
    known_planted_set: &'a mut BTreeSet<(i32, i32)>,
    known_planted_states: &'a mut BTreeMap<u32, PlantedTreeView>,
    planted_raw_to_local: &'a mut BTreeMap<u32, u32>,
    next_planted_id: &'a mut u32,
    known_pools: &'a mut BTreeMap<EntityId, PoolView>,
    known_effect_caster_teams: &'a mut BTreeMap<(EntityId, EffectId), Team>,
    extra_sights: &'a [ExtraSight],
    prev_clock: Option<(Tick, Ticks)>,
    prev_raw_units: &'a BTreeMap<EntityId, RawUnitMeta>,
    prev_projectiles: &'a [ProjectileView],
    prev_visible_units: &'a BTreeSet<EntityId>,
    prev_disguise_bodies: &'a BTreeSet<EntityId>,
    prev_teleports: &'a [TeleportView],
}

struct ProjectedMeta {
    raw_unit_meta: BTreeMap<EntityId, RawUnitMeta>,
    visible_units: BTreeSet<EntityId>,
    raw_disguise_groups: BTreeMap<SlotId, BTreeSet<EntityId>>,
    raw_mischief_slots: BTreeSet<SlotId>,
    visible_mischief_units: BTreeSet<EntityId>,
    visible_disguise_illusions: BTreeMap<EntityId, Vec<EntityId>>,
    disguise_bodies: BTreeSet<EntityId>,
    disguised_heroes: BTreeSet<EntityId>,
    skipped_level_up_runs: Vec<Vec<core::ops::Range<usize>>>,
}

/// Projects a fogless spectator [`WorldView`] into a strict single-team FoW view for `team`.
///
/// Strips:
/// - units, loot, runes, and projectiles not seen by `team` (`seen_by.by(team) == false`),
///   unrevealable enemies (`SHADOW_DANCE`, `BLUR_ACTIVE`, `RUNE_DISGUISE` Smoke), then clears
///   `seen_by` on every surviving entry;
/// - Monkey King `MISCHIEF_TRANSFORM` hero identity;
/// - enemy ability cooldowns, `learnable`, charges, and charge restore timers;
/// - enemy item & Town Portal cooldowns, `mute_left`, `selling`, `locked`, `disassembly`, and
///   stored `rune`;
/// - enemy `queue`, `ability_layout_epoch`, `active_item`, `cast_rates`, non-neutral `cast`,
///   wrong-side `vision_grant`, and side-private effects (keeping visibly-public enemy
///   publicly identifiable `ILLUSION` tags, while masking disguising illusions with
///   `wear_sheet`);
/// - invisible effect casters (scrubbed to `None` while keeping the effect, matching
///   `dotaoss_server::World::project_effect`) and projectile sources/targets (preserving attack
///   missiles on visible loot);
/// - enemy hero `aggro` target until the hero has begun to swing at it, enemy hero `draw_wait`, all
///   enemy/neutral windup swings, and holds on unseen targets;
/// - enemy player private economy/xp/stash/kit/upgrades/buyback/courier state, fogged/illusion-
///   ambiguous `PlayerView::unit`, and fogged `seen_at`;
/// - opposing `order_delays`, `stock`, `glyphs` cooldown/charges, fogged enemy `talents` and
///   enemy `may_learn*`, opposing `tethers`, opposing `lairs.alive_known_by`, unowned
///   Prognosticate predictions, hidden enemy fountain `teleports`, fogged enemy `ground_zones`,
///   unsighted `planted_trees`/`planted_tree_states`, and unsighted `pools` lotus counts.
///
/// For sequential streams (`.drp` replay playback / pretrain pipelines), prefer [`TeamProjector`],
/// which also uses geometric [`SightGround`] visibility, freezes enemy `PlayerView::level` and
/// forest/pool knowledge in fog, and remaps `EntityId`s into a per-team monotonic namespace.
///
/// A replay records [`SideFacts`] that its fogless snapshots cannot tell (which hero an
/// illusion images, the ability bar the other side is shown); pass the ones of the snapshot's
/// tick as `facts`, or `None` for a snapshot with none, such as one of a converted Dota replay.
#[must_use]
pub fn project_view_for_team(src: &WorldView, team: Team, facts: Option<&SideFacts>) -> WorldView {
    project_view_for_team_with_sight(src, team, None, facts)
}

/// Like [`project_view_for_team`], using geometric [`SightGround`] (cliffs, `SightBlock` fog
/// walls and trees, Roshan pit, flying vision, `all_vision`) to filter sight-dependent state
/// including `felled_trees`, `planted_trees`, `pools`, `ground_zones`, objectives, and events.
#[must_use]
pub fn project_view_for_team_with_sight(
    src: &WorldView,
    team: Team,
    sight: Option<&SightGround>,
    facts: Option<&SideFacts>,
) -> WorldView {
    let (view, _) = project_view_inner(src, team, sight, None, facts);
    view
}

/// The seat whose hero `unit`, an enemy illusion, images. The recording names the imaged hero
/// when it can (`imaged`); the rest is guessed from the owner and the hero type, which a stream
/// without it (one converted from a Dota replay) has to live with.
fn find_disguised_enemy_slot(
    unit: &UnitView,
    players: &[dotaoss_proto::PlayerView],
    team: Team,
    imaged: Option<EntityId>,
) -> Option<SlotId> {
    if unit.kind != UnitKind::Hero {
        return None;
    }
    if let Some(hero) = imaged
        && let Some(seat) = players
            .iter()
            .find(|p| p.unit == Some(hero) && p.team != team && p.team == unit.team)
    {
        return Some(seat.slot);
    }
    let hid = unit.hero?;
    if let Some(owner_slot) = unit.owner
        && let Some(pl) = players.iter().find(|p| p.slot == owner_slot)
        && pl.team != team
        && pl.team == unit.team
        && pl.hero == hid
        && pl.unit != Some(unit.id)
    {
        return Some(pl.slot);
    }
    players
        .iter()
        .find(|p| p.team != team && p.team == unit.team && p.hero == hid && p.unit != Some(unit.id))
        .map(|p| p.slot)
}

#[derive(Default)]
struct UnitVisibility {
    raw_unit_meta: BTreeMap<EntityId, RawUnitMeta>,
    visible_units: BTreeSet<EntityId>,
    real_enemy_slots: BTreeMap<EntityId, SlotId>,
    disguise_bodies: BTreeSet<EntityId>,
    disguised_heroes: BTreeSet<EntityId>,
    disguise_groups: BTreeMap<SlotId, BTreeSet<EntityId>>,
    mischief_slots: BTreeSet<SlotId>,
    seats_with_images: BTreeSet<SlotId>,
    visible_mischief_units: BTreeSet<EntityId>,
    disguising_illusion_slots: BTreeMap<EntityId, SlotId>,
    visible_disguise_illusions: BTreeMap<EntityId, Vec<EntityId>>,
}

fn unit_visibility(raw: &WorldView, team: Team, facts: Option<&SideFacts>) -> UnitVisibility {
    let all_vision = raw.cheats.is_some_and(|c| c.all_vision);
    let images: BTreeMap<EntityId, EntityId> = facts
        .map(|facts| facts.images.iter().copied().collect())
        .unwrap_or_default();
    let mut units = UnitVisibility {
        real_enemy_slots: raw
            .players
            .iter()
            .filter(|pl| pl.team != team)
            .filter_map(|pl| Some((pl.unit?, pl.slot)))
            .collect(),
        ..UnitVisibility::default()
    };
    for u in &raw.units {
        let is_illusion = unit_is_illusion(u);
        units.raw_unit_meta.insert(
            u.id,
            RawUnitMeta {
                team: u.team,
                kind: u.kind,
                pos: u.pos,
                is_illusion,
            },
        );
        let visible =
            u.seen_by.is_none_or(|s| s.by(team)) && !is_unrevealable_enemy(u, team, all_vision);
        if visible {
            units.visible_units.insert(u.id);
        }
        if u.team == team {
            continue;
        }
        let image_slot = is_illusion
            .then(|| find_disguised_enemy_slot(u, &raw.players, team, images.get(&u.id).copied()))
            .flatten();
        if visible && let Some(slot) = image_slot {
            units.seats_with_images.insert(slot);
        }
        // Standing disguises matter even when their bodies are in fog.
        if is_mischief_enemy(u, team, raw) {
            units.disguise_bodies.insert(u.id);
            if visible {
                units.visible_mischief_units.insert(u.id);
            }
            if let Some(&slot) = units.real_enemy_slots.get(&u.id) {
                units.mischief_slots.insert(slot);
                units.disguise_groups.entry(slot).or_default().insert(u.id);
                units.disguised_heroes.insert(u.id);
            }
        } else if !units.real_enemy_slots.contains_key(&u.id)
            && u.effects.iter().any(|e| e.id == EffectId::ILLUSION)
            && !is_public_enemy_illusion(u)
            && let Some(slot) = image_slot
        {
            let group = units.disguise_groups.entry(slot).or_default();
            group.insert(u.id);
            units.disguise_bodies.insert(u.id);
            if visible {
                units.disguising_illusion_slots.insert(u.id, slot);
            }
            if let Some(real_id) = raw.player(slot).and_then(|p| p.unit) {
                group.insert(real_id);
                units.disguise_bodies.insert(real_id);
                units.disguised_heroes.insert(real_id);
                if visible {
                    units
                        .visible_disguise_illusions
                        .entry(real_id)
                        .or_default()
                        .push(u.id);
                }
            }
        }
    }
    units
}

/// The abilities of a bar the recording says the other side is told, in place of the bar the
/// snapshot shows the unit's own side. What the bar shares with the snapshot's keeps its row.
fn tell_enemy_bars(units: &mut [UnitView], team: Team, enemy_bars: &[(EntityId, Vec<AbilityId>)]) {
    let bars: BTreeMap<_, _> = enemy_bars
        .iter()
        .map(|(unit, bar)| (*unit, bar.as_slice()))
        .collect();
    for unit in units.iter_mut().filter(|unit| unit.team != team) {
        let Some(bar) = bars.get(&unit.id) else {
            continue;
        };
        let own = std::mem::take(&mut unit.abilities);
        unit.abilities = bar
            .iter()
            .map(|&id| {
                own.iter()
                    .find(|ability| ability.id == id)
                    .copied()
                    .unwrap_or_else(|| ability_in_bar(id))
            })
            .collect();
    }
}

/// An ability the snapshot does not show its side, as its row is before it is redacted for the
/// other.
fn ability_in_bar(id: AbilityId) -> AbilityView {
    AbilityView {
        alternate_action: None,
        enabled: None,
        visible: true,
        id,
        level: None,
        max_level: dotaoss_core::ability_def(id).map_or(0, |def| def.max_level),
        cooldown_left: 0,
        mana_cost: None,
        range: None,
        aim: Aim::Own,
        passive: false,
        on: false,
        learnable: None,
        charges: 0,
        charge_restore_left: 0,
        courier_role: dotaoss_core::ability_def(id).and_then(|def| def.courier_role),
    }
}

fn project_view_inner(
    src: &WorldView,
    team: Team,
    sight: Option<&SightGround>,
    mut state: Option<StatefulMemory<'_>>,
    facts: Option<&SideFacts>,
) -> (WorldView, ProjectedMeta) {
    let extra_sights = state.as_ref().map_or(&[][..], |mem| mem.extra_sights);
    let oracle = SightOracle::from_view(src, team, sight, extra_sights);
    let UnitVisibility {
        raw_unit_meta,
        visible_units,
        real_enemy_slots,
        disguise_bodies,
        disguised_heroes,
        disguise_groups: raw_disguise_groups,
        mischief_slots: raw_mischief_slots,
        seats_with_images,
        visible_mischief_units,
        disguising_illusion_slots,
        visible_disguise_illusions,
    } = unit_visibility(src, team, facts);
    let units: Vec<UnitView> = src
        .units
        .iter()
        .filter(|u| visible_units.contains(&u.id))
        .cloned()
        .collect();
    let projectiles: Vec<ProjectileView> = src
        .projectiles
        .iter()
        .filter(|p| p.seen_by.is_none_or(|s| s.by(team)))
        .cloned()
        .collect();
    let loot: Vec<_> = src
        .loot
        .iter()
        .filter(|l| l.seen_by.is_none_or(|s| s.by(team)))
        .copied()
        .collect();
    let runes: Vec<_> = src
        .runes
        .iter()
        .filter(|r| r.seen_by.is_none_or(|s| s.by(team)))
        .copied()
        .collect();
    let mut v = WorldView {
        tick: src.tick,
        viewer: Some(team),
        units,
        projectiles,
        players: src.players.clone(),
        felled_trees: if state.is_some() {
            Vec::new()
        } else {
            src.felled_trees.clone()
        },
        planted_trees: if state.is_some() {
            Vec::new()
        } else {
            src.planted_trees.clone()
        },
        loot,
        aggro: src.aggro.clone(),
        order_delays: src.order_delays.clone(),
        skipped_ticks: src.skipped_ticks.clone(),
        stock: src
            .stock
            .iter()
            .filter(|s| s.team == team)
            .copied()
            .collect(),
        talents: src.talents.clone(),
        teleports: src.teleports.clone(),
        glyphs: src.glyphs.clone(),
        clock: src.clock,
        runes,
        pools: src.pools.clone(),
        lairs: src.lairs.clone(),
        tethers: src
            .tethers
            .iter()
            .filter(|t| t.viewer == team)
            .cloned()
            .collect(),
        cheats: src.cheats,
        predicted_power_rune: src.predicted_power_rune,
        relocate_warnings: src.relocate_warnings.clone(),
        ground_zones: src.ground_zones.clone(),
        pause: src.pause,
        planted_tree_states: if state.is_some() {
            Vec::new()
        } else {
            src.planted_tree_states.clone()
        },
        time_of_day_override: src.time_of_day_override,
    };
    for u in v.units.iter_mut().filter(|u| u.team != team) {
        // Consume on the bearer identifies a controlled creep, unlike a hero host.
        if u.effects
            .iter()
            .any(|effect| effect.id == EffectId::INFEST_EFFECT)
            && u.abilities
                .iter()
                .any(|ability| ability.id == AbilityId::CONSUME)
        {
            u.owner = None;
            u.abilities
                .retain(|ability| !matches!(ability.id, AbilityId::CONSUME | AbilityId::EMPTY));
        }
    }
    if let Some(facts) = facts {
        tell_enemy_bars(&mut v.units, team, &facts.enemy_bars);
    }

    let has_prognosticate = team_knows_prognosticate(src, team);
    let mut visible_real_enemy_sheets: BTreeMap<SlotId, UnitView> = BTreeMap::new();
    let mut visible_enemy_unit_level: BTreeMap<SlotId, u8> = BTreeMap::new();
    for u in &v.units {
        if u.team == team {
            continue;
        }
        if let Some(&slot) = real_enemy_slots.get(&u.id) {
            if !visible_mischief_units.contains(&u.id) {
                visible_real_enemy_sheets.insert(slot, u.clone());
                visible_enemy_unit_level.insert(slot, u.level);
            }
        } else if let Some(&slot) = disguising_illusion_slots.get(&u.id) {
            visible_enemy_unit_level.entry(slot).or_insert(u.level);
        }
    }

    // Maintain caster-team memory for effects whose caster later dies (preventing dangling IDs
    // while keeping CasterSide marks like Homing Missile / Track visible to the caster's team).
    if let Some(mem) = state.as_mut() {
        let mut active_keys: BTreeSet<(EntityId, EffectId)> = BTreeSet::new();
        for u in &src.units {
            for effect in &u.effects {
                let key = (u.id, effect.id);
                active_keys.insert(key);
                if let Some(caster) = effect.caster
                    && let Some(caster_team) = raw_unit_meta
                        .get(&caster)
                        .map(|meta| meta.team)
                        .or_else(|| mem.prev_raw_units.get(&caster).map(|meta| meta.team))
                        .or_else(|| {
                            src.players
                                .iter()
                                .find(|pl| pl.unit == Some(caster))
                                .map(|pl| pl.team)
                        })
                {
                    mem.known_effect_caster_teams.insert(key, caster_team);
                }
            }
        }
        mem.known_effect_caster_teams
            .retain(|key, _| active_keys.contains(key));
    }

    for u in &mut v.units {
        if visible_mischief_units.contains(&u.id) {
            *u = mischief_disguise(u.id, u.pos, u.facing, u.team);
            continue;
        }
        // Use the visible hero's sheet before redacting private fields. In fog, keep the
        // illusion's spawn sheet and mask its controller to the mimicked hero's slot.
        if let Some(&slot) = disguising_illusion_slots.get(&u.id) {
            if let Some(real_sheet) = visible_real_enemy_sheets.get(&slot) {
                if let (Some((actual_point, _)), Some((shown_point, shown_backswing))) = (
                    unit_attack_animation_ms(u),
                    unit_attack_animation_ms(real_sheet),
                ) {
                    u.action_phase = worn_attack_phase(
                        u.action_phase,
                        dotaoss_core::exact_attack_speed(u),
                        actual_point,
                        dotaoss_core::exact_attack_speed(real_sheet),
                        shown_point,
                        shown_backswing,
                    );
                }
                let hero_activity = real_sheet.activity;
                let hero_move_speed = real_sheet.move_speed;
                let hero_base_ms = real_sheet
                    .hero
                    .and_then(dotaoss_core::hero_def)
                    .map_or(0, |def| def.unit.move_speed);
                let hero_attack_speed = dotaoss_core::exact_attack_speed(real_sheet);
                wear_sheet(u, real_sheet.clone());
                u.activity = wear_disguise_activity(
                    hero_activity,
                    hero_move_speed,
                    hero_base_ms,
                    hero_attack_speed,
                    u.action_phase.map(|phase| phase.phase),
                );
            } else {
                u.owner = Some(slot);
            }
        }
        u.seen_by = None;
        if u.team != team
            || u.control_host
                .is_some_and(|host| !visible_units.contains(&host))
        {
            u.control_host = None;
        }
        u.vision_grant = u.vision_grant.filter(|(side, _)| *side == team);
        let is_illusion = unit_is_illusion(u);
        let public_illusion = is_public_enemy_illusion(u);
        let wearer_only = u.effects.iter().any(|effect| wearer_only_stun(effect.id));
        u.statuses.bits = wearer_statuses(u.statuses.bits, u.team == team, wearer_only);
        let unit_id = u.id;
        let unit_team = u.team;
        let known_caster_teams = state.as_ref().map(|mem| &*mem.known_effect_caster_teams);
        let prev_raw_units = state.as_ref().map(|mem| mem.prev_raw_units);
        u.effects.retain(|effect| {
            if wearer_only_stun(effect.id) {
                return false;
            }
            dotaoss_core::effect_def(effect.id).is_none_or(|def| {
                def.audience.includes(team, Some(unit_team), || {
                    effect
                        .caster
                        .and_then(|caster| {
                            raw_unit_meta
                                .get(&caster)
                                .map(|meta| meta.team)
                                .or_else(|| {
                                    prev_raw_units
                                        .and_then(|prev| prev.get(&caster).map(|meta| meta.team))
                                })
                                .or_else(|| {
                                    src.players
                                        .iter()
                                        .find(|pl| pl.unit == Some(caster))
                                        .map(|pl| pl.team)
                                })
                        })
                        .or_else(|| {
                            known_caster_teams
                                .and_then(|map| map.get(&(unit_id, effect.id)).copied())
                        })
                        .or_else(|| {
                            (effect.caster.is_none()
                                && def.audience == dotaoss_core::EffectAudience::CasterSide
                                && def.harmful
                                && matches!(unit_team, Team::Radiant | Team::Dire))
                            .then(|| unit_team.enemy())
                        })
                }) || (effect.id == EffectId::ILLUSION && public_illusion)
            })
        });
        u.is_illusion = dotaoss_core::disclosure::shown_illusion(&u.effects);
        if u.team != team && is_illusion {
            dotaoss_core::disclosure::redact_illusion_timer(&mut u.effects);
        }
        for e in &mut u.effects {
            if let Some(c) = e.caster {
                let keep = visible_units.contains(&c)
                    && (e.id != EffectId::NAGA_EELSKIN
                        || raw_unit_meta.get(&c).is_some_and(|meta| meta.team == team));
                if !keep {
                    e.caster = None;
                }
            }
        }
        if u.team != team {
            u.deny = None;
            u.queue.clear();
            u.vision_radius = None;
            u.true_sight_radius = None;
            u.controllable_by = None;
            if let Some(neutral) = &mut u.neutral {
                dotaoss_core::redact_neutral_runtime(neutral);
            }
            u.ability_layout_epoch = 0;
            u.active_item = None;
            u.cast_rates = None;
            if u.team != Team::Neutral {
                u.cast = None;
            }
            for ab in &mut u.abilities {
                dotaoss_core::redact_enemy_ability(ab);
                ab.visible = dotaoss_core::ability_visible(ab.id, false, |effect| {
                    u.effects.iter().any(|held| held.id == effect)
                });
            }
            for it in u.items.iter_mut().flatten().chain(&mut u.town_portal) {
                it.cooldown_left = 0;
                it.mute_left = 0;
                it.selling = None;
                it.locked = None;
                it.disassembly = None;
                it.alternate_action = None;
                it.sell_price = None;
                it.aim = dotaoss_core::item_def(it.id).and_then(|def| def.aim);
                if let Some(rune) = &mut it.rune {
                    rune.ticks_left = None;
                }
                it.mana_cost = dotaoss_core::item_def(it.id).map_or(0, |def| def.mana_cost);
            }
            if has_sighted_state(u) && !oracle.sees_point(u.pos) {
                redact_fogged_objective(u, team);
            }
        } else if let Some(dotaoss_proto::DenyEligibility::Only(issuers)) = &mut u.deny {
            issuers.retain(|id| visible_units.contains(id));
            if issuers.is_empty() {
                u.deny = None;
            }
        }
        // A barrier is told with the effect that shows it, and one no effect shows to its own
        // side alone.
        if !u.barriers.is_empty() {
            let own_side = u.team == team;
            u.barriers.retain(|barrier| match barrier.effect {
                Some(effect) => u.effects.iter().any(|held| held.id == effect),
                None => own_side,
            });
        }
    }

    for l in &mut v.loot {
        l.seen_by = None;
    }

    for r in &mut v.runes {
        r.seen_by = None;
    }
    let visible_objects: BTreeSet<_> = v
        .loot
        .iter()
        .map(|item| item.id)
        .chain(v.runes.iter().map(|rune| rune.id))
        .collect();

    for p in &mut v.projectiles {
        p.seen_by = None;
        if let Some(s) = p.source
            && !visible_units.contains(&s)
        {
            p.source = None;
        }
        if let Some(t) = p.target
            && !visible_units.contains(&t)
            && !(p.inflictor.is_none() && visible_objects.contains(&t))
        {
            p.target = None;
        }
    }

    v.aggro.retain_mut(|entry| {
        let Some(user) = raw_unit_meta.get(&entry.unit).filter(|_| {
            visible_units.contains(&entry.unit) && !visible_mischief_units.contains(&entry.unit)
        }) else {
            return false;
        };
        let (u_team, u_kind) = (user.team, user.kind);
        let own = u_team == team;
        let raw_target = entry.target;
        if raw_target.is_some_and(|t| !visible_units.contains(&t)) {
            entry.chasing = false;
        }
        if !own {
            entry.swing = None;
        }
        if !own && u_kind == UnitKind::Hero {
            // Dota's `GetAttackTarget` names an enemy hero's target from its first swing, not while it walks up.
            if !entry.engaged {
                entry.target = None;
            }
            entry.draw_wait = None;
        }
        if entry
            .target
            .is_some_and(|t| !visible_units.contains(&t) && !visible_objects.contains(&t))
        {
            entry.target = None;
        }
        if entry.target.is_none() {
            entry.held_for = None;
            entry.engaged = false;
        }
        if entry.swing.is_some_and(|s| {
            !visible_units.contains(&s.target) && !visible_objects.contains(&s.target)
        }) {
            entry.swing = None;
        }
        let quiet = entry.target.is_none()
            && entry.swing.is_none()
            && !entry.aggressive
            && !entry.chasing
            && entry.draw_wait.is_none_or(|w| w == 0)
            && !entry.returning;
        !quiet
    });

    // Forest (`felled_trees`, `planted_trees`, `planted_tree_states`) and Lotus `pools` FoW.
    if let Some(mem) = state.as_mut() {
        if let Some(trees) = oracle.static_trees() {
            let raw_felled: BTreeSet<u32> = src.felled_trees.iter().copied().collect();
            for &ti in &raw_felled {
                if !mem.known_felled.contains(&ti)
                    && trees.get(ti as usize).is_some_and(|&pos| {
                        sees_rooted_tree(pos, |cell| {
                            oracle.sees_point(dotaoss_core::CellGrid::cell_center(cell))
                        })
                    })
                {
                    mem.known_felled.insert(ti);
                }
            }
            mem.known_felled.retain(|&ti| {
                raw_felled.contains(&ti)
                    || !trees.get(ti as usize).is_some_and(|&pos| {
                        sees_rooted_tree(pos, |cell| {
                            oracle.sees_point(dotaoss_core::CellGrid::cell_center(cell))
                        })
                    })
            });
        }
        v.felled_trees = mem.known_felled.iter().copied().collect();
        project_planted_trees(
            mem.known_planted,
            mem.known_planted_set,
            &src.planted_trees,
            |p| oracle.sees_point(p),
        );
        v.planted_trees = mem.known_planted.clone();

        let raw_state_ids: BTreeSet<u32> = src.planted_tree_states.iter().map(|s| s.id).collect();
        for st in &src.planted_tree_states {
            if oracle.sees_point(st.pos) {
                let local_id = *mem.planted_raw_to_local.entry(st.id).or_insert_with(|| {
                    let id = *mem.next_planted_id;
                    *mem.next_planted_id = id
                        .checked_add(1)
                        .expect("viewer planted tree IDs exhausted");
                    id
                });
                let mut local_st = *st;
                local_st.id = local_id;
                mem.known_planted_states.insert(st.id, local_st);
            }
        }
        mem.known_planted_states
            .retain(|id, st| raw_state_ids.contains(id) || !oracle.sees_point(st.pos));
        mem.planted_raw_to_local
            .retain(|id, _| mem.known_planted_states.contains_key(id));
        v.planted_tree_states = mem.known_planted_states.values().copied().collect();
        v.planted_tree_states.sort_unstable_by_key(|st| st.id);
    } else {
        let trees = oracle.static_trees();
        v.felled_trees.retain(|&ti| {
            trees
                .and_then(|positions| positions.get(ti as usize))
                .is_some_and(|&pos| {
                    sees_rooted_tree(pos, |cell| {
                        oracle.sees_point(dotaoss_core::CellGrid::cell_center(cell))
                    })
                })
        });
        v.planted_trees.retain(|&p| oracle.sees_point(p));
        v.planted_tree_states.retain(|st| oracle.sees_point(st.pos));
        for (idx, st) in v.planted_tree_states.iter_mut().enumerate() {
            st.id = idx as u32;
        }
    }
    let schedule = oracle.schedule();
    let clock = src.game_tick();
    let shift = src.clock.map_or(0, |shift| shift.game);
    let before = state.as_ref().and_then(|mem| mem.prev_clock).map_or_else(
        || {
            if shift == 0 {
                0
            } else {
                clock.saturating_sub(1)
            }
        },
        |(previous, old_shift)| {
            if old_shift == Ticks::new(shift) {
                previous.index()
            } else {
                clock.saturating_sub(1)
            }
        },
    );
    for pool in &mut v.pools {
        let sees_pool = raw_unit_meta
            .get(&pool.id)
            .is_some_and(|unit| oracle.sees_point(unit.pos));
        if !sees_pool {
            let last = state.as_ref().and_then(|mem| mem.known_pools.get(&pool.id));
            let held = last.map_or(0, |pool| pool.lotuses);
            let tier = last.map_or(LotusTier::Healing, |pool| pool.tier);
            pool.lotuses = schedule.map_or(held, |schedule| {
                infer_lotuses(held, tier, before, clock, schedule)
            });
            pool.next_in =
                schedule.and_then(|schedule| lotus_next_growth(pool.lotuses, clock, schedule));
        }
        if let Some(mem) = state.as_mut() {
            mem.known_pools.insert(pool.id, *pool);
        }
    }

    let mut team_slots: BTreeSet<SlotId> = BTreeSet::new();
    for pl in &mut v.players {
        if pl.team == team {
            team_slots.insert(pl.slot);
        } else {
            let is_mischief = raw_mischief_slots.contains(&pl.slot);
            let real_visible =
                !is_mischief && pl.unit.is_some_and(|uid| visible_units.contains(&uid));
            if !enemy_seat_hero_visible(real_visible, seats_with_images.contains(&pl.slot)) {
                pl.unit = None;
            }
            let last_seen = state
                .as_ref()
                .and_then(|mem| mem.enemy_sightings.get(&pl.slot))
                .copied();
            pl.level = last_seen.map_or(1, |(level, _)| level);
            pl.seen_at = last_seen.map(|(_, tick)| tick);
            if let Some(&observed) = visible_enemy_unit_level.get(&pl.slot) {
                // An illusion's spawn level can predate the last sighting of its hero.
                pl.level = if real_visible {
                    observed.max(1)
                } else {
                    pl.level.max(observed)
                };
                pl.seen_at = Some(src.tick);
                if let Some(mem) = state.as_mut() {
                    mem.enemy_sightings.insert(pl.slot, (pl.level, src.tick));
                }
            }
            pl.xp = 0;
            pl.creep_score = None;
            pl.gold = None;
            pl.reliable_gold = None;
            pl.death_cost = None;
            pl.death_time = None;
            pl.backpack = None;
            pl.buyback = None;
            pl.stash = None;
            pl.kit = None;
            pl.upgrades = None;
            pl.scepter_active = None;
            pl.current_net_worth = None;
            pl.courier_bag = None;
            pl.courier_respawn_left = None;
        }
    }

    v.order_delays.retain(|d| team_slots.contains(&d.slot));

    for g in &mut v.glyphs {
        if g.team != team {
            g.ready_after = None;
            g.charges = None;
        }
    }

    v.talents.retain(|t| team_slots.contains(&t.slot));

    if !has_prognosticate {
        v.predicted_power_rune = None;
    }
    for l in &mut v.lairs {
        match team {
            Team::Radiant => l.alive_known_by.dire = false,
            Team::Dire => l.alive_known_by.radiant = false,
            Team::Neutral | Team::Demo => l.alive_known_by = SeenBy::default(),
        }
        if !has_prognosticate {
            l.predicted_respawn_at = None;
        }
    }

    v.teleports.retain(|tp| {
        teleport_visible_to(team, tp.team, || {
            visible_units.contains(&tp.building) && oracle.sees_action_point(tp.destination)
        })
    });

    v.ground_zones.retain_mut(|zone| {
        project_ground_zone(zone, team, |at, radius| oracle.sees_circle(at, radius))
    });
    finalize_ground_zones(Some(team), &mut v.ground_zones);

    let scoreboard_units: BTreeSet<EntityId> = src.players.iter().filter_map(|p| p.unit).collect();

    let mut skipped_level_up_runs = Vec::with_capacity(v.skipped_ticks.len());
    if !v.skipped_ticks.is_empty() {
        let ev_ctx = EventProjectionCtx {
            team,
            team_slots: &team_slots,
            teleports: &src.teleports,
            prev_teleports: state.as_ref().map_or(&[], |m| m.prev_teleports),
            visible_units: &visible_units,
            visible_objects: &visible_objects,
            prev_visible_units: state.as_ref().map(|m| m.prev_visible_units),
            prev_disguise_bodies: state.as_ref().map(|m| m.prev_disguise_bodies),
            raw_unit_meta: &raw_unit_meta,
            prev_raw_units: state.as_ref().map(|m| m.prev_raw_units),
            projectiles: &src.projectiles,
            prev_projectiles: state.as_ref().map_or(&[], |m| m.prev_projectiles),
            scoreboard_units: &scoreboard_units,
            disguise_bodies: &disguise_bodies,
            disguised_heroes: &disguised_heroes,
            visible_mischief_units: &visible_mischief_units,
            visible_disguise_illusions: &visible_disguise_illusions,
            oracle: &oracle,
        };
        for skipped in &mut v.skipped_ticks {
            let (projected, runs) = project_events_inner(&skipped.events, &ev_ctx);
            skipped.events = projected;
            skipped_level_up_runs.push(runs);
        }
    }

    (
        v,
        ProjectedMeta {
            raw_unit_meta,
            visible_units,
            raw_disguise_groups,
            raw_mischief_slots,
            visible_mischief_units,
            visible_disguise_illusions,
            disguise_bodies,
            disguised_heroes,
            skipped_level_up_runs,
        },
    )
}

struct EventProjectionCtx<'a> {
    team: Team,
    team_slots: &'a BTreeSet<SlotId>,
    teleports: &'a [TeleportView],
    prev_teleports: &'a [TeleportView],
    visible_units: &'a BTreeSet<EntityId>,
    visible_objects: &'a BTreeSet<EntityId>,
    prev_visible_units: Option<&'a BTreeSet<EntityId>>,
    prev_disguise_bodies: Option<&'a BTreeSet<EntityId>>,
    raw_unit_meta: &'a BTreeMap<EntityId, RawUnitMeta>,
    prev_raw_units: Option<&'a BTreeMap<EntityId, RawUnitMeta>>,
    projectiles: &'a [ProjectileView],
    prev_projectiles: &'a [ProjectileView],
    scoreboard_units: &'a BTreeSet<EntityId>,
    disguise_bodies: &'a BTreeSet<EntityId>,
    disguised_heroes: &'a BTreeSet<EntityId>,
    visible_mischief_units: &'a BTreeSet<EntityId>,
    visible_disguise_illusions: &'a BTreeMap<EntityId, Vec<EntityId>>,
    oracle: &'a SightOracle<'a>,
}

impl EventProjectionCtx<'_> {
    fn sees_point(&self, at: Vec2) -> bool {
        self.oracle.sees_point(at)
    }

    fn is_own_unit(&self, id: EntityId) -> bool {
        self.raw_meta(id).is_some_and(|meta| meta.team == self.team)
    }

    fn raw_meta(&self, id: EntityId) -> Option<RawUnitMeta> {
        self.raw_unit_meta
            .get(&id)
            .copied()
            .or_else(|| self.prev_raw_units.and_then(|m| m.get(&id).copied()))
    }

    fn was_visible(&self, id: EntityId) -> bool {
        self.visible_units.contains(&id)
            || (!self.raw_unit_meta.contains_key(&id)
                && self
                    .prev_visible_units
                    .is_some_and(|prev| prev.contains(&id)))
    }

    fn knows_unit_event(&self, id: EntityId) -> bool {
        knows_unit_event(
            self.team,
            self.raw_meta(id).map(|meta| meta.team),
            self.identifies(id),
        )
    }

    fn sees_unit_pos(&self, id: EntityId) -> bool {
        self.raw_meta(id)
            .is_some_and(|meta| self.sees_point(meta.pos))
    }

    fn identifies(&self, id: EntityId) -> bool {
        self.visible_units.contains(&id) && !self.disguise_bodies.contains(&id)
    }
}

fn sort_level_up_runs(events: &mut [EventKind], runs: &[core::ops::Range<usize>]) {
    for run in runs {
        if let Some(slice) = events.get_mut(run.clone()) {
            slice.sort_unstable_by_key(|ev| match *ev {
                EventKind::LevelUp { unit, .. } => unit,
                _ => EntityId {
                    idx: u32::MAX,
                    generation: u32::MAX,
                },
            });
        }
    }
}

fn project_events_inner(
    events: &[EventKind],
    ctx: &EventProjectionCtx<'_>,
) -> (Vec<EventKind>, Vec<core::ops::Range<usize>>) {
    let mut out = Vec::with_capacity(events.len());
    let mut level_up_runs = Vec::new();
    for ev in events {
        let mut ev = ev.clone();
        let mut extra_level_ups: Option<(u8, &[EntityId])> = None;
        let keep = match &mut ev {
            EventKind::Scan { team, .. } => *team == ctx.team,
            EventKind::ItemBought { slot, .. } => ctx.team_slots.contains(slot),
            EventKind::NeutralCrafting(view) => ctx.team_slots.contains(&view.slot),
            EventKind::Died {
                unit,
                killer,
                bounty,
                bounty_gross,
                assists,
                awards,
                credited_hero,
                ..
            } => {
                if let Some(list) = awards {
                    list.retain(|award| award.team == ctx.team);
                    if list.is_empty() {
                        *awards = None;
                    }
                }
                let raw = ctx.raw_meta(*unit);
                let is_seated_hero = ctx.scoreboard_units.contains(unit);
                let kind = raw
                    .map(|m| m.kind)
                    .or(is_seated_hero.then_some(UnitKind::Hero));
                let announced =
                    kind.and_then(|kind| dotaoss_core::announced_fall(kind, is_seated_hero));
                let killed_by_own = killer.is_some_and(|k| ctx.is_own_unit(k));
                if announced.is_none()
                    && !ctx.is_own_unit(*unit)
                    && !ctx.was_visible(*unit)
                    && awards.is_none()
                    && !killed_by_own
                {
                    false
                } else {
                    let hide_dealer = killer.is_some_and(|k| {
                        let public_credit = announced.is_some_and(|def| def.killer_announced)
                            && (ctx.scoreboard_units.contains(&k)
                                || ctx.raw_meta(k).is_some_and(|meta| {
                                    meta.kind == UnitKind::Hero && !meta.is_illusion
                                }));
                        !public_credit && !ctx.was_visible(k) && !killed_by_own
                    });
                    if hide_dealer {
                        *killer = None;
                        *assists = 0;
                    } else if killer.is_some_and(|k| ctx.disguise_bodies.contains(&k)) {
                        *killer = None;
                    }
                    if credited_hero
                        .as_deref()
                        .is_some_and(|h| ctx.disguised_heroes.contains(h))
                    {
                        *credited_hero = None;
                    }
                    if !is_seated_hero && !killed_by_own && awards.is_none() {
                        *bounty = None;
                        *bounty_gross = None;
                        *assists = 0;
                        if killer.is_none() {
                            *credited_hero = None;
                        }
                    }
                    true
                }
            }
            EventKind::ProjectileLaunched { .. }
            | EventKind::ProjectileEnded { .. }
            | EventKind::UnitSpawned { .. }
            | EventKind::UnitRespawned { .. }
            | EventKind::UnitDeathPose { .. } => {
                dotaoss_core::visibility::project_scene_event(&mut ev, ctx.team)
            }
            EventKind::AbilityCast {
                caster, audience, ..
            } => {
                let delivered = audience.is_some()
                    || (ctx.visible_units.contains(caster)
                        && !ctx.visible_mischief_units.contains(caster));
                delivered && dotaoss_core::visibility::project_scene_event(&mut ev, ctx.team)
            }
            EventKind::LevelUp { unit, level } => {
                if !ctx.visible_units.contains(unit) || ctx.visible_mischief_units.contains(unit) {
                    false
                } else {
                    if let Some(ills) = ctx.visible_disguise_illusions.get(unit)
                        && !ills.is_empty()
                    {
                        extra_level_ups = Some((*level, ills.as_slice()));
                    }
                    true
                }
            }
            EventKind::RuneActivated { unit, .. } => {
                ctx.visible_units.contains(unit) && !ctx.visible_mischief_units.contains(unit)
            }
            EventKind::RuneBottled { unit, .. } => ctx.is_own_unit(*unit),
            EventKind::Damaged {
                source,
                target,
                inflictor,
                ..
            }
            | EventKind::Healed {
                source,
                target,
                inflictor,
                ..
            } => {
                if !ctx.knows_unit_event(*target) {
                    false
                } else {
                    let dead_seated_hero = |s: EntityId| {
                        !ctx.raw_unit_meta.contains_key(&s) && ctx.scoreboard_units.contains(&s)
                    };
                    if source.is_some_and(|s| {
                        !dead_seated_hero(s)
                            && (!ctx.visible_units.contains(&s) || ctx.disguise_bodies.contains(&s))
                    }) {
                        let hide_inflictor = source.is_some_and(|s| {
                            !dead_seated_hero(s)
                                && (!ctx.visible_units.contains(&s)
                                    || ctx.visible_mischief_units.contains(&s))
                        });
                        *source = None;
                        if hide_inflictor {
                            *inflictor = None;
                        }
                    }
                    true
                }
            }
            EventKind::Missed { source, target } => {
                if !ctx.knows_unit_event(*target) {
                    false
                } else {
                    let dead_seated_hero = |s: EntityId| {
                        !ctx.raw_unit_meta.contains_key(&s) && ctx.scoreboard_units.contains(&s)
                    };
                    if source.is_some_and(|s| {
                        !dead_seated_hero(s)
                            && (!ctx.visible_units.contains(&s) || ctx.disguise_bodies.contains(&s))
                    }) {
                        *source = None;
                    }
                    true
                }
            }
            EventKind::AttackLaunched { attacker, target } => {
                if !ctx.visible_units.contains(attacker) {
                    false
                } else {
                    attack_target(target, |id| {
                        ctx.visible_units.contains(&id) || ctx.visible_objects.contains(&id)
                    });
                    true
                }
            }
            EventKind::ItemProc {
                carrier, target, ..
            } => {
                let sees = |id: EntityId| {
                    ctx.is_own_unit(id)
                        || (ctx.was_visible(id)
                            && !ctx.disguise_bodies.contains(&id)
                            && !ctx.prev_disguise_bodies.is_some_and(|hidden| {
                                !ctx.raw_unit_meta.contains_key(&id) && hidden.contains(&id)
                            }))
                };
                let show_carrier = carrier.is_some_and(sees);
                let show_target = target.is_some_and(sees);
                dotaoss_core::visibility::redact_item_proc(
                    carrier,
                    target,
                    show_carrier,
                    show_target,
                )
            }
            EventKind::ItemUsed {
                caster,
                item,
                at,
                target,
            } => {
                let visibility = item_used_visibility(
                    *item,
                    caster.is_some_and(|id| ctx.is_own_unit(id)),
                    caster.is_some_and(|id| {
                        ctx.prev_visible_units
                            .is_some_and(|seen| seen.contains(&id))
                            && !ctx
                                .prev_disguise_bodies
                                .is_some_and(|hidden| hidden.contains(&id))
                    }),
                    caster.is_some_and(|id| ctx.identifies(id)),
                    at.map_or(target.is_none(), |point| {
                        ctx.oracle.sees_action_point(point)
                    }),
                    target.map(|id| ctx.identifies(id)),
                );
                redact_item_used(
                    caster,
                    at,
                    target,
                    visibility.caster,
                    visibility.destination,
                    visibility.target,
                );
                visibility.deliver
            }
            EventKind::Landed {
                caster,
                at,
                missile,
                ..
            } => {
                let flights = || ctx.projectiles.iter().chain(ctx.prev_projectiles);
                let visible_target = missile.is_some_and(|id| {
                    flights()
                        .find(|p| p.id == id)
                        .and_then(|p| p.target)
                        .is_some_and(|target| {
                            ctx.identifies(target)
                                && ctx.raw_unit_meta.get(&target).is_some_and(|u| u.pos == *at)
                        })
                });
                let own_cast = caster.is_some_and(|id| ctx.is_own_unit(id));
                if !own_cast && !visible_target && !ctx.sees_point(*at) {
                    false
                } else {
                    if !own_cast && caster.is_some_and(|id| !ctx.identifies(id)) {
                        *caster = None;
                    }
                    if missile.is_some_and(|id| {
                        !flights()
                            .any(|p| p.id == id && p.seen_by.is_none_or(|seen| seen.by(ctx.team)))
                    }) {
                        *missile = None;
                    }
                    true
                }
            }
            EventKind::TreeFelled { at, by } => {
                if !ctx.sees_point(*at) {
                    false
                } else {
                    if by.is_some_and(|b| {
                        !ctx.visible_units.contains(&b) || ctx.disguise_bodies.contains(&b)
                    }) {
                        *by = None;
                    }
                    true
                }
            }
            EventKind::TreeGrew { at } | EventKind::RuneSpawned { at, .. } => ctx.sees_point(*at),
            EventKind::RuneDenied { unit, team, at, .. } => {
                *team == ctx.team || (ctx.visible_units.contains(unit) && ctx.sees_point(*at))
            }
            EventKind::Captured {
                unit,
                team: cap_team,
                by,
            } => {
                let is_watcher = ctx
                    .raw_meta(*unit)
                    .is_some_and(|m| m.kind == UnitKind::Watcher);
                if is_watcher && *cap_team != ctx.team && !ctx.sees_unit_pos(*unit) {
                    false
                } else {
                    *by = objective_actor(ctx.team, *cap_team, *by);
                    true
                }
            }
            EventKind::ShrineActivated { unit, by, team, .. } => {
                if *team != ctx.team && !ctx.sees_unit_pos(*unit) {
                    false
                } else {
                    *by = objective_actor(ctx.team, *team, *by);
                    true
                }
            }
            EventKind::Teleported { slot, .. } => {
                ctx.team_slots.contains(slot)
                    || ctx
                        .teleports
                        .iter()
                        .chain(ctx.prev_teleports)
                        .find(|tp| tp.slot == *slot)
                        .is_some_and(|tp| {
                            teleport_visible_to(ctx.team, tp.team, || {
                                ctx.oracle.sees_action_point(tp.destination)
                            })
                        })
            }
            EventKind::PositionDiscontinuity {
                entity, from, to, ..
            } => {
                let seen_before = ctx
                    .prev_visible_units
                    .is_some_and(|seen| seen.contains(entity))
                    && !ctx
                        .prev_disguise_bodies
                        .is_some_and(|hidden| hidden.contains(entity));
                let told = jump_visibility(
                    ctx.is_own_unit(*entity),
                    seen_before,
                    ctx.identifies(*entity),
                );
                redact_jump(from, to, told);
                told.deliver
            }
            EventKind::LotusGrown { pool, .. } => ctx.sees_unit_pos(*pool),
            EventKind::LotusPlucked { pool, unit, .. } => {
                let own_plucker = unit.is_some_and(|u| ctx.is_own_unit(u));
                if !own_plucker && !ctx.sees_unit_pos(*pool) {
                    false
                } else {
                    if unit.is_some_and(|u| {
                        !ctx.visible_units.contains(&u) || ctx.disguise_bodies.contains(&u)
                    }) {
                        *unit = None;
                    }
                    true
                }
            }
            EventKind::GateWarped { from, to, unit } => {
                let unit_vis =
                    unit.is_some_and(|u| ctx.is_own_unit(u) || ctx.visible_units.contains(&u));
                if !unit_vis && !ctx.sees_unit_pos(*from) && !ctx.sees_unit_pos(*to) {
                    false
                } else {
                    if unit.is_some_and(|u| !ctx.identifies(u)) {
                        *unit = None;
                    }
                    true
                }
            }
            EventKind::ItemDestroyed { item, .. } | EventKind::ItemTaken { item, .. } => {
                dotaoss_core::item_def(*item).is_some_and(|def| def.public_loot)
            }
            EventKind::ItemPlaced { item, .. } => {
                dotaoss_core::item_def(*item).is_some_and(|def| def.public_placement)
            }
            EventKind::BossFell { killer, .. } => {
                *killer = killer.filter(|&id| ctx.identifies(id));
                true
            }
            EventKind::StructureDestroyed { .. }
            | EventKind::BossRoared { .. }
            | EventKind::MegaCreeps { .. }
            | EventKind::BoughtBack { .. }
            | EventKind::RetiredItemState { .. } => true,
        };
        if keep {
            let start = out.len();
            out.push(ev);
            if let Some((level, ills)) = extra_level_ups {
                for &ill in ills {
                    out.push(EventKind::LevelUp { unit: ill, level });
                }
                level_up_runs.push(start..out.len());
            }
        }
    }
    (out, level_up_runs)
}

/// Projects an event batch against a tick's [`WorldView`] (either already team-projected or raw
/// spectator) so enemy private events (`ItemBought`, `NeutralCrafting`,
/// fogged casts/damage/heals/trees/runes,
/// fogged non-hero `Died`, fogged `Teleported`/`GateWarped`/`LotusPlucked`, opposing `Scan`,
/// and opposing `Died::awards`) never leak across teams.
#[must_use]
pub(crate) fn project_events_for_team(
    events: &[EventKind],
    view: &WorldView,
    team: Team,
) -> Vec<EventKind> {
    project_events_for_team_with_sight(events, view, team, None)
}

/// Like [`project_events_for_team`], using geometric [`SightGround`] visibility when available.
#[must_use]
pub(crate) fn project_events_for_team_with_sight(
    events: &[EventKind],
    view: &WorldView,
    team: Team,
    sight: Option<&SightGround>,
) -> Vec<EventKind> {
    let oracle = SightOracle::from_view(view, team, sight, &[]);
    let UnitVisibility {
        visible_units,
        raw_unit_meta,
        disguise_bodies,
        disguised_heroes,
        visible_mischief_units,
        visible_disguise_illusions,
        ..
    } = unit_visibility(view, team, None);
    let team_slots = view
        .players
        .iter()
        .filter(|pl| pl.team == team)
        .map(|pl| pl.slot)
        .collect();
    let scoreboard_units = view.players.iter().filter_map(|pl| pl.unit).collect();
    let ctx = EventProjectionCtx {
        team,
        team_slots: &team_slots,
        teleports: &view.teleports,
        prev_teleports: &[],
        visible_units: &visible_units,
        visible_objects: &view
            .loot
            .iter()
            .filter(|item| item.seen_by.is_none_or(|seen| seen.by(team)))
            .map(|item| item.id)
            .chain(
                view.runes
                    .iter()
                    .filter(|rune| rune.seen_by.is_none_or(|seen| seen.by(team)))
                    .map(|rune| rune.id),
            )
            .collect(),
        prev_visible_units: None,
        prev_disguise_bodies: None,
        raw_unit_meta: &raw_unit_meta,
        prev_raw_units: None,
        projectiles: &view.projectiles,
        prev_projectiles: &[],
        scoreboard_units: &scoreboard_units,
        disguise_bodies: &disguise_bodies,
        disguised_heroes: &disguised_heroes,
        visible_mischief_units: &visible_mischief_units,
        visible_disguise_illusions: &visible_disguise_illusions,
        oracle: &oracle,
    };
    let (mut out, runs) = project_events_inner(events, &ctx);
    sort_level_up_runs(&mut out, &runs);
    out
}

/// Projects a [`ServerMsg`] of a fogless spectator stream into a single-team perspective, using
/// the current tick's [`WorldView`] for event, order and chat visibility, or failing closed on view-dependent
/// events and orders without one. Returns `None` for chat outside the team's audience or requiring a viewer-local
/// entity handle, and for a snapshot: a team's snapshot is made by [`TeamProjector`], which
/// has the side facts of its tick.
#[must_use]
pub(crate) fn project_msg_for_team_with_view(
    msg: &ServerMsg,
    view: Option<&WorldView>,
    team: Team,
) -> Option<ServerMsg> {
    Some(match msg {
        ServerMsg::Snapshot { .. } | ServerMsg::WorkshopCastability(_) => return None,
        ServerMsg::Events { tick, events } => ServerMsg::Events {
            tick: *tick,
            events: match view {
                Some(v) => project_events_for_team(events, v, team),
                None => events
                    .iter()
                    .filter_map(|ev| match ev {
                        EventKind::Scan { team: t, .. } if *t == team => Some(ev.clone()),
                        EventKind::BossFell {
                            objective, team, ..
                        } => Some(EventKind::BossFell {
                            objective: *objective,
                            team: *team,
                            killer: None,
                        }),
                        EventKind::StructureDestroyed { .. }
                        | EventKind::BossRoared { .. }
                        | EventKind::MegaCreeps { .. }
                        | EventKind::BoughtBack { .. }
                        | EventKind::RetiredItemState { .. } => Some(ev.clone()),
                        _ => None,
                    })
                    .collect(),
            },
        },
        ServerMsg::Orders { tick, orders } => ServerMsg::Orders {
            tick: *tick,
            orders: match view {
                Some(v) => {
                    let team_slots: BTreeSet<SlotId> = v
                        .players
                        .iter()
                        .filter(|p| p.team == team)
                        .map(|p| p.slot)
                        .collect();
                    orders
                        .iter()
                        .filter(|o| team_slots.contains(&o.slot))
                        .copied()
                        .collect()
                }
                None => Vec::new(),
            },
        },
        ServerMsg::Heard(heard) => ServerMsg::Heard(project_heard(
            heard,
            team,
            |slot| view?.player(slot).map(|player| player.team),
            |_| None,
        )?),
        other => other.clone(),
    })
}

fn project_heard(
    heard: &Heard,
    team: Team,
    team_of: impl FnOnce(SlotId) -> Option<Team>,
    visible_handle: impl Fn(EntityId) -> Option<EntityId>,
) -> Option<Heard> {
    let Speaker::Seat(slot) = heard.from else {
        return None;
    };
    match heard.line.to {
        Audience::Team if team != Team::Neutral && team_of(slot) == Some(team) => {}
        Audience::All if matches!(heard.line.body, Body::Text(_)) => {}
        _ => return None,
    }
    if let Body::Ping(ping) = heard.line.body
        && dotaoss_core::ping_fault(ping)
    {
        return None;
    }
    let mut told = heard.clone();
    let mut visible = true;
    told.visit_ids(&mut |id| {
        if let Some(local) = visible_handle(*id) {
            *id = local;
        } else {
            visible = false;
        }
    });
    visible.then_some(told)
}

#[derive(Clone, Debug)]
struct LastRawSnapshot {
    tick: Tick,
    game_tick: Tick,
    clock_shift: Ticks,
    all_vision: bool,
    players: Vec<(SlotId, Team, Option<EntityId>)>,
    projectiles: Vec<ProjectileView>,
    teleports: Vec<TeleportView>,
    unit_viewers: Option<SightViewers>,
    fallback_sources: Vec<(Vec2, Fixed, Option<dotaoss_core::SightCone>)>,
}

impl LastRawSnapshot {
    fn from_view(raw: &WorldView, team: Team, sight: Option<&SightGround>) -> Self {
        let unit_viewers = sight.map(|ground| ground.prepare_unit_viewers(raw, team));
        let fallback_sources = if unit_viewers.is_none() {
            SightOracle::fallback_sources(raw, team, &[])
        } else {
            Vec::new()
        };
        Self {
            tick: raw.tick(),
            game_tick: Tick::new(raw.game_tick()),
            clock_shift: Ticks::new(raw.clock.map_or(0, |shift| shift.game)),
            all_vision: raw.cheats.is_some_and(|c| c.all_vision),
            players: raw
                .players
                .iter()
                .map(|pl| (pl.slot, pl.team, pl.unit))
                .collect(),
            projectiles: raw.projectiles.clone(),
            teleports: raw.teleports.clone(),
            unit_viewers,
            fallback_sources,
        }
    }

    fn player_team(&self, slot: SlotId) -> Option<Team> {
        self.players
            .iter()
            .find(|&&(s, _, _)| s == slot)
            .map(|&(_, team, _)| team)
    }
}

#[derive(Clone, Debug, Default)]
struct ActiveDisguise {
    bodies: BTreeSet<EntityId>,
    real_hero: Option<EntityId>,
    illusion_exposed: bool,
    mischief_exposed: bool,
}

/// Stateful, geometrically exact team-perspective FoW projector for fogless spectator `.drp`
/// streams.
///
/// Compared to stateless [`project_view_for_team`], `TeamProjector`:
/// - builds and caches [`SightGround`] from `MatchInfo` (automatically on `ServerMsg::MatchStart`,
///   or upfront via [`TeamProjector::with_statics`]) to compute true geometric visibility through
///   terrain cliffs, `SightBlock` fog-blocker walls and standing trees, Roshan pit, flying vision,
///   and `all_vision`;
/// - freezes fogged enemy `PlayerView::level` and `seen_at` at their last-seen state (defaulting
///   to `level = 1, seen_at = None` before first sighting);
/// - maintains per-team known forest (`felled_trees`, `planted_trees`, `planted_tree_states`) and
///   known Lotus Pool counts, updating only at points geometrically visible to `team`;
/// - remaps every `EntityId` into a monotonic per-team namespace (`generation = 0`, `idx` counting
///   up from 0, with alias rotation when opposing heroes enter/leave illusion or Mischief disguise),
///   matching `dotaoss_proto::contract` and `dotaoss_server::Handles`;
/// - tracks the previous and current tick's raw visibility state so `Events` (including non-hero
///   `Died` and finished `Teleported`) and `Orders` are projected cleanly without leaking global
///   handles or fogged facts.
#[derive(Clone, Debug)]
pub struct TeamProjector {
    team: Team,
    statics: Option<Arc<MatchGeometry>>,
    sight_ground: Option<SightGround>,
    // Per-team entity handle remapping (`raw -> local idx`, `generation = 0`).
    raw_to_local: BTreeMap<EntityId, u32>,
    next_local: u32,
    founding: Option<u32>,
    handle_rng: u64,
    active_disguises: BTreeMap<SlotId, ActiveDisguise>,
    // Stateful fog memory.
    enemy_sightings: BTreeMap<SlotId, (u8, u32)>,
    known_felled: BTreeSet<u32>,
    known_planted: Vec<Vec2>,
    known_planted_set: BTreeSet<(i32, i32)>,
    known_planted_states: BTreeMap<u32, PlantedTreeView>,
    planted_raw_to_local: BTreeMap<u32, u32>,
    next_planted_id: u32,
    known_pools: BTreeMap<EntityId, PoolView>,
    known_effect_caster_teams: BTreeMap<(EntityId, EffectId), Team>,
    ground_distillers: GroundDistillerTracker,
    pending_orders: Option<(Tick, Vec<SlotOrder>)>,
    // Previous & latest tick raw visibility state for event/order projection.
    last_raw: Option<LastRawSnapshot>,
    prev_projectiles: Vec<ProjectileView>,
    prev_raw_units: BTreeMap<EntityId, RawUnitMeta>,
    curr_raw_units: BTreeMap<EntityId, RawUnitMeta>,
    prev_visible_units: BTreeSet<EntityId>,
    prev_disguise_bodies: BTreeSet<EntityId>,
    curr_visible_units: BTreeSet<EntityId>,
    curr_order_objects: BTreeSet<EntityId>,
    prev_teleports: Vec<TeleportView>,
    curr_visible_mischief_units: BTreeSet<EntityId>,
    curr_visible_disguise_illusions: BTreeMap<EntityId, Vec<EntityId>>,
    curr_disguise_bodies: BTreeSet<EntityId>,
    curr_disguised_heroes: BTreeSet<EntityId>,
    // The side facts told for the snapshot that comes next.
    facts: Option<SideFacts>,
}

fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

impl TeamProjector {
    /// Creates a new projector for `team`. Automatically initializes geometric sight when
    /// [`ServerMsg::MatchStart`] is passed through [`Self::project_record`].
    #[must_use]
    pub fn new(team: Team) -> Self {
        let seed = match team {
            Team::Radiant => 0x517C_C1B7_2722_0A95,
            Team::Dire => 0x94D0_49BB_1331_11EB,
            Team::Neutral => 0xBF58_476D_1CE4_E5B9,
            Team::Demo => 0x38D7_3A5F_06AC_BCE2,
        };
        Self {
            team,
            statics: None,
            sight_ground: None,
            raw_to_local: BTreeMap::new(),
            next_local: 0,
            founding: None,
            handle_rng: seed,
            active_disguises: BTreeMap::new(),
            enemy_sightings: BTreeMap::new(),
            known_felled: BTreeSet::new(),
            known_planted: Vec::new(),
            known_planted_set: BTreeSet::new(),
            known_planted_states: BTreeMap::new(),
            planted_raw_to_local: BTreeMap::new(),
            next_planted_id: 0,
            known_pools: BTreeMap::new(),
            known_effect_caster_teams: BTreeMap::new(),
            ground_distillers: GroundDistillerTracker::default(),
            pending_orders: None,
            last_raw: None,
            prev_projectiles: Vec::new(),
            prev_raw_units: BTreeMap::new(),
            curr_raw_units: BTreeMap::new(),
            prev_visible_units: BTreeSet::new(),
            prev_disguise_bodies: BTreeSet::new(),
            curr_visible_units: BTreeSet::new(),
            curr_order_objects: BTreeSet::new(),
            prev_teleports: Vec::new(),
            curr_visible_mischief_units: BTreeSet::new(),
            curr_visible_disguise_illusions: BTreeMap::new(),
            curr_disguise_bodies: BTreeSet::new(),
            curr_disguised_heroes: BTreeSet::new(),
            facts: None,
        }
    }

    /// Creates a projector pre-initialized with [`MatchGeometry`] for geometric [`SightGround`]
    /// visibility from the first snapshot.
    #[must_use]
    pub fn with_statics(team: Team, statics: Arc<MatchGeometry>) -> Self {
        let mut p = Self::new(team);
        p.set_statics(statics);
        p
    }

    /// Attaches [`MatchGeometry`] to enable geometric [`SightGround`] visibility.
    pub fn set_statics(&mut self, statics: Arc<MatchGeometry>) {
        if self.next_local == 0 {
            let mut mix =
                u64::from(statics.map().0) ^ (u64::from(statics.rules().pregame_ticks) << 16);
            for pick in statics.roster() {
                mix = mix.rotate_left(7) ^ (u64::from(pick.slot.0) << 16) ^ u64::from(pick.hero.0);
            }
            self.handle_rng ^= mix.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        }
        self.sight_ground = SightGround::lay(&statics, None);
        self.statics = Some(statics);
    }

    /// Takes in the side facts a replay records before the snapshot of their tick. They hold for
    /// that snapshot alone; a snapshot of another tick is projected without them, as is any
    /// snapshot of a stream that has none.
    pub(crate) fn note_side_facts(&mut self, facts: &SideFacts) {
        self.facts = Some(facts.clone());
    }

    /// The team perspective this projector outputs.
    #[must_use]
    pub const fn team(&self) -> Team {
        self.team
    }

    /// The per-team remapped [`EntityId`] previously assigned to `raw`, if any.
    #[must_use]
    pub fn remapped_id(&self, raw: EntityId) -> Option<EntityId> {
        self.raw_to_local
            .get(&raw)
            .map(|&idx| EntityId { idx, generation: 0 })
    }

    fn refresh_sight(&mut self, raw: &WorldView) {
        if let Some(statics) = &self.statics {
            SightGround::refresh_forest(
                &mut self.sight_ground,
                statics,
                &raw.felled_trees,
                &raw.planted_trees,
            );
        }
    }

    /// Mirrors `dotaoss_server::Handles::unmask`: rotates enemy handles only when an illusion or
    /// Mischief disguise is exposed to the viewer (and forgets the hero's alias when an exposed
    /// disguise ends out of sight), never rotating a continuously visible hero when unseen
    /// fogged illusions spawn or expire.
    fn rotate_disguise_handles(&mut self, raw: &WorldView, meta: &ProjectedMeta) {
        let prev = std::mem::take(&mut self.active_disguises);
        for (slot, old) in &prev {
            if !meta.raw_disguise_groups.contains_key(slot) {
                let hero_visible = old
                    .real_hero
                    .is_some_and(|id| meta.visible_units.contains(&id));
                if old.mischief_exposed || (old.illusion_exposed && !hero_visible) {
                    for body in &old.bodies {
                        self.raw_to_local.remove(body);
                    }
                }
            }
        }
        for (&slot, bodies) in &meta.raw_disguise_groups {
            let old = prev.get(&slot);
            let real_hero = raw.player(slot).and_then(|p| p.unit);
            let has_illusions = bodies.iter().any(|id| Some(*id) != real_hero);
            let sees_illusion = bodies
                .iter()
                .any(|id| Some(*id) != real_hero && meta.visible_units.contains(id));
            let sees_hero = real_hero.is_some_and(|id| meta.visible_units.contains(&id));
            let prev_illusion = old.is_some_and(|d| d.illusion_exposed);
            let prev_mischief = old.is_some_and(|d| d.mischief_exposed);
            let mischief_now = meta.raw_mischief_slots.contains(&slot);
            let illusion_exposed = has_illusions && (prev_illusion || sees_illusion);
            let mischief_exposed = mischief_now && (prev_mischief || sees_hero);

            if ((mischief_now && sees_hero && !prev_mischief)
                || (!mischief_now && prev_mischief)
                || (prev_illusion && !has_illusions && !sees_hero))
                && let Some(real_id) = real_hero
            {
                self.raw_to_local.remove(&real_id);
            }

            let new_illusion_appeared = old.is_none_or(|d| {
                bodies
                    .iter()
                    .any(|b| Some(*b) != real_hero && !d.bodies.contains(b))
            });
            if sees_illusion && (!prev_illusion || new_illusion_appeared) {
                if let Some(d) = old {
                    for body in &d.bodies {
                        self.raw_to_local.remove(body);
                    }
                }
                for body in bodies {
                    self.raw_to_local.remove(body);
                }
            }

            self.active_disguises.insert(
                slot,
                ActiveDisguise {
                    bodies: bodies.clone(),
                    real_hero,
                    illusion_exposed,
                    mischief_exposed,
                },
            );
        }
    }

    fn assign_and_remap(&mut self, mut visit: impl FnMut(&mut dyn FnMut(&mut EntityId))) {
        let mut fresh = Vec::new();
        visit(&mut |id: &mut EntityId| {
            if !self.raw_to_local.contains_key(id) {
                fresh.push(*id);
            }
        });
        let founding = self.founding.unwrap_or(0);
        let active_disguises = &self.active_disguises;
        let set_up = |id: &EntityId| {
            id.idx < founding
                && id.generation == 1
                && !active_disguises.values().any(|d| {
                    (d.illusion_exposed || d.mischief_exposed)
                        && (d.real_hero == Some(*id) || d.bodies.contains(id))
                })
        };
        fresh.sort_unstable_by_key(|id| (!set_up(id), *id));
        fresh.dedup();
        // Founding entities (match-start buildings, objectives, heroes, couriers — never
        // exposed disguised bodies) are named first in slot order, matching live `Handles::rename`;
        // all later or disguised handles are deterministically shuffled.
        let since = fresh.partition_point(set_up);
        let later = &mut fresh[since..];
        for last in (1..later.len()).rev() {
            let pick = (splitmix64(&mut self.handle_rng) % (last as u64 + 1)) as usize;
            later.swap(last, pick);
        }
        for raw in fresh {
            let idx = self.next_local;
            self.next_local = idx
                .checked_add(1)
                .expect("a match tells a side of fewer than 2^32 entities");
            self.raw_to_local.insert(raw, idx);
        }
        visit(&mut |id: &mut EntityId| {
            let idx = *self
                .raw_to_local
                .get(id)
                .expect("every visited id was assigned above");
            *id = EntityId { idx, generation: 0 };
        });
    }

    /// Projects a fogless spectator [`WorldView`] into this team's stateful, geometrically exact,
    /// handle-remapped FoW [`WorldView`], with the side facts last noted for its tick.
    #[must_use]
    pub(crate) fn project_view(&mut self, raw: &WorldView) -> WorldView {
        if self.last_raw.is_none() && self.founding.is_none() && raw.tick <= 1 {
            self.founding = Some(
                raw.units
                    .iter()
                    .filter(|u| u.id.generation == 1)
                    .map(|u| u.id.idx + 1)
                    .max()
                    .unwrap_or(0),
            );
        }
        for skipped in &raw.skipped_ticks {
            self.ground_distillers
                .observe_events(&skipped.events, skipped.tick, |caster| {
                    raw.units
                        .iter()
                        .find(|u| u.id == caster)
                        .map(|u| u.team)
                        .or_else(|| self.curr_raw_units.get(&caster).map(|meta| meta.team))
                        .or_else(|| {
                            raw.players
                                .iter()
                                .find(|pl| pl.unit == Some(caster))
                                .map(|pl| pl.team)
                        })
                });
        }
        self.ground_distillers.advance(raw, unit_is_illusion);
        let extra_sights = self.ground_distillers.extra_sights();
        self.refresh_sight(raw);
        let sight = self.sight_ground.as_ref();
        let state = StatefulMemory {
            enemy_sightings: &mut self.enemy_sightings,
            known_felled: &mut self.known_felled,
            known_planted: &mut self.known_planted,
            known_planted_set: &mut self.known_planted_set,
            known_planted_states: &mut self.known_planted_states,
            planted_raw_to_local: &mut self.planted_raw_to_local,
            next_planted_id: &mut self.next_planted_id,
            known_pools: &mut self.known_pools,
            known_effect_caster_teams: &mut self.known_effect_caster_teams,
            extra_sights: &extra_sights,
            prev_clock: self
                .last_raw
                .as_ref()
                .map(|previous| (previous.game_tick, previous.clock_shift)),
            prev_raw_units: &self.curr_raw_units,
            prev_projectiles: self.last_raw.as_ref().map_or(&[], |last| &last.projectiles),
            prev_visible_units: &self.curr_visible_units,
            prev_disguise_bodies: &self.curr_disguise_bodies,
            prev_teleports: self.last_raw.as_ref().map_or(&[], |last| &last.teleports),
        };
        let facts = self.facts.take().filter(|facts| facts.tick == raw.tick);
        let (mut view, meta) =
            project_view_inner(raw, self.team, sight, Some(state), facts.as_ref());

        self.curr_order_objects.clear();
        self.curr_order_objects
            .extend(view.loot.iter().map(|item| item.id));
        self.curr_order_objects
            .extend(view.runes.iter().map(|rune| rune.id));
        self.rotate_disguise_handles(raw, &meta);
        self.assign_and_remap(|visit| view.visit_ids(visit));
        for (skipped, runs) in view
            .skipped_ticks
            .iter_mut()
            .zip(&meta.skipped_level_up_runs)
        {
            sort_level_up_runs(&mut skipped.events, runs);
        }
        view.canonicalize_after_rename();

        // Advance raw tracking for subsequent Events / Orders on this tick and next tick.
        self.prev_raw_units = std::mem::take(&mut self.curr_raw_units);
        self.curr_raw_units = meta.raw_unit_meta;
        self.prev_visible_units =
            std::mem::replace(&mut self.curr_visible_units, meta.visible_units);
        self.curr_visible_mischief_units = meta.visible_mischief_units;
        self.curr_visible_disguise_illusions = meta.visible_disguise_illusions;
        self.prev_disguise_bodies =
            std::mem::replace(&mut self.curr_disguise_bodies, meta.disguise_bodies);
        self.curr_disguised_heroes = meta.disguised_heroes;
        if let Some(previous) = self.last_raw.replace(LastRawSnapshot::from_view(
            raw,
            self.team,
            self.sight_ground.as_ref(),
        )) {
            self.prev_projectiles = previous.projectiles;
            self.prev_teleports = previous.teleports;
        }

        view
    }

    /// Projects an event batch against the last projected snapshot and remaps entity handles into
    /// this team's namespace.
    #[must_use]
    pub fn project_events(&mut self, events: &[EventKind]) -> Vec<EventKind> {
        let tick = self.last_raw.as_ref().map_or(Tick::ZERO, |last| last.tick);
        self.project_events_at(tick, events)
    }

    fn project_events_at(&mut self, tick: Tick, events: &[EventKind]) -> Vec<EventKind> {
        self.ground_distillers
            .observe_events(events, tick.index(), |caster| {
                self.curr_raw_units
                    .get(&caster)
                    .or_else(|| self.prev_raw_units.get(&caster))
                    .map(|meta| meta.team)
                    .or_else(|| {
                        self.last_raw
                            .as_ref()?
                            .players
                            .iter()
                            .find(|&&(_, _, unit)| unit == Some(caster))
                            .map(|&(_, team, _)| team)
                    })
            });
        let Some(last) = self.last_raw.as_ref() else {
            let mut out = match project_msg_for_team_with_view(
                &ServerMsg::Events {
                    tick: tick.index(),
                    events: events.to_vec(),
                },
                None,
                self.team,
            ) {
                Some(ServerMsg::Events { events, .. }) => events,
                _ => Vec::new(),
            };
            self.assign_and_remap(|visit| {
                for ev in &mut out {
                    ev.visit_ids(visit);
                }
            });
            return out;
        };
        let extra_sights = self.ground_distillers.extra_sights();
        let oracle =
            SightOracle::from_last(last, self.team, self.sight_ground.as_ref(), &extra_sights);
        let mut team_slots = BTreeSet::new();
        let mut scoreboard_units = BTreeSet::new();
        for &(slot, team, unit) in &last.players {
            if let Some(uid) = unit {
                scoreboard_units.insert(uid);
            }
            if team == self.team {
                team_slots.insert(slot);
            }
        }
        let ctx = EventProjectionCtx {
            team: self.team,
            team_slots: &team_slots,
            teleports: &last.teleports,
            prev_teleports: &self.prev_teleports,
            visible_units: &self.curr_visible_units,
            visible_objects: &self.curr_order_objects,
            prev_visible_units: Some(&self.prev_visible_units),
            prev_disguise_bodies: Some(&self.prev_disguise_bodies),
            raw_unit_meta: &self.curr_raw_units,
            prev_raw_units: Some(&self.prev_raw_units),
            projectiles: &last.projectiles,
            prev_projectiles: &self.prev_projectiles,
            scoreboard_units: &scoreboard_units,
            disguise_bodies: &self.curr_disguise_bodies,
            disguised_heroes: &self.curr_disguised_heroes,
            visible_mischief_units: &self.curr_visible_mischief_units,
            visible_disguise_illusions: &self.curr_visible_disguise_illusions,
            oracle: &oracle,
        };
        let (mut out, runs) = project_events_inner(events, &ctx);
        self.assign_and_remap(|visit| {
            for ev in &mut out {
                ev.visit_ids(visit);
            }
        });
        sort_level_up_runs(&mut out, &runs);
        out
    }

    /// Projects an order batch against the most recently projected team snapshot (falling back to
    /// the `MatchStart` roster for unit-less seat orders before the first snapshot arrives).
    #[must_use]
    pub fn project_orders(&mut self, orders: &[SlotOrder]) -> Vec<SlotOrder> {
        let team_slots: BTreeSet<SlotId> = if let Some(last) = self.last_raw.as_ref() {
            last.players
                .iter()
                .filter(|&&(_, team, _)| team == self.team)
                .map(|&(slot, _, _)| slot)
                .collect()
        } else if let Some(statics) = self.statics.as_ref() {
            statics
                .roster()
                .iter()
                .filter(|p| p.team == self.team)
                .map(|p| p.slot)
                .collect()
        } else {
            return Vec::new();
        };
        orders
            .iter()
            .filter(|o| team_slots.contains(&o.slot))
            .copied()
            .filter_map(|mut order| {
                let mut known = true;
                order.visit_ids(&mut |id| {
                    if (self.curr_visible_units.contains(id)
                        || self.curr_order_objects.contains(id))
                        && let Some(local) = self.remapped_id(*id)
                    {
                        *id = local;
                    } else {
                        known = false;
                    }
                });
                known.then_some(order)
            })
            .collect()
    }

    /// Projects a recorded order batch and its accompanying successor snapshot, with the side
    /// facts of that snapshot's tick when its replay has them.
    #[must_use]
    pub fn project_order_frame(
        &mut self,
        orders: &[SlotOrder],
        raw: &WorldView,
        facts: Option<&SideFacts>,
    ) -> (Vec<SlotOrder>, WorldView) {
        if let Some(facts) = facts {
            self.note_side_facts(facts);
        }
        let view = self.project_view(raw);
        let orders = self.project_orders(orders);
        (orders, view)
    }

    /// Projects one record of a replay in file order into `out`, buffering same-tick
    /// `ReplayRecord::Orders(T)` until `Snapshot(T)` arrives so both `Snapshot(T)` and
    /// `Orders(T)` (with remapped visible unit handles) survive without dropping either message.
    pub fn project_record_into(&mut self, record: &ReplayRecord, out: &mut Vec<ServerMsg>) {
        match record {
            ReplayRecord::Orders { tick, orders }
            | ReplayRecord::Msg(ServerMsg::Orders { tick, orders }) => {
                if self
                    .last_raw
                    .as_ref()
                    .is_some_and(|v| v.tick == Tick::new(*tick))
                {
                    out.push(ServerMsg::Orders {
                        tick: *tick,
                        orders: self.project_orders(orders),
                    });
                    return;
                }
                if self
                    .pending_orders
                    .as_ref()
                    .is_some_and(|(t, _)| *t != Tick::new(*tick))
                {
                    self.drain_buffered_orders(out);
                }
                match &mut self.pending_orders {
                    Some((_, buffered)) => buffered.extend_from_slice(orders),
                    None => self.pending_orders = Some((Tick::new(*tick), orders.clone())),
                }
            }
            ReplayRecord::Msg(ServerMsg::Snapshot { view }) => {
                if self
                    .pending_orders
                    .as_ref()
                    .is_some_and(|(t, _)| *t != view.tick())
                {
                    self.drain_buffered_orders(out);
                }
                let same_tick_orders = self
                    .pending_orders
                    .take()
                    .filter(|(t, _)| *t == view.tick());
                let projected = self.project_view(view);
                out.push(ServerMsg::Snapshot { view: projected });
                if let Some((tick, raw_orders)) = same_tick_orders {
                    out.push(ServerMsg::Orders {
                        tick: tick.index(),
                        orders: self.project_orders(&raw_orders),
                    });
                }
            }
            ReplayRecord::Msg(ServerMsg::MatchStart { .. }) => {
                self.pending_orders = None;
                self.ground_distillers.clear();
                if let Some(msg) = self.project_record(record) {
                    out.push(msg);
                }
            }
            other => {
                if let Some(msg) = self.project_record(other) {
                    out.push(msg);
                }
            }
        }
    }

    /// Flushes any buffered `Orders(T)` whose accompanying `Snapshot(T)` never arrived (for
    /// example at EOF or before a seek), projecting surviving own-team orders against the latest
    /// known snapshot or `MatchStart` roster.
    pub fn drain_buffered_orders(&mut self, out: &mut Vec<ServerMsg>) {
        if let Some((tick, raw_orders)) = self.pending_orders.take() {
            let orders = self.project_orders(&raw_orders);
            if !orders.is_empty() {
                out.push(ServerMsg::Orders {
                    tick: tick.index(),
                    orders,
                });
            }
        }
    }

    /// Projects one record of a replay in sequence, the one way a stream comes into a team's view:
    /// the records of `ReplayPlayer::read_through` or of a
    /// replay file, in file order. A message, an order batch or a line heard is projected
    /// (initializing geometry on `MatchStart`, projecting `Snapshot`, `Events` and `Orders` with
    /// stateful fog memory and per-team handle remapping); side facts are taken into what the next
    /// snapshot is projected with; the header and other records tell nothing to a side.
    ///
    /// For streams whose `Orders(T)` precede `Snapshot(T)` in file order, prefer
    /// [`Self::project_record_into`] (plus [`Self::drain_buffered_orders`] at EOF) so both
    /// `Snapshot(T)` and `Orders(T)` are emitted without dropping either.
    #[must_use]
    pub fn project_record(&mut self, record: &ReplayRecord) -> Option<ServerMsg> {
        match record {
            ReplayRecord::Msg(message) => self.project_msg(message),
            ReplayRecord::Orders { tick, orders } => self.project_msg(&ServerMsg::Orders {
                tick: *tick,
                orders: orders.clone(),
            }),
            ReplayRecord::Heard(heard) => self.project_msg(&ServerMsg::Heard(heard.clone())),
            ReplayRecord::SideFacts(facts) => {
                self.note_side_facts(facts);
                None
            }
            ReplayRecord::Header(_)
            | ReplayRecord::Leave { .. }
            | ReplayRecord::SeatName { .. }
            | ReplayRecord::Camera { .. }
            | ReplayRecord::Keyframe { .. } => None,
        }
    }

    /// Projects a replay message, omitting chat the viewer is unable to hear or resolve.
    #[must_use]
    pub(crate) fn project_msg(&mut self, msg: &ServerMsg) -> Option<ServerMsg> {
        Some(match msg {
            ServerMsg::MatchStart { info } => {
                self.pending_orders = None;
                self.ground_distillers.clear();
                if self.next_local == 0 {
                    self.handle_rng ^= info.match_id.wrapping_mul(0x9E37_79B9_7F4A_7C15);
                }
                if let Ok(statics) = MatchGeometry::new(info) {
                    self.set_statics(statics);
                }
                msg.clone()
            }
            ServerMsg::Snapshot { view } => ServerMsg::Snapshot {
                view: self.project_view(view),
            },
            ServerMsg::WorkshopCastability(observation) => {
                let last = self.last_raw.as_ref()?;
                if Tick::new(observation.tick) != last.tick || observation.team != self.team {
                    return None;
                }
                let mut observation = observation.clone();
                observation.remap(|id| {
                    (self.curr_visible_units.contains(&id)
                        && !self.curr_visible_mischief_units.contains(&id)
                        && self
                            .curr_raw_units
                            .get(&id)
                            .is_some_and(|unit| unit.team != self.team))
                    .then(|| self.remapped_id(id))
                    .flatten()
                });
                if observation.units.is_empty() {
                    return None;
                }
                ServerMsg::WorkshopCastability(observation)
            }
            ServerMsg::Events { tick, events } => ServerMsg::Events {
                tick: *tick,
                events: self.project_events_at(Tick::new(*tick), events),
            },
            ServerMsg::Orders { tick, orders } => ServerMsg::Orders {
                tick: *tick,
                orders: self.project_orders(orders),
            },
            ServerMsg::Heard(heard) => ServerMsg::Heard(project_heard(
                heard,
                self.team,
                |slot| {
                    if let Some(statics) = &self.statics {
                        statics
                            .roster()
                            .iter()
                            .find(|pick| pick.slot == slot)
                            .map(|pick| pick.team)
                    } else {
                        self.last_raw.as_ref()?.player_team(slot)
                    }
                },
                |id| {
                    let last = self.last_raw.as_ref()?;
                    if heard.tick() != Some(last.tick)
                        || (!self.curr_visible_units.contains(&id)
                            && !self.curr_order_objects.contains(&id))
                    {
                        return None;
                    }
                    self.remapped_id(id)
                },
            )?),
            other => other.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::{
        AbilityView, AggroView, Aim, Angle, Attributes, CastView, EffectView, GlyphView,
        GroundZoneView, Inflictor, ItemId, ItemView, LairView, OrderDelayView, PlayerView,
        StatusFlags, StockView, SwingView, TalentView, Talents, TeleportView, TetherView, UnitView,
    };

    fn test_hero(
        id: EntityId,
        team: Team,
        slot: SlotId,
        hero: HeroId,
        seen_by: SeenBy,
    ) -> UnitView {
        UnitView {
            activity: Default::default(),
            objective_ready: None,
            deny: None,
            barriers: Vec::new(),
            id,
            kind: UnitKind::Hero,
            team,
            pos: Vec2::from_ints(500, 500),
            facing: Angle::default(),
            hp: 600,
            max_hp: 600,
            mana: 300,
            max_mana: 300,
            move_speed: Fixed::from_int(300),
            attack_damage: 50,
            attack_damage_min: 50,
            attack_damage_max: 50,
            hp_regen: Fixed::ZERO,
            mana_regen: Fixed::ZERO,
            attack_range: Fixed::from_int(150),
            attack_time: 1700,
            attack_point: 300,
            attack_speed: 100,
            attack_speed_fraction: 0,
            armor: Fixed::ZERO,
            magic_resist: Fixed::ZERO,
            status_resist: Fixed::ZERO,
            evasion: Fixed::ZERO,
            collision: Fixed::from_int(24),
            bound: Fixed::from_int(24),
            vision_radius: Some(Fixed::from_int(1800)),
            true_sight_radius: Some(Fixed::ZERO),
            statuses: StatusFlags::default(),
            attributes: Attributes::ZERO,
            primary: None,
            hero: Some(hero),
            owner: Some(slot),
            level: 10,
            abilities: vec![AbilityView {
                alternate_action: None,
                enabled: None,
                visible: true,
                id: AbilityId::MEAT_HOOK,
                level: Some(4),
                max_level: 4,
                cooldown_left: 150,
                mana_cost: Some(110),
                range: Some(1300),
                aim: Aim::Point,
                passive: false,
                on: false,
                learnable: Some(true),
                charges: 2,
                charge_restore_left: 40,
                courier_role: None,
            }],
            items: vec![Some(ItemView {
                alternate_action: None,
                id: ItemId::BLINK_DAGGER,
                charges: None,
                cooldown_left: 120,
                mute_left: 90,
                mode: None,
                mana_cost: 0,
                range: 1200,
                aim: Some(Aim::Point),
                owner: slot,
                selling: Some(true),
                dispenser: None,
                locked: Some(true),
                disassembly: None,
                rune: None,
                expires_in: None,
                level: 1,
                sell_price: None,
            })],
            effects: vec![EffectView {
                effective_controls: 0,
                id: EffectId::ILLUSION,
                ticks_left: Some(200),
                stacks: None,
                caster: None,
                inflictor: None,
                ticks_total: Some(200),
            }],
            town_portal: Some(ItemView {
                alternate_action: None,
                id: ItemId::TOWN_PORTAL_SCROLL,
                charges: Some(1),
                cooldown_left: 240,
                mute_left: 30,
                mode: None,
                mana_cost: 75,
                range: 0,
                aim: Some(Aim::Building),
                owner: slot,
                selling: Some(false),
                dispenser: None,
                locked: Some(false),
                disassembly: None,
                rune: None,
                expires_in: None,
                level: 1,
                sell_price: None,
            }),
            neutral_creep: None,
            cast: Some(CastView {
                ability: Some(AbilityId::MEAT_HOOK),
                goes_off_in: 5,
            }),
            queue: Vec::new(),
            seen_by: Some(seen_by),
            hit_health: None,
            vision_grant: Some((team, Fixed::from_int(300))),
            cast_rates: Some((8500, 10000)),
            gathering: None,
            lit_for: None,
            forced: None,
            channel: None,
            creep_tier: None,
            action_phase: None,
            ability_layout_epoch: 2,
            active_item: None,
            controllable_by: None,
            is_illusion: false,
            model_team_override: None,
            neutral: None,
            control_host: None,
            template: None,
            summoned_by: None,
        }
    }

    fn test_player(slot: SlotId, team: Team, hero: HeroId, unit: EntityId) -> PlayerView {
        PlayerView {
            slot,
            team,
            hero,
            unit: Some(unit),
            level: 10,
            xp: 4000,
            gold: Some(1200),
            stash: Some(vec![None; 6]),
            kit: None,
            kills: 1,
            deaths: 0,
            assists: 0,
            respawn_left: 0,
            creep_score: None,
            seen_at: Some(50),
            backpack: None,
            bought_back_at: None,
            buyback: None,
            upgrades: None,
            scepter_active: Some(true),
            current_net_worth: Some(3000),
            courier_bag: None,
            courier_respawn_left: None,
            reliable_gold: Some(350),
            abandoned: team == Team::Dire,
            death_cost: None,
            death_time: None,
        }
    }

    #[test]
    fn projection_without_tree_positions_withholds_raw_felled_indices() {
        let raw = WorldView {
            felled_trees: vec![0, 1],
            ..Default::default()
        };
        assert!(
            project_view_for_team(&raw, Team::Radiant, None)
                .felled_trees
                .is_empty()
        );
        let mut projector = TeamProjector::new(Team::Radiant);
        assert!(projector.project_view(&raw).felled_trees.is_empty());
    }

    #[test]
    fn projection_without_history_uses_only_the_visible_enemy_level() {
        let id = EntityId {
            idx: 3,
            generation: 1,
        };
        let slot = SlotId(0);
        let mut raw = WorldView {
            tick: 60,
            players: vec![test_player(slot, Team::Dire, HeroId::LINA, id)],
            ..Default::default()
        };
        let sighting = |raw: &WorldView| {
            let view = project_view_for_team(raw, Team::Radiant, None);
            let enemy = view.player(slot).unwrap();
            (enemy.level, enemy.seen_at)
        };
        assert_eq!(sighting(&raw), (1, None));
        let mut hero = test_hero(
            id,
            Team::Dire,
            slot,
            HeroId::LINA,
            SeenBy {
                radiant: true,
                dire: true,
            },
        );
        hero.level = 7;
        raw.players[0].level = 7;
        raw.units.push(hero);
        assert_eq!(sighting(&raw), (7, Some(raw.tick)));
    }

    #[test]
    fn projection_remembers_a_higher_enemy_level_when_only_an_older_illusion_is_seen() {
        let id = EntityId {
            idx: 3,
            generation: 1,
        };
        let slot = SlotId(0);
        let mut copy = test_hero(
            id,
            Team::Dire,
            slot,
            HeroId::LINA,
            SeenBy {
                radiant: true,
                dire: true,
            },
        );
        copy.id.idx += 1;
        copy.level = 4;
        let mut hero = copy.clone();
        hero.id = id;
        hero.level = 7;
        hero.effects.clear();
        let mut player = test_player(slot, Team::Dire, HeroId::LINA, id);
        player.level = hero.level;
        let mut raw = WorldView {
            tick: 1,
            units: vec![hero],
            players: vec![player],
            ..Default::default()
        };
        let mut projector = TeamProjector::new(Team::Radiant);
        assert_eq!(projector.project_view(&raw).tick, raw.tick);
        raw.tick += 1;
        raw.units[0].seen_by.as_mut().unwrap().radiant = false;
        raw.units.push(copy);
        let view = projector.project_view(&raw);
        let enemy = view.player(slot).unwrap();
        assert_eq!((enemy.level, enemy.seen_at), (7, Some(raw.tick)));
        let view = project_view_for_team(&raw, Team::Radiant, None);
        let enemy = view.player(slot).unwrap();
        assert_eq!((enemy.level, enemy.seen_at), (4, Some(raw.tick)));
    }

    #[test]
    fn project_view_for_team_strips_enemy_private_fields_and_preserves_own_side() {
        let own_id = EntityId {
            idx: 1,
            generation: 1,
        };
        let enemy_id = EntityId {
            idx: 2,
            generation: 1,
        };
        let enemy_ill_id = EntityId {
            idx: 3,
            generation: 1,
        };
        let enemy_fog_id = EntityId {
            idx: 4,
            generation: 1,
        };
        let fountain_id = EntityId {
            idx: 5,
            generation: 1,
        };

        let mut own_hero = test_hero(
            own_id,
            Team::Radiant,
            SlotId(0),
            HeroId::PUDGE,
            SeenBy {
                radiant: true,
                dire: true,
            },
        );
        // An own-side effect cast by a fogged enemy must keep the effect and scrub only `caster`
        // (matching `dotaoss_server/src/game/project.rs::project_effect`), preserving debuffs and
        // cross-hero `EffectId::ILLUSION` tags when the enemy hero steps into fog.
        own_hero.effects = vec![EffectView {
            effective_controls: 0,
            id: EffectId::ILLUSION,
            ticks_left: Some(100),
            stacks: None,
            caster: Some(enemy_fog_id),
            inflictor: None,
            ticks_total: Some(100),
        }];
        let mut enemy_real = test_hero(
            enemy_id,
            Team::Dire,
            SlotId(5),
            HeroId::LINA,
            SeenBy {
                radiant: true,
                dire: true,
            },
        );
        let neutral = dotaoss_proto::NeutralEquipmentView {
            artifact: ItemId::BLINK_DAGGER,
            enchantment: Some(dotaoss_proto::NeutralEnchantmentView {
                item: ItemId::IRON_BRANCH,
                level: 1,
            }),
            cooldown_left: 90,
            mana_cost: Some(40),
            active: true,
        };
        let rune = dotaoss_proto::StoredRune {
            kind: dotaoss_proto::RuneKind::Haste,
            ticks_left: Some(60),
        };
        for hero in [&mut own_hero, &mut enemy_real] {
            hero.statuses.bits |= StatusFlags::MUTED | StatusFlags::PRIVATE;
            hero.true_sight_radius = Some(Fixed::from_int(500));
            hero.controllable_by = Some(1 << hero.owner.unwrap().0);
            hero.neutral = Some(neutral);
            let bottle = hero.items[0].as_mut().unwrap();
            bottle.id = ItemId::BOTTLE;
            bottle.rune = Some(rune);
        }
        enemy_real.effects.clear();
        let enemy_ill = test_hero(
            enemy_ill_id,
            Team::Dire,
            SlotId(5),
            HeroId::LINA,
            SeenBy {
                radiant: true,
                dire: true,
            },
        );
        let enemy_fog = test_hero(
            enemy_fog_id,
            Team::Dire,
            SlotId(6),
            HeroId::SLARK,
            SeenBy {
                radiant: false,
                dire: true,
            },
        );
        let mut dire_fountain = test_hero(
            fountain_id,
            Team::Dire,
            SlotId(5),
            HeroId::LINA,
            SeenBy {
                radiant: true,
                dire: true,
            },
        );
        dire_fountain.kind = UnitKind::Fountain;
        dire_fountain.hero = None;
        dire_fountain.owner = None;
        dire_fountain.pos = Vec2::from_ints(14000, 14000);

        let own_pos = own_hero.pos;
        let view = WorldView {
            tick: 50,
            viewer: None,
            units: vec![own_hero, enemy_real, enemy_ill, enemy_fog, dire_fountain],
            players: vec![
                test_player(SlotId(0), Team::Radiant, HeroId::PUDGE, own_id),
                test_player(SlotId(5), Team::Dire, HeroId::LINA, enemy_id),
                test_player(SlotId(6), Team::Dire, HeroId::SLARK, enemy_fog_id),
            ],
            order_delays: vec![
                OrderDelayView {
                    slot: SlotId(0),
                    ticks: 1,
                    settled: None,
                },
                OrderDelayView {
                    slot: SlotId(5),
                    ticks: 2,
                    settled: None,
                },
            ],
            stock: vec![
                StockView {
                    team: Team::Radiant,
                    item: ItemId::OBSERVER_WARD,
                    left: 2,
                    max: 4,
                    restock_left: 100,
                },
                StockView {
                    team: Team::Dire,
                    item: ItemId::OBSERVER_WARD,
                    left: 1,
                    max: 4,
                    restock_left: 50,
                },
            ],
            glyphs: vec![
                GlyphView {
                    team: Team::Radiant,
                    active_for: 0,
                    ready_after: Some(0),
                    charges: Some(1),
                },
                GlyphView {
                    team: Team::Dire,
                    active_for: 0,
                    ready_after: Some(900),
                    charges: Some(0),
                },
            ],
            talents: vec![
                TalentView {
                    slot: SlotId(0),
                    learned: Talents::default(),
                    attribute_bonus: 0,
                    may_learn: Some(Talents::default()),
                    may_learn_attribute_bonus: Some(false),
                },
                TalentView {
                    slot: SlotId(5),
                    learned: Talents::default(),
                    attribute_bonus: 0,
                    may_learn: Some(Talents::default()),
                    may_learn_attribute_bonus: Some(false),
                },
                TalentView {
                    slot: SlotId(6),
                    learned: Talents::default(),
                    attribute_bonus: 0,
                    may_learn: Some(Talents::default()),
                    may_learn_attribute_bonus: Some(false),
                },
            ],
            aggro: vec![AggroView {
                unit: enemy_id,
                target: Some(own_id),
                swing: Some(SwingView {
                    target: own_id,
                    strike_in: 4,
                }),
                returning: false,
                held_for: Some(5),
                draw_wait: Some(15),
                engaged: true,
                aggressive: false,
                chasing: false,
            }],
            tethers: vec![TetherView {
                id: EntityId {
                    idx: 90,
                    generation: 1,
                },
                inflictor: Inflictor::Ability(AbilityId::MEAT_HOOK),
                viewer: Team::Dire,
                source: Some(enemy_id),
                head: None,
                spans: Vec::new(),
            }],
            lairs: vec![LairView {
                lair: 0,
                fell_at: Some(10),
                alive_known_by: SeenBy {
                    radiant: true,
                    dire: true,
                },
                falls: 1,
                predicted_respawn_at: Some(5000),
            }],
            predicted_power_rune: Some(Vec2::from_ints(9000, 9000)),
            teleports: vec![TeleportView {
                slot: SlotId(6),
                team: Team::Dire,
                building: fountain_id,
                destination: Vec2::from_ints(14000, 14000),
                ticks_left: 60,
                ticks_total: 90,
            }],
            ground_zones: vec![
                GroundZoneView {
                    id: 0,
                    ability: AbilityId::MACROPYRE,
                    team: Team::Dire,
                    center: Vec2::from_ints(14000, 14000),
                    radius: 260,
                    remaining_ticks: 100,
                    formation_ticks: 0,
                },
                GroundZoneView {
                    id: 1,
                    ability: AbilityId::MACROPYRE,
                    team: Team::Dire,
                    center: own_pos,
                    radius: 260,
                    remaining_ticks: 100,
                    formation_ticks: 0,
                },
                GroundZoneView {
                    id: 2,
                    ability: AbilityId::MACROPYRE,
                    team: Team::Radiant,
                    center: own_pos,
                    radius: 260,
                    remaining_ticks: 75,
                    formation_ticks: 0,
                },
            ],
            time_of_day_override: Some(dotaoss_proto::TimeOfDayOverride::Night),
            ..Default::default()
        };

        let rad = project_view_for_team(&view, Team::Radiant, None);
        assert_eq!(rad.viewer, Some(Team::Radiant));
        assert!(rad.unit(enemy_fog_id).is_none());

        let own = rad.unit(own_id).unwrap();
        assert_eq!(own.effects.len(), 1);
        assert_eq!(own.effects[0].id, EffectId::ILLUSION);
        assert_eq!(own.effects[0].caster, None);
        assert_eq!(own.abilities[0].cooldown_left, 150);
        assert_eq!(own.items[0].as_ref().unwrap().cooldown_left, 120);
        assert_eq!(own.items[0].as_ref().unwrap().mute_left, 90);
        assert_eq!(own.cast_rates, Some((8500, 10000)));
        assert_eq!(
            own.vision_grant,
            Some((Team::Radiant, Fixed::from_int(300)))
        );

        assert!(own.vision_radius.is_some());
        assert_eq!(own.true_sight_radius, Some(Fixed::from_int(500)));
        assert_eq!(own.controllable_by, Some(1));
        assert_eq!(
            own.statuses.bits & StatusFlags::PRIVATE,
            StatusFlags::PRIVATE
        );
        assert!(own.abilities[0].level.is_some());
        assert_eq!(own.neutral, Some(neutral));
        assert_eq!(own.items[0].unwrap().rune, Some(rune));
        assert_eq!(rad.player(SlotId(0)).unwrap().reliable_gold, Some(350));
        assert_eq!(rad.player(SlotId(5)).unwrap().reliable_gold, None);
        assert!(rad.player(SlotId(5)).unwrap().abandoned);
        assert_eq!(rad.time_of_day_override, view.time_of_day_override);

        let enemy = rad.unit(enemy_id).unwrap();
        assert_eq!(
            (
                enemy.vision_radius,
                enemy.true_sight_radius,
                enemy.controllable_by
            ),
            (None, None, None)
        );
        assert_eq!(
            enemy.statuses.bits & (StatusFlags::MUTED | StatusFlags::PRIVATE),
            StatusFlags::MUTED
        );
        let mut disclosed = neutral;
        dotaoss_core::redact_neutral_runtime(&mut disclosed);
        assert_eq!(enemy.neutral, Some(disclosed));
        assert_eq!(rad.unit(enemy_ill_id).unwrap().neutral, Some(disclosed));
        assert_eq!(
            enemy.items[0].unwrap().rune,
            Some(dotaoss_proto::StoredRune {
                ticks_left: None,
                ..rune
            })
        );
        assert_eq!(
            (
                enemy.abilities[0].level,
                enemy.abilities[0].mana_cost,
                enemy.abilities[0].range
            ),
            (None, None, None)
        );
        assert_eq!(enemy.abilities[0].cooldown_left, 0);
        assert_eq!(enemy.abilities[0].learnable, None);
        assert_eq!(enemy.abilities[0].charges, 0);
        assert_eq!(enemy.abilities[0].charge_restore_left, 0);
        assert_eq!(enemy.items[0].as_ref().unwrap().cooldown_left, 0);
        assert_eq!(enemy.items[0].as_ref().unwrap().mute_left, 0);
        assert_eq!(enemy.town_portal.as_ref().unwrap().cooldown_left, 0);
        assert_eq!(enemy.town_portal.as_ref().unwrap().mute_left, 0);
        assert_eq!(enemy.cast, None);
        assert_eq!(enemy.cast_rates, None);
        assert_eq!(enemy.vision_grant, None);

        // Enemy illusion tag stripped & PlayerView::unit withheld while same-side illusion is live.
        assert!(rad.unit(enemy_ill_id).unwrap().effects.is_empty());
        assert_eq!(rad.player(SlotId(5)).unwrap().unit, None);
        assert_eq!(rad.player(SlotId(6)).unwrap().unit, None);
        assert_eq!(rad.player(SlotId(6)).unwrap().seen_at, None);

        assert_eq!(rad.order_delays.len(), 1);
        assert_eq!(rad.stock.len(), 1);
        assert_eq!(rad.glyphs[1].ready_after, None);
        assert_eq!(rad.glyphs[1].charges, None);
        assert_eq!(
            rad.talents
                .iter()
                .map(|entry| entry.slot)
                .collect::<Vec<_>>(),
            [SlotId(0)]
        );
        // The enemy hero swings at a unit of Radiant: its target is told, its windup and wait are not.
        let [foe] = rad.aggro.as_slice() else {
            panic!("one aggro entry, the enemy hero's: {:?}", rad.aggro);
        };
        assert_eq!(foe.unit, enemy_id);
        assert_eq!(foe.target, Some(own_id));
        assert!(foe.engaged);
        assert_eq!(foe.swing, None);
        assert_eq!(foe.draw_wait, None);
        // Walking up to it, the target stays its own side's.
        let mut walking = view.clone();
        walking.aggro[0].engaged = false;
        let rad_walking = project_view_for_team(&walking, Team::Radiant, None);
        assert!(rad_walking.aggro.is_empty());
        // How it carries itself is on the unit, told with it, though what it walks toward is not; and a hero in
        // the fog tells nothing of it.
        let mut posing = walking.clone();
        posing.aggro[0].aggressive = true;
        posing.aggro[0].chasing = true;
        posing.aggro.push(AggroView {
            unit: enemy_fog_id,
            target: None,
            swing: None,
            returning: false,
            held_for: None,
            draw_wait: None,
            engaged: false,
            aggressive: true,
            chasing: true,
        });
        let rad_posing = project_view_for_team(&posing, Team::Radiant, None);
        let [posing_foe] = rad_posing.aggro.as_slice() else {
            panic!("the enemy in sight alone: {:?}", rad_posing.aggro);
        };
        assert_eq!(
            (
                posing_foe.unit,
                posing_foe.target,
                posing_foe.aggressive,
                posing_foe.chasing
            ),
            (enemy_id, None, true, true)
        );
        assert!(rad.tethers.is_empty());
        assert!(!rad.lairs[0].alive_known_by.dire);
        assert!(rad.lairs[0].alive_known_by.radiant);
        assert_eq!(rad.lairs[0].predicted_respawn_at, None);
        assert_eq!(rad.predicted_power_rune, None);
        assert!(rad.teleports.is_empty());
        assert_eq!(rad.ground_zones.len(), 2);
        assert_eq!(rad.ground_zones[0].id, 0);
        assert_eq!(rad.ground_zones[0].team, Team::Radiant);
        assert_eq!(
            rad.ground_zones[0].remaining_ticks, 75,
            "allied ground zone sorts first with viewer priority and preserves remaining_ticks"
        );
        assert_eq!(rad.ground_zones[1].id, 1);
        assert_eq!(rad.ground_zones[1].team, Team::Dire);
        assert_eq!(
            rad.ground_zones[1].remaining_ticks, 0,
            "visible enemy ground zone sorts after own-side zone and redacts remaining_ticks"
        );

        // Event filtering keeps own Scan and strips enemy Scan.
        let evs = ServerMsg::Events {
            tick: 50,
            events: vec![
                EventKind::Scan {
                    team: Team::Radiant,
                    charges: 1,
                    next_charge_in: None,
                    radars: Vec::new(),
                },
                EventKind::Scan {
                    team: Team::Dire,
                    charges: 0,
                    next_charge_in: Some(300),
                    radars: Vec::new(),
                },
                EventKind::BossFell {
                    objective: dotaoss_proto::ObjectiveKind::Roshan,
                    team: Some(Team::Dire),
                    killer: Some(entity(30)),
                },
            ],
        };
        let Some(ServerMsg::Events { events, .. }) =
            project_msg_for_team_with_view(&evs, None, Team::Radiant)
        else {
            panic!("expected Events");
        };
        assert_eq!(events.len(), 2);
        assert!(matches!(
            events[0],
            EventKind::Scan {
                team: Team::Radiant,
                ..
            }
        ));
        assert_eq!(
            events[1],
            EventKind::BossFell {
                objective: dotaoss_proto::ObjectiveKind::Roshan,
                team: Some(Team::Dire),
                killer: None,
            }
        );
    }

    #[test]
    fn project_view_and_events_enforce_truesight_immune_sighted_objectives_and_event_fow() {
        use dotaoss_proto::{
            GatheringView, GoldAward, GoldAwardKind, NeutralCraftingView, Order, SkippedTick,
            SlotOrder, Target,
        };

        let own_id = EntityId {
            idx: 1,
            generation: 1,
        };
        let enemy_vis_id = EntityId {
            idx: 2,
            generation: 1,
        };
        let enemy_fog_id = EntityId {
            idx: 3,
            generation: 1,
        };
        let slark_sd_id = EntityId {
            idx: 4,
            generation: 1,
        };
        let gate_id = EntityId {
            idx: 5,
            generation: 1,
        };
        let shrine_id = EntityId {
            idx: 6,
            generation: 1,
        };

        let mut own = test_hero(
            own_id,
            Team::Radiant,
            SlotId(0),
            HeroId::PUDGE,
            SeenBy {
                radiant: true,
                dire: true,
            },
        );
        own.effects = vec![EffectView {
            effective_controls: 0,
            id: EffectId::NAGA_EELSKIN,
            ticks_left: None,
            stacks: None,
            caster: Some(enemy_vis_id),
            inflictor: None,
            ticks_total: None,
        }];

        let mut enemy_vis = test_hero(
            enemy_vis_id,
            Team::Dire,
            SlotId(5),
            HeroId::NAGA_SIREN,
            SeenBy {
                radiant: true,
                dire: true,
            },
        );
        enemy_vis.effects.clear();

        let enemy_fog = test_hero(
            enemy_fog_id,
            Team::Dire,
            SlotId(6),
            HeroId::LINA,
            SeenBy {
                radiant: false,
                dire: true,
            },
        );

        // Even if `seen_by` were accidentally true, an enemy wearing SHADOW_DANCE must be hidden.
        let mut slark_sd = test_hero(
            slark_sd_id,
            Team::Dire,
            SlotId(7),
            HeroId::SLARK,
            SeenBy {
                radiant: true,
                dire: true,
            },
        );
        slark_sd.effects = vec![EffectView {
            effective_controls: 0,
            id: EffectId::SHADOW_DANCE,
            ticks_left: Some(90),
            stacks: None,
            caster: Some(slark_sd_id),
            inflictor: None,
            ticks_total: Some(120),
        }];

        let mut far_gate = test_hero(
            gate_id,
            Team::Neutral,
            SlotId(0),
            HeroId::PUDGE,
            SeenBy {
                radiant: true,
                dire: true,
            },
        );
        far_gate.kind = UnitKind::TwinGate;
        far_gate.hero = None;
        far_gate.owner = None;
        far_gate.pos = Vec2::from_ints(14000, 14000);
        far_gate.effects = vec![EffectView {
            effective_controls: 0,
            id: EffectId::TWIN_GATE_ACTIVE,
            ticks_left: Some(60),
            stacks: None,
            caster: None,
            inflictor: None,
            ticks_total: Some(90),
        }];

        let mut far_shrine = far_gate.clone();
        far_shrine.id = shrine_id;
        far_shrine.kind = UnitKind::Shrine;
        far_shrine.effects.clear();
        far_shrine.gathering = Some(GatheringView {
            side: Team::Dire,
            progress: 1,
            ticks: 10,
        });

        let raw_events = vec![
            EventKind::ItemBought {
                slot: SlotId(0),
                item: ItemId::BLINK_DAGGER,
            },
            EventKind::ItemBought {
                slot: SlotId(5),
                item: ItemId::BLINK_DAGGER,
            },
            EventKind::NeutralCrafting(Box::new(NeutralCraftingView {
                slot: SlotId(5),
                madstone: 5,
                madstone_cap: Some(10),
                crafted_tier: 1,
                recrafts: 0,
                offer_tier: None,
                craft_cost: None,
                artifacts: Vec::new(),
                enchantments: Vec::new(),
            })),
            EventKind::AbilityCast {
                caster: enemy_fog_id,
                ability: AbilityId::LAGUNA_BLADE,
                point: None,
                target: None,
                facing: None,
                level: None,
                audience: None,
            },
            EventKind::Died {
                unit: enemy_vis_id,
                killer: Some(own_id),
                denied: false,
                gold: 0,
                bounty: Some(250),
                assists: 0,
                awards: Some(Box::new(vec![
                    GoldAward {
                        recipient: SlotId(0),
                        team: Team::Radiant,
                        kind: GoldAwardKind::KillBounty,
                        amount: 250,
                        gross: 250,
                    },
                    GoldAward {
                        recipient: SlotId(5),
                        team: Team::Dire,
                        kind: GoldAwardKind::AssistGold,
                        amount: 50,
                        gross: 50,
                    },
                ])),
                credited_hero: Some(Box::new(own_id)),
                bounty_gross: None,
            },
        ];

        let view = WorldView {
            tick: 100,
            viewer: None,
            units: vec![own, enemy_vis, enemy_fog, slark_sd, far_gate, far_shrine],
            players: vec![
                test_player(SlotId(0), Team::Radiant, HeroId::PUDGE, own_id),
                test_player(SlotId(5), Team::Dire, HeroId::NAGA_SIREN, enemy_vis_id),
                test_player(SlotId(6), Team::Dire, HeroId::LINA, enemy_fog_id),
                test_player(SlotId(7), Team::Dire, HeroId::SLARK, slark_sd_id),
            ],
            skipped_ticks: vec![SkippedTick {
                tick: 99,
                events: raw_events.clone(),
            }],
            ..Default::default()
        };

        let rad = project_view_for_team(&view, Team::Radiant, None);
        assert!(
            rad.unit(slark_sd_id).is_none(),
            "TRUESIGHT_IMMUNE enemy wearing SHADOW_DANCE must be hidden"
        );
        assert_eq!(
            rad.unit(own_id).unwrap().effects[0].caster,
            None,
            "enemy NAGA_EELSKIN caster must be scrubbed"
        );
        assert!(
            rad.unit(gate_id).unwrap().effects.is_empty(),
            "sighted_only TWIN_GATE_FX must be stripped outside own vision"
        );
        assert_eq!(
            rad.unit(shrine_id).unwrap().gathering,
            None,
            "unsighted Shrine gathering must be stripped"
        );

        let check_events = |evs: &[EventKind]| {
            assert!(evs.iter().any(|e| matches!(
                e,
                EventKind::ItemBought {
                    slot: SlotId(0),
                    ..
                }
            )));
            assert!(
                !evs.iter().any(|e| matches!(
                    e,
                    EventKind::ItemBought {
                        slot: SlotId(5),
                        ..
                    }
                )),
                "enemy ItemBought must be stripped"
            );
            assert!(
                !evs.iter()
                    .any(|e| matches!(e, EventKind::NeutralCrafting(_))),
                "enemy NeutralCrafting must be stripped"
            );
            assert!(
                !evs.iter()
                    .any(|e| matches!(e, EventKind::AbilityCast { .. })),
                "fogged enemy AbilityCast must be stripped"
            );
            let died = evs
                .iter()
                .find(|e| matches!(e, EventKind::Died { .. }))
                .expect("Died preserved");
            if let EventKind::Died { awards, .. } = died {
                let awards = awards.as_ref().expect("own award kept");
                assert_eq!(awards.len(), 1);
                assert_eq!(awards[0].team, Team::Radiant);
            }
        };

        check_events(&rad.skipped_ticks[0].events);
        let projected_evs = project_events_for_team(&raw_events, &rad, Team::Radiant);
        check_events(&projected_evs);

        let orders_msg = ServerMsg::Orders {
            tick: 100,
            orders: vec![
                SlotOrder {
                    slot: SlotId(0),
                    unit: None,
                    order: Order::Move {
                        target: Target::None,
                    },
                    queue: false,
                },
                SlotOrder {
                    slot: SlotId(5),
                    unit: None,
                    order: Order::Move {
                        target: Target::None,
                    },
                    queue: false,
                },
            ],
        };
        let Some(ServerMsg::Orders { orders, .. }) =
            project_msg_for_team_with_view(&orders_msg, Some(&rad), Team::Radiant)
        else {
            panic!("expected Orders");
        };
        assert_eq!(orders.len(), 1);
        assert_eq!(orders[0].slot, SlotId(0));
    }

    #[test]
    fn project_closes_smoke_blur_mischief_neutral_active_nonhero_died_tp_pools_and_none_view() {
        use dotaoss_proto::{Order, PoolView, SlotOrder, Target};

        let own_id = EntityId {
            idx: 1,
            generation: 1,
        };
        let pa_blur_id = EntityId {
            idx: 2,
            generation: 1,
        };
        let smoked_id = EntityId {
            idx: 3,
            generation: 1,
        };
        let mk_id = EntityId {
            idx: 4,
            generation: 1,
        };
        let fog_creep_id = EntityId {
            idx: 5,
            generation: 1,
        };
        let far_pool_id = EntityId {
            idx: 6,
            generation: 1,
        };

        let own = test_hero(
            own_id,
            Team::Radiant,
            SlotId(0),
            HeroId::PUDGE,
            SeenBy {
                radiant: true,
                dire: true,
            },
        );
        let mut pa = test_hero(
            pa_blur_id,
            Team::Dire,
            SlotId(5),
            HeroId::PHANTOM_ASSASSIN,
            SeenBy {
                radiant: true,
                dire: true,
            },
        );
        pa.effects = vec![EffectView {
            effective_controls: 0,
            id: EffectId::BLUR_ACTIVE,
            ticks_left: Some(60),
            stacks: None,
            caster: Some(pa_blur_id),
            inflictor: None,
            ticks_total: Some(60),
        }];
        let mut smoked = test_hero(
            smoked_id,
            Team::Dire,
            SlotId(6),
            HeroId::LINA,
            SeenBy {
                radiant: true,
                dire: true,
            },
        );
        smoked.effects = vec![EffectView {
            effective_controls: 0,
            id: EffectId::RUNE_DISGUISE,
            ticks_left: Some(60),
            stacks: None,
            caster: Some(smoked_id),
            inflictor: None,
            ticks_total: Some(60),
        }];
        let mut mk = test_hero(
            mk_id,
            Team::Dire,
            SlotId(7),
            HeroId::MONKEY_KING,
            SeenBy {
                radiant: true,
                dire: true,
            },
        );
        mk.effects = vec![EffectView {
            effective_controls: 0,
            id: EffectId::MISCHIEF_TRANSFORM,
            ticks_left: None,
            stacks: None,
            caster: Some(mk_id),
            inflictor: None,
            ticks_total: None,
        }];
        let mut fog_creep = test_hero(
            fog_creep_id,
            Team::Dire,
            SlotId(5),
            HeroId::LINA,
            SeenBy {
                radiant: false,
                dire: true,
            },
        );
        fog_creep.kind = UnitKind::CreepMelee;
        fog_creep.hero = None;
        fog_creep.owner = None;
        fog_creep.pos = Vec2::from_ints(14000, 14000);
        let mut far_pool = fog_creep.clone();
        far_pool.id = far_pool_id;
        far_pool.kind = UnitKind::LotusPool;
        far_pool.team = Team::Neutral;
        far_pool.seen_by = Some(SeenBy {
            radiant: true,
            dire: true,
        });

        let view = WorldView {
            tick: 120,
            viewer: None,
            units: vec![own, pa, smoked, mk, fog_creep, far_pool],
            players: vec![
                test_player(SlotId(0), Team::Radiant, HeroId::PUDGE, own_id),
                test_player(SlotId(5), Team::Dire, HeroId::PHANTOM_ASSASSIN, pa_blur_id),
                test_player(SlotId(6), Team::Dire, HeroId::LINA, smoked_id),
                test_player(SlotId(7), Team::Dire, HeroId::MONKEY_KING, mk_id),
            ],
            pools: vec![PoolView {
                id: far_pool_id,
                tier: dotaoss_proto::LotusTier::Healing,
                lotuses: 3,
                next_in: Some(100),
            }],
            ..Default::default()
        };

        let rad = project_view_for_team(&view, Team::Radiant, None);
        assert!(rad.unit(pa_blur_id).is_none(), "PA Blur must be hidden");
        assert!(
            rad.unit(smoked_id).is_none(),
            "Smoke of Deceit must be hidden"
        );
        let mk_view = rad.unit(mk_id).expect("disguised MK visible");
        assert_eq!(
            mk_view.hero, None,
            "Mischief must disguise MK hero identity"
        );
        assert_eq!(
            rad.player(SlotId(7)).unwrap().unit,
            None,
            "Mischief hides pl.unit"
        );
        assert_eq!(
            rad.pools[0].lotuses, 0,
            "fogged LotusPool must not leak lotus count"
        );

        let evs = vec![
            EventKind::Died {
                unit: fog_creep_id,
                killer: None,
                denied: false,
                gold: 0,
                bounty: Some(40),
                assists: 0,
                awards: None,
                credited_hero: None,
                bounty_gross: None,
            },
            EventKind::Teleported {
                slot: SlotId(6),
                landed: true,
            },
            EventKind::LotusPlucked {
                pool: far_pool_id,
                unit: Some(smoked_id),
                tier: dotaoss_proto::LotusTier::Healing,
            },
        ];
        let projected = project_events_for_team(&evs, &view, Team::Radiant);
        assert!(
            projected.iter().all(|e| !matches!(
                e,
                EventKind::Died { unit, .. } if *unit == fog_creep_id
            )),
            "fogged non-hero Died must be stripped"
        );
        assert!(
            projected
                .iter()
                .all(|e| !matches!(e, EventKind::Teleported { .. })),
            "fogged enemy Teleported must be stripped"
        );
        assert!(
            projected
                .iter()
                .all(|e| !matches!(e, EventKind::LotusPlucked { .. })),
            "fogged LotusPlucked must be stripped"
        );

        // view == None must fail closed for Orders and enemy Events!
        let ord_msg = ServerMsg::Orders {
            tick: 120,
            orders: vec![SlotOrder {
                slot: SlotId(5),
                unit: None,
                order: Order::Move {
                    target: Target::None,
                },
                queue: false,
            }],
        };
        let Some(ServerMsg::Orders { orders, .. }) =
            project_msg_for_team_with_view(&ord_msg, None, Team::Radiant)
        else {
            panic!("expected Orders");
        };
        assert!(orders.is_empty(), "view == None must not leak enemy Orders");
    }

    #[test]
    fn team_projector_freezes_fogged_level_forest_pools_masks_illusions_and_remaps_ids() {
        use dotaoss_core::{CellGrid, rules};
        use dotaoss_proto::{
            MapId, MatchInfo, ObjectiveSet, Pick, PoolView, RulePreset, RuneSet, TickMode,
        };

        // Build MatchInfo with cliff (east half tier 2) and 2 static trees (one visible on low
        // ground, one behind cliff on high ground).
        let mut cells = vec![0x80u8; rules::GRID_CELLS * rules::GRID_CELLS];
        for y in 0..rules::GRID_CELLS {
            for x in (rules::GRID_CELLS / 2)..rules::GRID_CELLS {
                cells[y * rules::GRID_CELLS + x] = 0x82;
            }
        }
        let mut rle = Vec::new();
        let mut i = 0;
        while i < cells.len() {
            let v = cells[i];
            let mut run = 1u16;
            while i + usize::from(run) < cells.len()
                && cells[i + usize::from(run)] == v
                && run < u16::MAX
            {
                run += 1;
            }
            rle.push((run, v));
            i += usize::from(run);
        }
        let low_pos = CellGrid::cell_center((rules::GRID_CELLS / 2 - 2, rules::GRID_CELLS / 2));
        let high_pos = CellGrid::cell_center((rules::GRID_CELLS / 2 + 2, rules::GRID_CELLS / 2));
        let info = MatchInfo {
            match_id: 42,
            map: MapId(0),
            tick_rate: 30,
            trees: vec![low_pos, high_pos],
            terrain_cells: rules::GRID_CELLS as u32,
            terrain_rle: rle,
            opaque_cells: Vec::new(),
            mode: TickMode::Lockstep,
            picks: vec![
                Pick {
                    slot: SlotId(0),
                    team: Team::Radiant,
                    hero: HeroId::PUDGE,
                },
                Pick {
                    slot: SlotId(1),
                    team: Team::Dire,
                    hero: HeroId::LINA,
                },
            ],
            shop: Vec::new(),
            fountains: [Vec2::ZERO; 2],
            secret_shops: Vec::new(),
            neutral_items: false,
            cheats: false,
            catalogue: dotaoss_core::Catalogue::FULL.prefix(),
            rules: dotaoss_proto::MatchRules {
                pregame_ticks: 0,
                shop_range: 0,
                objectives: ObjectiveSet::NONE,
                runes: RuneSet::NONE,
                universal_shop: false,
                ..dotaoss_core::rules_for(MapId(0), RulePreset::SoloMid)
            },
        };
        let mut proj = TeamProjector::new(Team::Radiant);
        assert!(proj.project_msg(&ServerMsg::MatchStart { info }).is_some());

        let own_raw = EntityId {
            idx: 100,
            generation: 2,
        };
        let enemy_raw = EntityId {
            idx: 200,
            generation: 3,
        };
        let enemy_ill_raw = EntityId {
            idx: 201,
            generation: 3,
        };
        let pool_raw = EntityId {
            idx: 300,
            generation: 1,
        };

        let mut own = test_hero(
            own_raw,
            Team::Radiant,
            SlotId(0),
            HeroId::PUDGE,
            SeenBy {
                radiant: true,
                dire: false,
            },
        );
        own.pos = low_pos;
        own.effects.clear();
        own.cast = None;
        let mut enemy_fog = test_hero(
            enemy_raw,
            Team::Dire,
            SlotId(1),
            HeroId::LINA,
            SeenBy {
                radiant: false,
                dire: true,
            },
        );
        enemy_fog.pos = high_pos;
        enemy_fog.level = 5;
        enemy_fog.effects.clear();
        enemy_fog.cast = None;
        let mut pool_u = enemy_fog.clone();
        pool_u.id = pool_raw;
        pool_u.kind = UnitKind::LotusPool;
        pool_u.team = Team::Neutral;
        pool_u.hero = None;
        pool_u.owner = None;
        pool_u.seen_by = Some(SeenBy {
            radiant: true,
            dire: true,
        });

        let mut pl0 = test_player(SlotId(0), Team::Radiant, HeroId::PUDGE, own_raw);
        pl0.level = 1;
        let mut pl1 = test_player(SlotId(1), Team::Dire, HeroId::LINA, enemy_raw);
        pl1.level = 5;

        // Tick 1: enemy is unseen in fog on high ground; both trees are felled and high tree planted.
        // High-ground tree & pool are behind the cliff despite being within 1800 circle radius!
        let snap1 = WorldView {
            tick: 1,
            viewer: None,
            units: vec![own.clone(), enemy_fog.clone(), pool_u.clone()],
            players: vec![pl0.clone(), pl1.clone()],
            felled_trees: vec![0, 1],
            planted_trees: vec![low_pos, high_pos],
            pools: vec![PoolView {
                id: pool_raw,
                tier: dotaoss_proto::LotusTier::Healing,
                lotuses: 4,
                next_in: Some(100),
            }],
            ..Default::default()
        };
        let msg1 = proj
            .project_msg(&ServerMsg::Snapshot { view: snap1 })
            .expect("projected snapshot");
        let ServerMsg::Snapshot { view: v1 } = &msg1 else {
            panic!("expected Snapshot");
        };
        assert_eq!(
            v1.felled_trees,
            vec![0],
            "high-ground felled tree behind cliff must not leak"
        );
        assert_eq!(
            v1.planted_trees,
            vec![low_pos],
            "high-ground planted tree behind cliff must not leak"
        );
        assert_eq!(
            v1.pools[0].lotuses, 0,
            "high-ground pool behind cliff must not leak lotuses"
        );
        let dire_pl1 = v1.player(SlotId(1)).unwrap();
        assert_eq!(dire_pl1.level, 1, "unseen enemy level must stay 1");
        assert_eq!(
            dire_pl1.seen_at, None,
            "never-seen enemy seen_at must be None"
        );
        // Every surviving entity ID must be remapped to generation 0!
        assert!(
            v1.units
                .iter()
                .all(|u| u.id.generation == 0 && u.id != own_raw)
        );
        assert_eq!(
            proj.project_msg(&ServerMsg::Events {
                tick: 1,
                events: Vec::new()
            }),
            Some(ServerMsg::Events {
                tick: 1,
                events: Vec::new()
            }),
        );

        // Tick 2: enemy hero + illusion appear on low ground; illusion wears real hero's sheet (level 7).
        let mut enemy_vis = enemy_fog.clone();
        enemy_vis.pos = low_pos;
        enemy_vis.level = 7;
        enemy_vis.seen_by = Some(SeenBy {
            radiant: true,
            dire: true,
        });
        let mut enemy_ill = test_hero(
            enemy_ill_raw,
            Team::Dire,
            SlotId(1),
            HeroId::LINA,
            SeenBy {
                radiant: true,
                dire: true,
            },
        );
        enemy_ill.pos = low_pos;
        enemy_ill.level = 4; // stale spawn level -> wear_sheet must copy visible real hero's level 7!
        enemy_ill.cast = None;
        enemy_ill.effects.push(EffectView {
            effective_controls: 0,
            id: EffectId::TIMED_LIFE,
            ticks_left: Some(137),
            ticks_total: Some(180),
            stacks: None,
            caster: None,
            inflictor: Some(Inflictor::Item(ItemId(221))),
        });
        pl1.level = 7;
        let snap2 = WorldView {
            tick: 2,
            viewer: None,
            units: vec![own.clone(), enemy_vis, enemy_ill, pool_u.clone()],
            players: vec![pl0.clone(), pl1.clone()],
            ..Default::default()
        };
        let msg2 = proj
            .project_msg(&ServerMsg::Snapshot { view: snap2 })
            .expect("projected snapshot");
        let ServerMsg::Snapshot { view: v2 } = &msg2 else {
            panic!("expected Snapshot");
        };
        assert_eq!(v2.player(SlotId(1)).unwrap().level, 7);
        assert_eq!(v2.player(SlotId(1)).unwrap().seen_at, Some(2));
        assert_eq!(
            v2.player(SlotId(1)).unwrap().unit,
            None,
            "illusion masks pl.unit"
        );
        let ill_remapped = proj.remapped_id(enemy_ill_raw).expect("remapped illusion");
        assert_eq!(
            v2.unit(ill_remapped).unwrap().level,
            7,
            "wear_sheet must mask visible enemy illusion with real hero's sheet"
        );
        let illusion = v2.unit(ill_remapped).unwrap();
        assert!(!illusion.is_illusion);
        assert!(
            illusion
                .effects
                .iter()
                .all(|effect| effect.id != EffectId::TIMED_LIFE)
        );
        assert_eq!(
            proj.project_msg(&ServerMsg::Events {
                tick: 2,
                events: Vec::new()
            }),
            Some(ServerMsg::Events {
                tick: 2,
                events: Vec::new()
            }),
        );

        // At the first bloom the enemy returns to fog and levels up to 9.
        // Its level stays frozen at 7 while the fogged lotus count gains one.
        enemy_fog.level = 9;
        pl1.level = 9;
        let snap3 = WorldView {
            tick: dotaoss_core::POOL_GROWTH.first,
            viewer: None,
            units: vec![own, enemy_fog, pool_u],
            players: vec![pl0, pl1],
            pools: vec![PoolView {
                id: pool_raw,
                tier: dotaoss_proto::LotusTier::Healing,
                lotuses: 5,
                next_in: Some(100),
            }],
            ..Default::default()
        };
        let msg3 = proj
            .project_msg(&ServerMsg::Snapshot { view: snap3 })
            .expect("projected snapshot");
        let ServerMsg::Snapshot { view: v3 } = &msg3 else {
            panic!("expected Snapshot");
        };
        assert_eq!(
            v3.player(SlotId(1)).unwrap().level,
            7,
            "fogged enemy level must stay frozen at last seen level"
        );
        assert_eq!(v3.player(SlotId(1)).unwrap().seen_at, Some(2));
        assert_eq!(v3.pools[0].lotuses, 1, "only the scheduled bloom is known");
        assert_eq!(v3.pools[0].next_in, Some(dotaoss_core::POOL_GROWTH.period));
    }

    #[test]
    fn enemy_teleport_to_fogged_enemy_tower_is_hidden_in_view_and_events() {
        let own_id = EntityId {
            idx: 1,
            generation: 1,
        };
        let enemy_id = EntityId {
            idx: 2,
            generation: 1,
        };
        let tower_id = EntityId {
            idx: 3,
            generation: 1,
        };
        let ward_id = EntityId {
            idx: 4,
            generation: 1,
        };

        let mut own = test_hero(
            own_id,
            Team::Radiant,
            SlotId(0),
            HeroId::PUDGE,
            SeenBy {
                radiant: true,
                dire: false,
            },
        );
        own.pos = Vec2::from_ints(2000, 2000);
        own.vision_radius = Some(Fixed::from_int(1800));

        let mut enemy_fog = test_hero(
            enemy_id,
            Team::Dire,
            SlotId(5),
            HeroId::LINA,
            SeenBy {
                radiant: false,
                dire: true,
            },
        );
        enemy_fog.pos = Vec2::from_ints(14000, 14000);

        // Enemy tower is always present in `view.units` (static building on minimap),
        // even when completely inside fog of war!
        let mut dire_tower = test_hero(
            tower_id,
            Team::Dire,
            SlotId(5),
            HeroId::LINA,
            SeenBy {
                radiant: true,
                dire: true,
            },
        );
        dire_tower.kind = UnitKind::Tower;
        dire_tower.hero = None;
        dire_tower.owner = None;
        dire_tower.pos = Vec2::from_ints(13500, 13500);
        dire_tower.vision_radius = Some(Fixed::from_int(1900));

        let tp = TeleportView {
            slot: SlotId(5),
            team: Team::Dire,
            building: tower_id,
            destination: Vec2::from_ints(13400, 13400),
            ticks_left: 45,
            ticks_total: 90,
        };
        let raw_fog = WorldView {
            tick: 100,
            viewer: None,
            units: vec![own.clone(), enemy_fog.clone(), dire_tower.clone()],
            players: vec![
                test_player(SlotId(0), Team::Radiant, HeroId::PUDGE, own_id),
                test_player(SlotId(5), Team::Dire, HeroId::LINA, enemy_id),
            ],
            teleports: vec![tp],
            ..Default::default()
        };

        let mut proj = TeamProjector::new(Team::Radiant);
        let projected = proj.project_view(&raw_fog);
        assert!(
            projected.teleports.is_empty(),
            "enemy TP to a fogged enemy tower must be hidden even though the tower is in units"
        );
        let events = proj.project_events(&[EventKind::Teleported {
            slot: SlotId(5),
            landed: true,
        }]);
        assert!(
            events.is_empty(),
            "Teleported event for a fogged enemy tower TP must be stripped"
        );
        // Stateless event projector must agree.
        let stateless_ev = project_events_for_team(
            &[EventKind::Teleported {
                slot: SlotId(5),
                landed: true,
            }],
            &raw_fog,
            Team::Radiant,
        );
        assert!(
            stateless_ev.is_empty(),
            "stateless project_events_for_team must strip fogged enemy tower Teleported"
        );

        // Once Radiant has vision over the tower/landing spot (e.g. observer ward), both show.
        let mut ward = test_hero(
            ward_id,
            Team::Radiant,
            SlotId(0),
            HeroId::PUDGE,
            SeenBy {
                radiant: true,
                dire: false,
            },
        );
        ward.kind = UnitKind::Ward;
        ward.hero = None;
        ward.pos = tp.destination;
        ward.vision_radius = Some(Fixed::from_int(1600));
        let raw_seen = WorldView {
            tick: 101,
            units: vec![own, enemy_fog, dire_tower, ward],
            ..raw_fog
        };
        let projected_seen = proj.project_view(&raw_seen);
        assert_eq!(
            projected_seen.teleports.len(),
            1,
            "enemy TP to a sighted enemy tower must be visible"
        );
        let events_seen = proj.project_events(&[EventKind::Teleported {
            slot: SlotId(5),
            landed: true,
        }]);
        assert_eq!(
            events_seen.len(),
            1,
            "Teleported event for a sighted enemy tower TP must be shown"
        );

        let mut raw_ended = raw_seen;
        raw_ended.tick += 1;
        raw_ended.teleports.clear();
        assert_eq!(proj.project_view(&raw_ended).tick, raw_ended.tick);
        let cancelled = EventKind::Teleported {
            slot: SlotId(5),
            landed: false,
        };
        assert_eq!(
            proj.project_events(std::slice::from_ref(&cancelled)),
            std::slice::from_ref(&cancelled)
        );

        raw_ended.tick += 1;
        raw_ended.teleports.push(tp);
        assert_eq!(proj.project_view(&raw_ended).tick, raw_ended.tick);
        raw_ended.tick += 1;
        raw_ended.teleports.clear();
        raw_ended.units.retain(|unit| unit.id != ward_id);
        assert_eq!(proj.project_view(&raw_ended).tick, raw_ended.tick);
        assert!(
            proj.project_events(&[cancelled]).is_empty(),
            "an earlier sighting must not disclose a cancellation once the landing is fogged"
        );
    }

    #[test]
    fn fogged_lotus_grown_and_pool_next_in_and_watcher_team_capture_do_not_leak() {
        use dotaoss_proto::{LotusTier, PoolView};

        let own_id = EntityId {
            idx: 1,
            generation: 1,
        };
        let pool_id = EntityId {
            idx: 10,
            generation: 1,
        };
        let watcher_id = EntityId {
            idx: 11,
            generation: 1,
        };
        let outpost_id = EntityId {
            idx: 12,
            generation: 1,
        };

        let mut own = test_hero(
            own_id,
            Team::Radiant,
            SlotId(0),
            HeroId::PUDGE,
            SeenBy {
                radiant: true,
                dire: false,
            },
        );
        own.pos = Vec2::from_ints(1000, 1000);
        own.vision_radius = Some(Fixed::from_int(1800));

        let mut pool_u = own.clone();
        pool_u.id = pool_id;
        pool_u.kind = UnitKind::LotusPool;
        pool_u.team = Team::Neutral;
        pool_u.hero = None;
        pool_u.owner = None;
        pool_u.pos = Vec2::from_ints(1200, 1000);
        pool_u.vision_radius = Some(Fixed::ZERO);
        pool_u.vision_grant = None;
        pool_u.effects.clear();
        pool_u.seen_by = Some(SeenBy {
            radiant: true,
            dire: true,
        });

        let mut watcher_u = pool_u.clone();
        watcher_u.id = watcher_id;
        watcher_u.kind = UnitKind::Watcher;
        watcher_u.team = Team::Dire;
        watcher_u.lit_for = Some(Team::Dire);
        watcher_u.pos = Vec2::from_ints(14000, 14000);

        let mut outpost_u = pool_u.clone();
        outpost_u.id = outpost_id;
        outpost_u.kind = UnitKind::Outpost;
        outpost_u.team = Team::Dire;
        outpost_u.pos = Vec2::from_ints(14500, 14500);

        let mut proj = TeamProjector::new(Team::Radiant);

        // Tick 1: Radiant sees pool FULL (6 lotuses, next_in: None), Watcher is fogged Dire.
        let raw1 = WorldView {
            tick: 100,
            viewer: None,
            units: vec![
                own.clone(),
                pool_u.clone(),
                watcher_u.clone(),
                outpost_u.clone(),
            ],
            players: vec![test_player(SlotId(0), Team::Radiant, HeroId::PUDGE, own_id)],
            pools: vec![PoolView {
                id: pool_id,
                tier: LotusTier::Healing,
                lotuses: dotaoss_core::POOL_MAX_LOTUSES,
                next_in: None,
            }],
            ..Default::default()
        };
        let v1 = proj.project_view(&raw1);
        assert_eq!(v1.pools[0].lotuses, dotaoss_core::POOL_MAX_LOTUSES);
        assert_eq!(v1.pools[0].next_in, None);
        let sighted_grown = proj.project_events(&[EventKind::LotusGrown {
            pool: pool_id,
            tier: LotusTier::Healing,
        }]);
        assert_eq!(
            sighted_grown.len(),
            1,
            "sighted LotusGrown must be delivered to a team with vision of the pool"
        );
        let w_remapped = proj.remapped_id(watcher_id).expect("watcher mapped");
        let w_view = v1.unit(w_remapped).expect("watcher present");
        assert_eq!(
            w_view.team,
            Team::Neutral,
            "fogged enemy Watcher must not leak capturing team via UnitView::team"
        );
        assert_eq!(w_view.lit_for, None);

        // Watcher capture in fog must be stripped, while Outpost capture remains public.
        let cap_evs = proj.project_events(&[
            EventKind::Captured {
                unit: watcher_id,
                team: Team::Dire,
                by: None,
            },
            EventKind::Captured {
                unit: outpost_id,
                team: Team::Dire,
                by: None,
            },
        ]);
        assert_eq!(
            cap_evs.len(),
            1,
            "fogged enemy Watcher Captured must be stripped while Outpost Captured stays public"
        );

        // Tick 2: Radiant moves away; enemy plucks full pool in fog (5 lotuses, next_in: Some(300))
        // and later LotusGrown fires in fog.
        own.pos = Vec2::from_ints(9000, 9000);
        let raw2 = WorldView {
            tick: 101,
            viewer: None,
            units: vec![own, pool_u, watcher_u, outpost_u],
            players: vec![test_player(SlotId(0), Team::Radiant, HeroId::PUDGE, own_id)],
            pools: vec![PoolView {
                id: pool_id,
                tier: LotusTier::Healing,
                lotuses: dotaoss_core::POOL_MAX_LOTUSES - 1,
                next_in: Some(300),
            }],
            ..Default::default()
        };
        let v2 = proj.project_view(&raw2);
        assert_eq!(v2.pools[0].lotuses, dotaoss_core::POOL_MAX_LOTUSES);
        assert_eq!(
            v2.pools[0].next_in, None,
            "fogged full pool must not leak pluck via PoolView::next_in flipping to Some"
        );
        let grown = proj.project_events(&[EventKind::LotusGrown {
            pool: pool_id,
            tier: LotusTier::Healing,
        }]);
        assert!(
            grown.is_empty(),
            "fogged EventKind::LotusGrown must not leak fogged pluck on full pool"
        );
        let Some(ServerMsg::Events {
            events: none_grown, ..
        }) = project_msg_for_team_with_view(
            &ServerMsg::Events {
                tick: 101,
                events: vec![EventKind::LotusGrown {
                    pool: pool_id,
                    tier: LotusTier::Healing,
                }],
            },
            None,
            Team::Radiant,
        )
        else {
            panic!("expected Events");
        };
        assert!(
            none_grown.is_empty(),
            "view == None must fail closed on EventKind::LotusGrown"
        );
    }

    #[test]
    fn illusion_fog_and_levelup_and_handle_order_do_not_leak_real_hero() {
        let own_id = EntityId {
            idx: 1,
            generation: 1,
        };
        let real_id = EntityId {
            idx: 2,
            generation: 1,
        };
        let ill1_id = EntityId {
            idx: 500,
            generation: 2,
        };
        let ill2_id = EntityId {
            idx: 501,
            generation: 2,
        };

        let mut own = test_hero(
            own_id,
            Team::Radiant,
            SlotId(0),
            HeroId::PUDGE,
            SeenBy {
                radiant: true,
                dire: false,
            },
        );
        own.pos = Vec2::from_ints(1000, 1000);
        own.effects.clear();

        let mut real = test_hero(
            real_id,
            Team::Dire,
            SlotId(5),
            HeroId::LINA,
            SeenBy {
                radiant: true,
                dire: true,
            },
        );
        real.pos = Vec2::from_ints(1200, 1000);
        real.effects.clear();

        let mut ill1 = test_hero(
            ill1_id,
            Team::Dire,
            SlotId(5),
            HeroId::LINA,
            SeenBy {
                radiant: true,
                dire: true,
            },
        );
        ill1.pos = Vec2::from_ints(1250, 1000);
        ill1.effects.retain(|e| e.id == EffectId::ILLUSION);

        let mut ill2 = ill1.clone();
        ill2.id = ill2_id;
        ill2.pos = Vec2::from_ints(1300, 1000);

        let pl0 = test_player(SlotId(0), Team::Radiant, HeroId::PUDGE, own_id);
        let pl5 = test_player(SlotId(5), Team::Dire, HeroId::LINA, real_id);

        let mut proj = TeamProjector::new(Team::Radiant);

        // Tick 1: real + 2 illusions visible together.
        let raw1 = WorldView {
            tick: 10,
            viewer: None,
            units: vec![own.clone(), real.clone(), ill1.clone(), ill2.clone()],
            players: vec![pl0.clone(), pl5.clone()],
            ..Default::default()
        };
        let v1 = proj.project_view(&raw1);
        assert_eq!(v1.player(SlotId(5)).unwrap().unit, None);
        let real_local_t1 = proj.remapped_id(real_id).expect("real mapped");
        let ill1_local_t1 = proj.remapped_id(ill1_id).expect("ill1 mapped");
        let ill2_local_t1 = proj.remapped_id(ill2_id).expect("ill2 mapped");

        // LevelUp while disguised must emit for ALL visible bodies in the disguise group, sorted
        // by remapped handle (not only for real_id!).
        let lv_evs = proj.project_events(&[EventKind::LevelUp {
            unit: real_id,
            level: 8,
        }]);
        let lv_units: Vec<EntityId> = lv_evs
            .iter()
            .filter_map(|e| match *e {
                EventKind::LevelUp { unit, level: 8 } => Some(unit),
                _ => None,
            })
            .collect();
        let mut expected_lv = vec![real_local_t1, ill1_local_t1, ill2_local_t1];
        expected_lv.sort_unstable();
        assert_eq!(
            lv_units, expected_lv,
            "disguised enemy LevelUp must emit for every visible body in sorted remapped handle order"
        );

        // Tick 2: both illusions walk into fog while still alive in raw.units, real stays visible.
        // The real hero's local handle must not rotate when illusions merely step into fog, and
        // its seat names it as the side sees it alone.
        let mut ill1_fog = ill1.clone();
        ill1_fog.seen_by = Some(SeenBy {
            radiant: false,
            dire: true,
        });
        let mut ill2_fog = ill2.clone();
        ill2_fog.seen_by = Some(SeenBy {
            radiant: false,
            dire: true,
        });
        let raw2 = WorldView {
            tick: 11,
            viewer: None,
            units: vec![own.clone(), real.clone(), ill1_fog, ill2_fog],
            players: vec![pl0.clone(), pl5.clone()],
            ..Default::default()
        };
        let v2 = proj.project_view(&raw2);
        assert_eq!(
            v2.player(SlotId(5)).unwrap().unit,
            Some(real_local_t1),
            "pl.unit names the real hero once the side sees no illusion of it, whatever stands in fog"
        );
        assert_eq!(
            proj.remapped_id(real_id),
            Some(real_local_t1),
            "real hero handle must not rotate merely because illusions stepped into fog"
        );

        // Tick 3: Monkey King under MISCHIEF_TRANSFORM must NOT emit EventKind::LevelUp!
        let mut mk = real.clone();
        mk.hero = Some(HeroId::MONKEY_KING);
        mk.pos = own.pos + Vec2::from_ints(300, 0);
        mk.effects.push(EffectView {
            effective_controls: 0,
            id: EffectId::MISCHIEF_TRANSFORM,
            ticks_left: None,
            stacks: None,
            caster: Some(real_id),
            inflictor: None,
            ticks_total: None,
        });
        let raw3 = WorldView {
            tick: 12,
            viewer: None,
            units: vec![own.clone(), mk],
            players: vec![pl0.clone(), pl5.clone()],
            ..Default::default()
        };
        assert_eq!(proj.project_view(&raw3).tick, raw3.tick);
        let mk_lv = proj.project_events(&[EventKind::LevelUp {
            unit: real_id,
            level: 9,
        }]);
        assert!(
            mk_lv.is_empty(),
            "LevelUp must be suppressed while enemy hero is disguised by MISCHIEF_TRANSFORM"
        );

        // Across 16 independent disguise rotations, real hero (lowest raw idx=2) must NOT always
        // receive the minimum local EntityId among itself + 2 illusions (idx=500, 501).
        let mut real_was_not_min = false;
        for round in 0..16u32 {
            let r_id = EntityId {
                idx: 2,
                generation: 1,
            };
            let i1_id = EntityId {
                idx: 500 + round * 2,
                generation: 2,
            };
            let i2_id = EntityId {
                idx: 501 + round * 2,
                generation: 2,
            };
            let mut r = real.clone();
            r.id = r_id;
            let mut a = ill1.clone();
            a.id = i1_id;
            let mut b = ill2.clone();
            b.id = i2_id;
            let snap = WorldView {
                tick: 20 + round,
                viewer: None,
                units: vec![own.clone(), r, a, b],
                players: vec![
                    pl0.clone(),
                    test_player(SlotId(5), Team::Dire, HeroId::LINA, r_id),
                ],
                ..Default::default()
            };
            assert_eq!(proj.project_view(&snap).tick, snap.tick);
            let lr = proj.remapped_id(r_id).unwrap().idx;
            let la = proj.remapped_id(i1_id).unwrap().idx;
            let lb = proj.remapped_id(i2_id).unwrap().idx;
            if lr > la.min(lb) {
                real_was_not_min = true;
                break;
            }
        }
        assert!(
            real_was_not_min,
            "fresh local EntityId assignment must shuffle disguised handles, not sort by raw EntityId"
        );
    }

    #[test]
    fn fail_closed_project_events_remaps_ids_and_reflection_died_is_hidden() {
        let raw_tower = EntityId {
            idx: 777,
            generation: 4,
        };
        let mut proj = TeamProjector::new(Team::Radiant);
        // Before any snapshot, StructureDestroyed still carries an EntityId and MUST be remapped.
        let pre = proj.project_events(&[EventKind::StructureDestroyed {
            unit: raw_tower,
            team: Team::Dire,
            kind: UnitKind::Tower,
            lane: Some(0),
            tier: Some(1),
            ranged: None,
        }]);
        assert_eq!(pre.len(), 1);
        let EventKind::StructureDestroyed { unit, .. } = pre[0] else {
            panic!("expected StructureDestroyed");
        };
        assert_eq!(
            unit.generation, 0,
            "pre-snapshot project_events must still remap EntityIds to generation 0"
        );
        assert_ne!(unit, raw_tower);

        // A fogged REFLECTION_ILLUSION-only enemy hero must NOT leak as a public real hero death.
        let own_id = EntityId {
            idx: 1,
            generation: 1,
        };
        let refl_id = EntityId {
            idx: 888,
            generation: 2,
        };
        let own = test_hero(
            own_id,
            Team::Radiant,
            SlotId(0),
            HeroId::PUDGE,
            SeenBy {
                radiant: true,
                dire: false,
            },
        );
        let mut refl = test_hero(
            refl_id,
            Team::Dire,
            SlotId(5),
            HeroId::LINA,
            SeenBy {
                radiant: false,
                dire: true,
            },
        );
        refl.effects = vec![EffectView {
            effective_controls: 0,
            id: EffectId::REFLECTION_ILLUSION,
            ticks_left: Some(30),
            stacks: None,
            caster: None,
            inflictor: None,
            ticks_total: Some(150),
        }];
        let raw = WorldView {
            tick: 50,
            viewer: None,
            units: vec![own, refl],
            players: vec![test_player(SlotId(0), Team::Radiant, HeroId::PUDGE, own_id)],
            ..Default::default()
        };
        assert_eq!(proj.project_view(&raw).tick, raw.tick);
        let died = proj.project_events(&[EventKind::Died {
            unit: refl_id,
            killer: None,
            denied: false,
            gold: 0,
            bounty: None,
            assists: 0,
            awards: None,
            credited_hero: None,
            bounty_gross: None,
        }]);
        assert!(
            died.is_empty(),
            "fogged REFLECTION_ILLUSION death must not leak as a public real hero death"
        );
    }

    #[test]
    fn a1_disguised_enemy_damage_heal_and_miss_do_not_unmask_real_hero() {
        let mut proj = TeamProjector::new(Team::Radiant);
        let own_id = EntityId {
            idx: 1,
            generation: 1,
        };
        let enemy_id = EntityId {
            idx: 2,
            generation: 1,
        };
        let ill_id = EntityId {
            idx: 3,
            generation: 1,
        };
        let own = test_hero(
            own_id,
            Team::Radiant,
            SlotId(0),
            HeroId::PUDGE,
            SeenBy {
                radiant: true,
                dire: true,
            },
        );
        let mut enemy_real = test_hero(
            enemy_id,
            Team::Dire,
            SlotId(5),
            HeroId::LINA,
            SeenBy {
                radiant: true,
                dire: true,
            },
        );
        enemy_real.effects.clear();
        let enemy_ill = test_hero(
            ill_id,
            Team::Dire,
            SlotId(5),
            HeroId::LINA,
            SeenBy {
                radiant: true,
                dire: true,
            },
        );
        let raw = WorldView {
            tick: 20,
            viewer: None,
            units: vec![own, enemy_real, enemy_ill],
            players: vec![
                test_player(SlotId(0), Team::Radiant, HeroId::PUDGE, own_id),
                test_player(SlotId(5), Team::Dire, HeroId::LINA, enemy_id),
            ],
            ..Default::default()
        };
        assert_eq!(proj.project_view(&raw).tick, raw.tick);
        let projected = proj.project_events(&[
            EventKind::Damaged {
                source: Some(enemy_id),
                target: own_id,
                amount: 80,
                kind: dotaoss_proto::DamageKind::Physical,
                inflictor: None,
                removal: false,
                critical: false,
            },
            EventKind::Healed {
                source: Some(enemy_id),
                target: own_id,
                amount: 20,
                mana: 0,
                inflictor: None,
            },
            EventKind::Missed {
                source: Some(enemy_id),
                target: own_id,
            },
            // Events targeting the disguised enemy hero must be dropped so they cannot unmask it.
            EventKind::Damaged {
                source: Some(own_id),
                target: enemy_id,
                amount: 50,
                kind: dotaoss_proto::DamageKind::Magical,
                inflictor: Some(Inflictor::Ability(AbilityId::MEAT_HOOK)),
                removal: false,
                critical: false,
            },
            EventKind::Healed {
                source: Some(enemy_id),
                target: enemy_id,
                amount: 30,
                mana: 0,
                inflictor: None,
            },
            EventKind::Missed {
                source: Some(own_id),
                target: enemy_id,
            },
        ]);
        assert_eq!(
            projected.len(),
            3,
            "events targeting disguised enemy must be dropped; events targeting own hero kept: {projected:?}"
        );
        for ev in &projected {
            match ev {
                EventKind::Damaged { source, .. }
                | EventKind::Healed { source, .. }
                | EventKind::Missed { source, .. } => {
                    assert_eq!(
                        *source, None,
                        "disguised enemy source must be scrubbed to None: {ev:?}"
                    );
                }
                other => panic!("unexpected event {other:?}"),
            }
        }
    }

    #[test]
    fn a4_enemy_autocast_on_and_non_nominal_mana_costs_are_scrubbed() {
        let own_id = EntityId {
            idx: 1,
            generation: 1,
        };
        let enemy_id = EntityId {
            idx: 2,
            generation: 1,
        };
        let mut own = test_hero(
            own_id,
            Team::Radiant,
            SlotId(0),
            HeroId::KUNKKA,
            SeenBy {
                radiant: true,
                dire: true,
            },
        );
        own.abilities = vec![
            AbilityView {
                alternate_action: None,
                enabled: None,
                visible: true,
                id: AbilityId::TIDEBRINGER,
                level: Some(4),
                max_level: 4,
                cooldown_left: 0,
                mana_cost: Some(0),
                range: Some(0),
                aim: Aim::Unit,
                passive: false,
                on: true,
                learnable: Some(false),
                charges: 0,
                charge_restore_left: 0,
                courier_role: None,
            },
            AbilityView {
                alternate_action: None,
                enabled: None,
                visible: true,
                id: AbilityId::STORM_BOLT,
                level: Some(4),
                max_level: 4,
                cooldown_left: 0,
                mana_cost: Some(82),
                range: Some(600),
                aim: Aim::Unit,
                passive: false,
                on: false,
                learnable: Some(false),
                charges: 0,
                charge_restore_left: 0,
                courier_role: None,
            },
        ];
        own.town_portal.as_mut().unwrap().mana_cost = 55;

        let mut enemy = test_hero(
            enemy_id,
            Team::Dire,
            SlotId(5),
            HeroId::LESHRAC,
            SeenBy {
                radiant: true,
                dire: true,
            },
        );
        enemy.effects.clear();
        enemy.abilities = vec![
            AbilityView {
                alternate_action: None,
                enabled: None,
                visible: true,
                id: AbilityId::TIDEBRINGER,
                level: Some(4),
                max_level: 4,
                cooldown_left: 0,
                mana_cost: Some(0),
                range: Some(0),
                aim: Aim::Unit,
                passive: false,
                on: true,
                learnable: Some(false),
                charges: 0,
                charge_restore_left: 0,
                courier_role: None,
            },
            AbilityView {
                alternate_action: None,
                enabled: None,
                visible: true,
                id: AbilityId::PULSE_NOVA,
                level: Some(3),
                max_level: 3,
                cooldown_left: 0,
                mana_cost: Some(50),
                range: Some(0),
                aim: Aim::Own,
                passive: false,
                on: true,
                learnable: Some(false),
                charges: 0,
                charge_restore_left: 0,
                courier_role: None,
            },
            AbilityView {
                alternate_action: None,
                enabled: None,
                visible: true,
                id: AbilityId::STORM_BOLT,
                level: Some(4),
                max_level: 4,
                cooldown_left: 0,
                mana_cost: Some(82),
                range: Some(600),
                aim: Aim::Unit,
                passive: false,
                on: false,
                learnable: Some(false),
                charges: 0,
                charge_restore_left: 0,
                courier_role: None,
            },
        ];
        enemy.town_portal.as_mut().unwrap().mana_cost = 55;

        let raw = WorldView {
            tick: 50,
            viewer: None,
            units: vec![own, enemy],
            players: vec![
                test_player(SlotId(0), Team::Radiant, HeroId::KUNKKA, own_id),
                test_player(SlotId(5), Team::Dire, HeroId::LESHRAC, enemy_id),
            ],
            ..Default::default()
        };
        let rad = project_view_for_team(&raw, Team::Radiant, None);
        let own_v = rad.unit(own_id).unwrap();
        assert!(own_v.abilities[0].on, "own autocast state must remain");
        assert_eq!(
            own_v.abilities[1].mana_cost,
            Some(82),
            "own reduced ability mana_cost must remain"
        );
        assert_eq!(
            own_v.town_portal.as_ref().unwrap().mana_cost,
            55,
            "own reduced item mana_cost must remain"
        );

        let en_v = rad.unit(enemy_id).unwrap();
        assert!(
            !en_v.abilities[0].on,
            "enemy autocast Tidebringer ab.on must be cleared"
        );
        assert!(
            en_v.abilities[1].on,
            "enemy public toggle Pulse Nova ab.on must be preserved"
        );
        assert_eq!(
            en_v.abilities[2].mana_cost, None,
            "enemy ability mana_cost must be normalized to nominal level cost"
        );
        assert_eq!(
            en_v.town_portal.as_ref().unwrap().mana_cost,
            dotaoss_core::item_def(ItemId::TOWN_PORTAL_SCROLL)
                .unwrap()
                .mana_cost,
            "enemy item mana_cost must be normalized to nominal item cost"
        );
    }

    #[test]
    fn team_ping_never_reaches_the_opposing_team() {
        use dotaoss_proto::{Audience, Body, Heard, Line, Ping, PingAt, PingKind, Speaker};
        let raw = WorldView {
            tick: 20,
            players: vec![test_player(
                SlotId(0),
                Team::Radiant,
                HeroId::PUDGE,
                EntityId {
                    idx: 9,
                    generation: 1,
                },
            )],
            ..Default::default()
        };
        let ping = ServerMsg::Heard(Heard {
            tick: Some(raw.tick),
            from: Speaker::Seat(SlotId(0)),
            line: Line {
                to: Audience::Team,
                body: Body::Ping(Ping {
                    kind: PingKind::Regular,
                    at: PingAt::Spot(Vec2::ZERO),
                }),
            },
        });
        let mut opponent = TeamProjector::new(Team::Dire);
        assert_eq!(opponent.project_view(&raw).tick, raw.tick);
        assert_eq!(opponent.project_msg(&ping), None);
        let mut teammate = TeamProjector::new(Team::Radiant);
        assert_eq!(teammate.project_view(&raw).tick, raw.tick);
        assert_eq!(teammate.project_msg(&ping), Some(ping));
    }

    #[test]
    fn team_projection_drops_an_out_of_bounds_ping() {
        use dotaoss_proto::{Audience, Body, Heard, Line, Ping, PingAt, PingKind, Speaker};
        let raw = WorldView {
            tick: 20,
            players: vec![test_player(
                SlotId(0),
                Team::Radiant,
                HeroId::PUDGE,
                EntityId {
                    idx: 9,
                    generation: 1,
                },
            )],
            ..Default::default()
        };
        let ping = ServerMsg::Heard(Heard {
            tick: Some(raw.tick),
            from: Speaker::Seat(SlotId(0)),
            line: Line {
                to: Audience::Team,
                body: Body::Ping(Ping {
                    kind: PingKind::Regular,
                    at: PingAt::Spot(Vec2::from_ints(-1, 0)),
                }),
            },
        });
        let mut projector = TeamProjector::new(Team::Radiant);
        assert_eq!(projector.project_view(&raw).tick, raw.tick);
        assert_eq!(projector.project_msg(&ping), None);
        assert_eq!(
            project_msg_for_team_with_view(&ping, Some(&raw), Team::Radiant),
            None
        );
    }

    #[test]
    fn team_unit_ping_uses_the_visible_handle_and_drops_it_after_fog() {
        use dotaoss_proto::{Audience, Body, Heard, Line, Ping, PingAt, PingKind, Speaker};
        let id = EntityId {
            idx: 52,
            generation: 7,
        };
        let mut raw = WorldView {
            tick: 20,
            units: vec![test_hero(
                id,
                Team::Dire,
                SlotId(5),
                HeroId::SVEN,
                SeenBy {
                    radiant: true,
                    dire: true,
                },
            )],
            players: vec![test_player(
                SlotId(0),
                Team::Radiant,
                HeroId::PUDGE,
                EntityId {
                    idx: 9,
                    generation: 1,
                },
            )],
            ..Default::default()
        };
        let ping = |tick| {
            ServerMsg::Heard(Heard {
                tick: Some(tick),
                from: Speaker::Seat(SlotId(0)),
                line: Line {
                    to: Audience::Team,
                    body: Body::Ping(Ping {
                        kind: PingKind::Danger,
                        at: PingAt::Unit(id),
                    }),
                },
            })
        };
        let mut projector = TeamProjector::new(Team::Radiant);
        let local = projector.project_view(&raw).units[0].id;
        let Some(ServerMsg::Heard(Heard {
            line:
                Line {
                    body:
                        Body::Ping(Ping {
                            at: PingAt::Unit(told),
                            ..
                        }),
                    ..
                },
            ..
        })) = projector.project_msg(&ping(20))
        else {
            panic!("visible unit ping")
        };
        assert_eq!(told, local);

        raw.tick = 21;
        raw.units[0].seen_by.as_mut().unwrap().radiant = false;
        assert!(projector.project_view(&raw).units.is_empty());
        assert_eq!(projector.project_msg(&ping(21)), None);

        raw.tick = 22;
        raw.units[0].team = Team::Radiant;
        assert!(projector.project_view(&raw).units.is_empty());
        assert_eq!(projector.project_msg(&ping(22)), None);
    }

    #[test]
    fn order_targets_use_existing_handles_including_their_generation() {
        use dotaoss_proto::{Order, Target};

        let actor = EntityId {
            idx: 1,
            generation: 1,
        };
        let target = EntityId {
            idx: 2,
            generation: 1,
        };
        let slot = SlotId(0);
        let mut raw = WorldView {
            units: vec![test_hero(
                target,
                Team::Dire,
                SlotId(5),
                HeroId::SVEN,
                SeenBy::default(),
            )],
            players: vec![test_player(slot, Team::Radiant, HeroId::PUDGE, actor)],
            ..Default::default()
        };
        let attack = |id| SlotOrder {
            slot,
            unit: None,
            order: Order::Attack {
                target: Target::Unit(id),
            },
            queue: true,
        };
        let mut projector = TeamProjector::new(Team::Radiant);
        assert_eq!(projector.project_view(&raw).tick, raw.tick);
        assert!(projector.project_orders(&[attack(target)]).is_empty());
        assert_eq!(projector.remapped_id(target), None);

        raw.units[0].seen_by.as_mut().unwrap().radiant = true;
        let local = projector.project_view(&raw).units[0].id;
        let replacement = EntityId {
            generation: 2,
            ..target
        };
        assert_eq!(
            projector.project_orders(&[attack(target), attack(replacement)]),
            [attack(local)]
        );
        assert_eq!(projector.remapped_id(replacement), None);

        raw.units[0].seen_by.as_mut().unwrap().radiant = false;
        assert_eq!(projector.project_view(&raw).tick, raw.tick);
        assert!(projector.project_orders(&[attack(target)]).is_empty());
    }

    #[test]
    fn order_frame_can_name_a_rune_first_disclosed_in_its_snapshot() {
        use dotaoss_proto::{Order, RuneKind, RuneView, Target};
        let mut projector = TeamProjector::new(Team::Radiant);
        let player = test_player(
            SlotId(0),
            Team::Radiant,
            HeroId::PUDGE,
            EntityId {
                idx: 4,
                generation: 1,
            },
        );
        let mut frame = WorldView {
            tick: 2,
            players: vec![player],
            ..WorldView::default()
        };
        assert_eq!(projector.project_view(&frame).tick, frame.tick);
        let rune = EntityId {
            idx: 9,
            generation: 4,
        };
        let order = SlotOrder {
            slot: SlotId(0),
            unit: None,
            queue: false,
            order: Order::Take {
                target: Target::Unit(rune),
            },
        };
        frame.tick = 4;
        frame.runes.push(RuneView {
            id: rune,
            pos: Vec2::ZERO,
            kind: RuneKind::Haste,
            gold: None,
            seen_by: Some(SeenBy {
                radiant: true,
                dire: false,
            }),
            expires_at: None,
        });
        let (orders, next) = projector.project_order_frame(&[order], &frame, None);
        assert_eq!(
            orders,
            [SlotOrder {
                order: Order::Take {
                    target: Target::Unit(next.runes[0].id)
                },
                ..order
            }]
        );
        frame.runes[0].seen_by = Some(SeenBy::default());
        let (orders, next) = projector.project_order_frame(&[order], &frame, None);
        assert!(orders.is_empty() && next.runes.is_empty());
    }

    #[test]
    fn enemy_chainmail_keeps_the_catalogue_aim_without_the_carriers_upgrade() {
        let id = EntityId {
            idx: 4,
            generation: 1,
        };
        let mut clockwerk = test_hero(
            id,
            Team::Dire,
            SlotId(5),
            HeroId::RATTLETRAP,
            SeenBy {
                radiant: true,
                dire: true,
            },
        );
        let item = clockwerk.items[0].as_mut().unwrap();
        item.id = ItemId::CHAINMAIL;
        item.aim = Some(Aim::Unit);
        let raw = WorldView {
            units: vec![clockwerk],
            ..WorldView::default()
        };
        let own = TeamProjector::new(Team::Dire).project_view(&raw);
        assert_eq!(own.units[0].items[0].as_ref().unwrap().aim, Some(Aim::Unit));
        let enemy = TeamProjector::new(Team::Radiant).project_view(&raw);
        assert_eq!(enemy.units[0].items[0].as_ref().unwrap().aim, None);
    }

    fn event_sight_fixture() -> WorldView {
        let visible = SeenBy {
            radiant: true,
            dire: true,
        };
        let mut eye = test_hero(
            EntityId {
                idx: 1,
                generation: 1,
            },
            Team::Radiant,
            SlotId(0),
            HeroId::PUDGE,
            visible,
        );
        eye.vision_radius = Some(Fixed::from_int(800));
        let caster = test_hero(
            EntityId {
                idx: 2,
                generation: 1,
            },
            Team::Dire,
            SlotId(5),
            HeroId::SVEN,
            visible,
        );
        let mut hidden = test_hero(
            EntityId {
                idx: 3,
                generation: 1,
            },
            Team::Dire,
            SlotId(6),
            HeroId::LUNA,
            SeenBy {
                radiant: false,
                dire: true,
            },
        );
        hidden.pos = Vec2::from_ints(5000, 5000);
        WorldView {
            units: vec![eye, caster, hidden],
            ..Default::default()
        }
    }

    #[test]
    fn attack_targets_name_ground_objects_only_while_visible() {
        use dotaoss_proto::{LootView, RuneKind, RuneView};

        let mut raw = event_sight_fixture();
        let attacker = raw.units[0].id;
        let loot = EntityId {
            idx: 90,
            generation: 0,
        };
        let rune = EntityId {
            idx: 91,
            generation: 0,
        };
        let events = [loot, rune].map(|target| EventKind::AttackLaunched {
            attacker,
            target: Some(target),
        });
        for seen in [false, true] {
            let seen_by = Some(SeenBy {
                radiant: seen,
                dire: true,
            });
            raw.loot = vec![LootView {
                id: loot,
                pos: raw.units[0].pos,
                item: ItemId::GEM_OF_TRUE_SIGHT,
                charges: None,
                seen_by,
                level: 1,
            }];
            raw.runes = vec![RuneView {
                id: rune,
                pos: raw.units[0].pos,
                kind: RuneKind::Bounty,
                gold: None,
                seen_by,
                expires_at: None,
            }];
            let expected = [loot, rune].map(|target| EventKind::AttackLaunched {
                attacker,
                target: seen.then_some(target),
            });
            assert_eq!(
                project_events_for_team(&events, &raw, Team::Radiant),
                expected
            );
        }
    }

    #[test]
    fn enemy_item_use_redacts_the_point_and_target_together() {
        let view = event_sight_fixture();
        let [eye, caster, hidden] = view.units.as_slice() else {
            unreachable!()
        };
        let use_item = |caster, at, target| EventKind::ItemUsed {
            caster: Some(caster),
            item: ItemId::BLINK_DAGGER,
            at,
            target,
        };
        for event in [
            use_item(caster.id, Some(hidden.pos), Some(eye.id)),
            use_item(caster.id, Some(eye.pos), Some(hidden.id)),
        ] {
            assert_eq!(
                project_events_for_team(&[event], &view, Team::Radiant),
                [use_item(caster.id, None, None)]
            );
        }
        let own = use_item(eye.id, Some(hidden.pos), None);
        let visible = use_item(caster.id, Some(eye.pos), Some(eye.id));
        assert_eq!(
            project_events_for_team(&[own.clone(), visible.clone()], &view, Team::Radiant),
            [own, visible]
        );

        let fog_cast = use_item(hidden.id, Some(eye.pos), Some(eye.id));
        assert!(project_events_for_team(&[fog_cast], &view, Team::Radiant).is_empty());
    }

    #[test]
    fn item_cast_uses_previous_sight_only_when_the_item_breaks_invisibility() {
        let mut view = event_sight_fixture();
        let mut projector = TeamProjector::new(Team::Radiant);
        assert_eq!(projector.project_view(&view).tick, view.tick);
        let caster = view.units[1].id;
        let fog = view.units[2].pos;
        view.tick += 1;
        view.units[1].pos = fog;
        view.units[1].seen_by.as_mut().unwrap().radiant = false;
        assert_eq!(projector.project_view(&view).tick, view.tick);

        let blink = EventKind::ItemUsed {
            caster: Some(caster),
            item: ItemId::BLINK_DAGGER,
            at: Some(fog),
            target: None,
        };
        let radiance = EventKind::ItemUsed {
            caster: Some(caster),
            item: dotaoss_core::item_by_key("item_radiance").expect("Radiance in the catalogue"),
            at: None,
            target: None,
        };
        assert_eq!(
            projector.project_events(&[blink, radiance]),
            [EventKind::ItemUsed {
                caster: None,
                item: ItemId::BLINK_DAGGER,
                at: None,
                target: None,
            }]
        );
    }

    #[test]
    fn charge_indicator_uses_caster_side_even_on_allied_bodies() {
        let mut view = event_sight_fixture();
        let caster = view.units.remove(1);
        view.players
            .push(test_player(SlotId(5), Team::Dire, HeroId::SVEN, caster.id));
        let wearer = view.units[0].id;
        for wearer_team in [Team::Radiant, Team::Dire] {
            view.units[0].team = wearer_team;
            view.units[0].effects = vec![EffectView {
                effective_controls: 0,
                id: EffectId::CHARGE_OF_DARKNESS_TARGET,
                caster: Some(caster.id),
                inflictor: None,
                ticks_left: None,
                ticks_total: None,
                stacks: None,
            }];
            let dire = project_view_for_team(&view, Team::Dire, None);
            assert_eq!(dire.unit(wearer).unwrap().effects.len(), 1);
            assert_eq!(dire.unit(wearer).unwrap().effects[0].caster, None);
            let radiant = project_view_for_team(&view, Team::Radiant, None);
            assert!(radiant.unit(wearer).unwrap().effects.is_empty());
        }
        view.players.clear();
        assert!(
            project_view_for_team(&view, Team::Dire, None)
                .unit(wearer)
                .unwrap()
                .effects
                .is_empty()
        );
        view.units[0].effects[0].caster = Some(wearer);
        let dire = project_view_for_team(&view, Team::Dire, None);
        assert_eq!(dire.unit(wearer).unwrap().effects[0].caster, Some(wearer));
        let radiant = project_view_for_team(&view, Team::Radiant, None);
        assert!(radiant.unit(wearer).unwrap().effects.is_empty());
    }

    #[test]
    fn visible_enemy_caster_does_not_disclose_a_fogged_landing() {
        let view = event_sight_fixture();
        let [eye, caster, hidden] = view.units.as_slice() else {
            unreachable!()
        };
        let landed = |caster, at| EventKind::Landed {
            caster: Some(caster),
            at,
            inflictor: Inflictor::Item(ItemId::BLOOD_GRENADE),
            missile: None,
        };
        let fogged = landed(caster.id, hidden.pos);
        let visible = landed(caster.id, eye.pos);
        let own = landed(eye.id, hidden.pos);
        assert_eq!(
            project_events_for_team(
                &[fogged, visible.clone(), own.clone()],
                &view,
                Team::Radiant
            ),
            [visible, own]
        );
    }

    #[test]
    fn a_landing_at_a_visible_target_does_not_name_an_unseen_missile() {
        let mut view = event_sight_fixture();
        view.units[0].vision_radius = None;
        let target = &view.units[0];
        let caster = view.units[2].id;
        let at = target.pos;
        let missile = EntityId {
            idx: 10,
            generation: 1,
        };
        let shot = ProjectileView {
            id: missile,
            pos: view.units[2].pos,
            facing: Angle::default(),
            team: Team::Dire,
            source: Some(caster),
            target: Some(target.id),
            inflictor: Some(Inflictor::Ability(AbilityId::MAGIC_MISSILE)),
            seen_by: Some(SeenBy {
                radiant: false,
                dire: true,
            }),
            model: None,
            disjointable: true,
            homing: true,
        };
        view.projectiles.push(shot);
        let mut projector = TeamProjector::new(Team::Radiant);
        assert!(projector.project_view(&view).projectiles.is_empty());
        view.projectiles.clear();
        assert_eq!(projector.project_view(&view).tick, view.tick);

        let inflictor = Inflictor::Ability(AbilityId::MAGIC_MISSILE);
        let reported = EventKind::Landed {
            inflictor,
            caster: Some(caster),
            at,
            missile: Some(missile),
        };
        let visible = EventKind::Landed {
            inflictor,
            caster: None,
            at,
            missile: None,
        };
        assert_eq!(projector.project_events(&[reported]), [visible]);
        assert_eq!(projector.remapped_id(missile), None);
    }

    #[test]
    fn older_replay_loot_events_follow_the_catalogue_visibility_policy() {
        let view = event_sight_fixture();
        let taken = |item| EventKind::ItemTaken {
            item,
            by: SlotId(6),
            team: Team::Dire,
        };
        let announced = taken(ItemId::AEGIS);
        let private = taken(ItemId::ROSHANS_BANNER);
        assert_eq!(
            project_events_for_team(&[private, announced.clone()], &view, Team::Radiant),
            [announced]
        );
    }

    #[test]
    fn enemy_ability_aim_and_passive_use_the_base_ability() {
        let id = EntityId {
            idx: 42,
            generation: 1,
        };
        for (hero, ability, aim, passive, base_aim, base_passive) in [
            (
                HeroId::EARTHSHAKER,
                AbilityId::ENCHANT_TOTEM,
                Aim::Point,
                false,
                Aim::Own,
                false,
            ),
            (
                HeroId::STORM_SPIRIT,
                AbilityId::OVERLOAD,
                Aim::Own,
                false,
                Aim::Own,
                true,
            ),
        ] {
            let mut unit = test_hero(
                id,
                Team::Dire,
                SlotId(5),
                hero,
                SeenBy {
                    radiant: true,
                    dire: true,
                },
            );
            unit.abilities[0].id = ability;
            unit.abilities[0].aim = aim;
            unit.abilities[0].passive = passive;
            let raw = WorldView {
                units: vec![unit],
                ..Default::default()
            };
            let mut enemy = TeamProjector::new(Team::Radiant);
            let projected = enemy.project_view(&raw);
            let enemy_slot = projected.units[0].abilities[0];
            assert_eq!(
                (enemy_slot.aim, enemy_slot.passive),
                (base_aim, base_passive),
                "{ability:?}"
            );
            let own = TeamProjector::new(Team::Dire).project_view(&raw).units[0].abilities[0];
            assert_eq!((own.aim, own.passive), (aim, passive));
        }

        // Raised upgrade max_level (Invoker Quas 9->8, Dragon Knight Elder Dragon Form 4->3)
        // resets to the base ability's max_level for enemies while staying raised for own side.
        for (hero, ability, raised_max, base_max) in [
            (HeroId::INVOKER, AbilityId::QUAS, 9u8, 8u8),
            (
                HeroId::DRAGON_KNIGHT,
                AbilityId::ELDER_DRAGON_FORM,
                4u8,
                3u8,
            ),
        ] {
            let mut unit = test_hero(
                id,
                Team::Dire,
                SlotId(5),
                hero,
                SeenBy {
                    radiant: true,
                    dire: true,
                },
            );
            unit.abilities[0].id = ability;
            unit.abilities[0].max_level = raised_max;
            let raw = WorldView {
                units: vec![unit],
                ..Default::default()
            };
            let enemy_slot =
                TeamProjector::new(Team::Radiant).project_view(&raw).units[0].abilities[0];
            assert_eq!(
                enemy_slot.max_level, base_max,
                "{ability:?} enemy max_level"
            );
            let own_slot = TeamProjector::new(Team::Dire).project_view(&raw).units[0].abilities[0];
            assert_eq!(own_slot.max_level, raised_max, "{ability:?} own max_level");
        }
    }

    #[test]
    fn a_hidden_body_stays_on_its_own_side_even_when_the_recording_marks_it_seen() {
        let seen = SeenBy {
            radiant: true,
            dire: true,
        };
        let hidden = EntityId {
            idx: 1,
            generation: 1,
        };
        let visible = EntityId {
            idx: 2,
            generation: 1,
        };
        let mut rider = test_hero(hidden, Team::Radiant, SlotId(0), HeroId::PUCK, seen);
        rider.statuses.bits = StatusFlags::HIDDEN_BODY | StatusFlags::OUT_OF_GAME;
        let mut moving_astral = test_hero(visible, Team::Dire, SlotId(1), HeroId::SVEN, seen);
        moving_astral.statuses.bits = StatusFlags::OUT_OF_GAME;
        let raw = WorldView {
            units: vec![rider, moving_astral],
            ..Default::default()
        };
        let radiant = project_view_for_team(&raw, Team::Radiant, None);
        assert_eq!(radiant.units.len(), 2);
        assert!(!radiant.units[0].has_world_body());
        assert!(radiant.units[1].has_world_body());
        let dire = project_view_for_team(&raw, Team::Dire, None);
        assert_eq!(dire.units.len(), 1);
        assert_eq!(dire.units[0].team, Team::Dire);
        assert!(dire.units[0].has_world_body());
    }

    #[test]
    fn enemy_ground_zone_is_visible_at_its_rim_with_its_timer_redacted() {
        let id = EntityId {
            idx: 1,
            generation: 1,
        };
        let mut eye = test_hero(
            id,
            Team::Radiant,
            SlotId(0),
            HeroId::PUDGE,
            SeenBy::default(),
        );
        eye.vision_radius = Some(Fixed::from_int(600));
        let raw = WorldView {
            units: vec![eye],
            ground_zones: vec![
                GroundZoneView {
                    id: 15,
                    ability: AbilityId::SAND_STORM,
                    team: Team::Dire,
                    center: Vec2::from_ints(1301, 500),
                    radius: 200,
                    remaining_ticks: 80,
                    formation_ticks: 0,
                },
                GroundZoneView {
                    id: 39,
                    ability: AbilityId::SAND_STORM,
                    team: Team::Dire,
                    center: Vec2::from_ints(1300, 500),
                    radius: 200,
                    remaining_ticks: 95,
                    formation_ticks: 0,
                },
            ],
            ..Default::default()
        };
        let view = TeamProjector::new(Team::Radiant).project_view(&raw);
        assert_eq!(
            view.ground_zones,
            [GroundZoneView {
                id: 0,
                remaining_ticks: 0,
                ..raw.ground_zones[1]
            }]
        );
    }

    #[test]
    fn a5_ground_zones_are_renumbered_and_planted_tree_ids_are_viewer_local() {
        let own_id = EntityId {
            idx: 1,
            generation: 1,
        };
        let enemy_id = EntityId {
            idx: 2,
            generation: 1,
        };
        let mut own = test_hero(
            own_id,
            Team::Radiant,
            SlotId(0),
            HeroId::PUDGE,
            SeenBy {
                radiant: true,
                dire: false,
            },
        );
        own.pos = Vec2::from_ints(1000, 1000);
        let mut enemy = test_hero(
            enemy_id,
            Team::Dire,
            SlotId(5),
            HeroId::LINA,
            SeenBy {
                radiant: false,
                dire: true,
            },
        );
        enemy.pos = Vec2::from_ints(10000, 10000);
        enemy.effects.clear();

        let raw1 = WorldView {
            tick: 100,
            viewer: None,
            units: vec![own.clone(), enemy.clone()],
            players: vec![
                test_player(SlotId(0), Team::Radiant, HeroId::PUDGE, own_id),
                test_player(SlotId(5), Team::Dire, HeroId::LINA, enemy_id),
            ],
            ground_zones: vec![
                GroundZoneView {
                    id: 0,
                    ability: AbilityId::MEAT_HOOK,
                    team: Team::Dire,
                    center: Vec2::from_ints(10000, 10000),
                    radius: 300,
                    remaining_ticks: 60,
                    formation_ticks: 0,
                },
                GroundZoneView {
                    id: 1,
                    ability: AbilityId::MEAT_HOOK,
                    team: Team::Radiant,
                    center: Vec2::from_ints(1000, 1000),
                    radius: 300,
                    remaining_ticks: 60,
                    formation_ticks: 0,
                },
            ],
            planted_trees: vec![Vec2::from_ints(1100, 1100), Vec2::from_ints(10100, 10100)],
            planted_tree_states: vec![
                PlantedTreeView {
                    id: 2519,
                    pos: Vec2::from_ints(1100, 1100),
                    kind: dotaoss_proto::TreeKind::Ordinary,
                },
                PlantedTreeView {
                    id: 2588,
                    pos: Vec2::from_ints(10100, 10100),
                    kind: dotaoss_proto::TreeKind::Ordinary,
                },
            ],
            ..Default::default()
        };

        let mut rad_proj = TeamProjector::new(Team::Radiant);
        let mut dire_proj = TeamProjector::new(Team::Dire);
        let rv1 = rad_proj.project_view(&raw1);
        let dv1 = dire_proj.project_view(&raw1);
        assert_eq!(rv1.ground_zones.len(), 1);
        assert_eq!(
            rv1.ground_zones[0].id, 0,
            "surviving ground zone must be renumbered contiguously from 0"
        );
        assert_eq!(rv1.planted_tree_states.len(), 1);
        assert_eq!(
            rv1.planted_tree_states[0].id, 0,
            "Radiant planted tree id must start at viewer-local 0"
        );
        assert_eq!(dv1.planted_tree_states.len(), 1);
        assert_eq!(
            dv1.planted_tree_states[0].id, 0,
            "Dire planted tree id must start at viewer-local 0 independently"
        );

        // Tree 2519 expires in Radiant sight, then a new tree reuses raw id 2519 -> gets local id 1.
        let mut raw2 = raw1.clone();
        raw2.tick = 110;
        raw2.planted_trees.remove(0);
        raw2.planted_tree_states.remove(0);
        let rv2 = rad_proj.project_view(&raw2);
        assert!(rv2.planted_tree_states.is_empty());

        let mut raw3 = raw1;
        raw3.tick = 120;
        let rv3 = rad_proj.project_view(&raw3);
        assert_eq!(rv3.planted_tree_states.len(), 1);
        assert_eq!(
            rv3.planted_tree_states[0].id, 1,
            "replanted tree reusing raw id must allocate fresh monotonic viewer-local id"
        );

        // Mixed-team visible ground zones sort own-side first before contiguous renumbering.
        let mut mixed = raw3;
        mixed.tick = 130;
        mixed.ground_zones = vec![
            GroundZoneView {
                id: 0,
                ability: AbilityId::MACROPYRE,
                team: Team::Dire,
                center: Vec2::from_ints(1000, 1000),
                radius: 300,
                remaining_ticks: 90,
                formation_ticks: 0,
            },
            GroundZoneView {
                id: 1,
                ability: AbilityId::MACROPYRE,
                team: Team::Radiant,
                center: Vec2::from_ints(1000, 1000),
                radius: 300,
                remaining_ticks: 45,
                formation_ticks: 0,
            },
        ];
        mixed.units[1].pos = Vec2::from_ints(1050, 1000);
        let rv_mixed = rad_proj.project_view(&mixed);
        let dv_mixed = dire_proj.project_view(&mixed);
        assert_eq!(
            rv_mixed
                .ground_zones
                .iter()
                .map(|z| (z.id, z.team, z.remaining_ticks))
                .collect::<Vec<_>>(),
            vec![(0, Team::Radiant, 45), (1, Team::Dire, 0)]
        );
        assert_eq!(
            dv_mixed
                .ground_zones
                .iter()
                .map(|z| (z.id, z.team, z.remaining_ticks))
                .collect::<Vec<_>>(),
            vec![(0, Team::Dire, 90), (1, Team::Radiant, 0)]
        );
    }

    #[test]
    fn a14_mischief_disguise_uses_melee_lane_creep_template() {
        let own_id = EntityId {
            idx: 1,
            generation: 1,
        };
        let mk_id = EntityId {
            idx: 2,
            generation: 1,
        };
        let own = test_hero(
            own_id,
            Team::Radiant,
            SlotId(0),
            HeroId::PUDGE,
            SeenBy {
                radiant: true,
                dire: true,
            },
        );
        let mut mk = test_hero(
            mk_id,
            Team::Dire,
            SlotId(5),
            HeroId::MONKEY_KING,
            SeenBy {
                radiant: true,
                dire: true,
            },
        );
        mk.effects = vec![EffectView {
            effective_controls: 0,
            id: EffectId::MISCHIEF_TRANSFORM,
            ticks_left: None,
            stacks: None,
            caster: Some(mk_id),
            inflictor: None,
            ticks_total: None,
        }];
        let raw = WorldView {
            tick: 100,
            viewer: None,
            units: vec![own, mk],
            players: vec![
                test_player(SlotId(0), Team::Radiant, HeroId::PUDGE, own_id),
                test_player(SlotId(5), Team::Dire, HeroId::MONKEY_KING, mk_id),
            ],
            ..Default::default()
        };
        let rad = project_view_for_team(&raw, Team::Radiant, None);
        let mk_v = rad.unit(mk_id).expect("disguised MK visible");
        let creep = dotaoss_core::lane_creep_def(UnitKind::CreepMelee).expect("melee lane creep");
        assert_eq!(mk_v.kind, UnitKind::CreepMelee);
        assert_eq!(
            mk_v.template,
            dotaoss_proto::UnitTemplateId::of_key("npc_dota_creep_badguys_melee"),
            "a Dire hero poses as a Dire creep"
        );
        assert_eq!(mk_v.hp, creep.max_hp);
        assert_eq!(mk_v.max_hp, creep.max_hp);
        assert_eq!(mk_v.move_speed, Fixed::from_int(creep.move_speed));
        assert_eq!(mk_v.armor, Fixed::from_int(creep.armor));
        assert_eq!(mk_v.attack_damage_min, creep.damage);
        assert_eq!(mk_v.attack_damage_max, creep.damage + creep.damage_spread);
        assert_eq!(mk_v.hero, None);
    }

    #[test]
    fn a_creep_kills_gross_bounty_is_told_to_the_side_that_earned_it_alone() {
        let hero_id = EntityId {
            idx: 1,
            generation: 1,
        };
        let creep_id = EntityId {
            idx: 2,
            generation: 1,
        };
        let seen_by = SeenBy {
            radiant: true,
            dire: true,
        };
        let hero = test_hero(hero_id, Team::Radiant, SlotId(0), HeroId::PUDGE, seen_by);
        let mut creep = test_hero(creep_id, Team::Dire, SlotId(5), HeroId::LINA, seen_by);
        creep.kind = UnitKind::CreepMelee;
        let raw = WorldView {
            tick: 100,
            viewer: None,
            units: vec![hero, creep],
            players: vec![test_player(
                SlotId(0),
                Team::Radiant,
                HeroId::PUDGE,
                hero_id,
            )],
            ..Default::default()
        };
        let died = EventKind::Died {
            unit: creep_id,
            killer: Some(hero_id),
            denied: false,
            gold: 0,
            bounty: Some(0),
            assists: 0,
            awards: None,
            credited_hero: None,
            bounty_gross: Some(40),
        };
        let told = |team| {
            let seen = project_view_for_team(&raw, team, None);
            project_events_for_team(std::slice::from_ref(&died), &seen, team)
        };
        let killers = told(Team::Radiant);
        assert!(
            matches!(
                killers.as_slice(),
                [EventKind::Died {
                    bounty: Some(0),
                    bounty_gross: Some(40),
                    ..
                }]
            ),
            "the side that earned it is told what a full purse took and what it was worth: {killers:?}"
        );
        let fallen = told(Team::Dire);
        assert!(
            matches!(
                fallen.as_slice(),
                [EventKind::Died {
                    bounty: None,
                    bounty_gross: None,
                    ..
                }]
            ),
            "the side that lost the creep is told neither: {fallen:?}"
        );
    }

    #[test]
    fn a_disguising_enemy_illusion_is_told_as_the_unit_of_the_hero_it_images() {
        let ids = [1, 2, 500].map(|idx| EntityId { idx, generation: 1 });
        let seen_by = SeenBy {
            radiant: true,
            dire: true,
        };
        let own = test_hero(ids[0], Team::Radiant, SlotId(0), HeroId::PUDGE, seen_by);
        let mut real = test_hero(ids[1], Team::Dire, SlotId(5), HeroId::LINA, seen_by);
        real.effects.clear();
        real.template = dotaoss_proto::UnitTemplateId::of_key("npc_dota_hero_lina");
        assert!(real.template.is_some());
        let mut illusion = test_hero(ids[2], Team::Dire, SlotId(5), HeroId::LINA, seen_by);
        illusion
            .effects
            .retain(|effect| effect.id == EffectId::ILLUSION);
        illusion.template = dotaoss_proto::UnitTemplateId::of_key("npc_dota_hero_pudge");
        let raw = WorldView {
            tick: 10,
            viewer: None,
            units: vec![own, real, illusion],
            players: vec![
                test_player(SlotId(0), Team::Radiant, HeroId::PUDGE, ids[0]),
                test_player(SlotId(5), Team::Dire, HeroId::LINA, ids[1]),
            ],
            ..Default::default()
        };
        let told = project_view_for_team(&raw, Team::Radiant, None);
        assert_eq!(
            told.unit(ids[2]).expect("the illusion is seen").template,
            dotaoss_proto::UnitTemplateId::of_key("npc_dota_hero_lina")
        );
    }

    #[test]
    fn terrorblade_copy_needs_conjure_image_origin_to_show_illusion_to_the_enemy() {
        let id = EntityId {
            idx: 2577,
            generation: 1,
        };
        let mut copy = test_hero(
            id,
            Team::Dire,
            SlotId(5),
            HeroId::TERRORBLADE,
            SeenBy {
                radiant: true,
                dire: true,
            },
        );
        copy.abilities[0].id = AbilityId::CONJURE_IMAGE;
        for (inflictor, public) in [
            (None, false),
            (Some(Inflictor::Item(ItemId::MANTA)), false),
            (Some(Inflictor::Ability(AbilityId::CONJURE_IMAGE)), true),
        ] {
            copy.effects = vec![EffectView {
                effective_controls: 0,
                id: EffectId::ILLUSION,
                ticks_left: None,
                stacks: None,
                caster: None,
                inflictor,
                ticks_total: None,
            }];
            let raw = WorldView {
                units: vec![copy.clone()],
                ..Default::default()
            };
            let other = TeamProjector::new(Team::Radiant).project_view(&raw);
            assert_eq!(unit_is_illusion(&other.units[0]), public, "{inflictor:?}");
            let own = TeamProjector::new(Team::Dire).project_view(&raw);
            assert!(unit_is_illusion(&own.units[0]));
        }
    }

    #[test]
    fn cross_seat_disguising_illusion_of_fogged_teammate_masks_owner_slot() {
        let mut proj = TeamProjector::new(Team::Radiant);
        let own_id = EntityId {
            idx: 1,
            generation: 1,
        };
        let gyro_id = EntityId {
            idx: 2,
            generation: 1,
        };
        let sd_id = EntityId {
            idx: 3,
            generation: 1,
        };
        let ill_id = EntityId {
            idx: 4,
            generation: 1,
        };
        let own = test_hero(
            own_id,
            Team::Radiant,
            SlotId(0),
            HeroId::PUDGE,
            SeenBy {
                radiant: true,
                dire: true,
            },
        );
        // Dire Gyrocopter (SlotId(5)) is in fog to Radiant, while Dire Shadow Demon (SlotId(8))
        // created a visible Disruption illusion of teammate Gyrocopter (`owner: Some(SlotId(8))`).
        let mut gyro_fog = test_hero(
            gyro_id,
            Team::Dire,
            SlotId(5),
            HeroId::GYROCOPTER,
            SeenBy {
                radiant: false,
                dire: true,
            },
        );
        gyro_fog.effects.clear();
        let mut sd_fog = test_hero(
            sd_id,
            Team::Dire,
            SlotId(8),
            HeroId::SHADOW_DEMON,
            SeenBy {
                radiant: false,
                dire: true,
            },
        );
        sd_fog.effects.clear();
        let mut gyro_ill = test_hero(
            ill_id,
            Team::Dire,
            SlotId(8),
            HeroId::GYROCOPTER,
            SeenBy {
                radiant: true,
                dire: true,
            },
        );
        gyro_ill.effects = vec![EffectView {
            effective_controls: 0,
            id: EffectId::ILLUSION,
            ticks_left: Some(200),
            ticks_total: Some(300),
            stacks: None,
            caster: None,
            inflictor: None,
        }];

        gyro_ill.neutral = Some(dotaoss_proto::NeutralEquipmentView {
            artifact: ItemId::BLINK_DAGGER,
            enchantment: None,
            cooldown_left: 45,
            mana_cost: Some(40),
            active: true,
        });
        gyro_fog.neutral = gyro_ill
            .neutral
            .map(|slot| dotaoss_proto::NeutralEquipmentView {
                artifact: ItemId::IRON_BRANCH,
                ..slot
            });

        let raw = WorldView {
            tick: 100,
            viewer: None,
            units: vec![own, gyro_fog, sd_fog, gyro_ill],
            players: vec![
                test_player(SlotId(0), Team::Radiant, HeroId::PUDGE, own_id),
                test_player(SlotId(5), Team::Dire, HeroId::GYROCOPTER, gyro_id),
                test_player(SlotId(8), Team::Dire, HeroId::SHADOW_DEMON, sd_id),
            ],
            ..Default::default()
        };
        let projected = proj.project_view(&raw);
        let vis_gyro = projected
            .units
            .iter()
            .find(|u| u.team == Team::Dire && u.hero == Some(HeroId::GYROCOPTER))
            .expect("disguising Disruption illusion must be visible");
        assert_eq!(
            vis_gyro.owner,
            Some(SlotId(5)),
            "disguising illusion of fogged teammate must mask owner to mimicked hero's slot, not caster's slot"
        );
        let equipment = vis_gyro.neutral.expect("visible illusion equipment");
        assert_eq!(equipment.artifact, ItemId::BLINK_DAGGER);
        assert_eq!(equipment.mana_cost, None);
        assert_eq!(equipment.cooldown_left, 0);
        assert!(!equipment.active);
    }

    #[test]
    fn own_item_use_targeting_disguised_enemy_redacts_target_handle_but_keeps_point() {
        let mut proj = TeamProjector::new(Team::Radiant);
        let own_id = EntityId {
            idx: 1,
            generation: 1,
        };
        let enemy_id = EntityId {
            idx: 2,
            generation: 1,
        };
        let ill_id = EntityId {
            idx: 3,
            generation: 1,
        };
        let own = test_hero(
            own_id,
            Team::Radiant,
            SlotId(0),
            HeroId::PUDGE,
            SeenBy {
                radiant: true,
                dire: true,
            },
        );
        let mut enemy_real = test_hero(
            enemy_id,
            Team::Dire,
            SlotId(5),
            HeroId::LINA,
            SeenBy {
                radiant: true,
                dire: true,
            },
        );
        enemy_real.effects.clear();
        let enemy_ill = test_hero(
            ill_id,
            Team::Dire,
            SlotId(5),
            HeroId::LINA,
            SeenBy {
                radiant: true,
                dire: true,
            },
        );
        let raw = WorldView {
            tick: 20,
            viewer: None,
            units: vec![own, enemy_real, enemy_ill],
            players: vec![
                test_player(SlotId(0), Team::Radiant, HeroId::PUDGE, own_id),
                test_player(SlotId(5), Team::Dire, HeroId::LINA, enemy_id),
            ],
            ..Default::default()
        };
        assert_eq!(proj.project_view(&raw).tick, raw.tick);
        let aim = Vec2::from_ints(2000, 2000);
        let projected = proj.project_events(&[EventKind::ItemUsed {
            caster: Some(own_id),
            item: ItemId::FORCE_STAFF,
            at: Some(aim),
            target: Some(enemy_id),
        }]);
        assert_eq!(
            projected,
            vec![EventKind::ItemUsed {
                caster: proj.remapped_id(own_id),
                item: ItemId::FORCE_STAFF,
                at: Some(aim),
                target: None,
            }]
        );
    }

    const SEEN_BY_BOTH: SeenBy = SeenBy {
        radiant: true,
        dire: true,
    };
    const SEEN_BY_DIRE: SeenBy = SeenBy {
        radiant: false,
        dire: true,
    };

    fn entity(idx: u32) -> EntityId {
        EntityId { idx, generation: 1 }
    }

    /// Radiant's Pudge against a Dire Chaos Knight (slot 1) and two Dire Axes (slots 2 and 3), with
    /// a Phantasm illusion of an Axe that Chaos Knight controls; who sees them is given.
    fn phantasm_of_an_ally(tick: u32, heroes_seen_by: SeenBy, image_seen_by: SeenBy) -> WorldView {
        let hero = |idx, team, slot, hero, seen_by| {
            let mut unit = test_hero(entity(idx), team, SlotId(slot), hero, seen_by);
            unit.effects.clear();
            unit
        };
        let image = test_hero(entity(5), Team::Dire, SlotId(1), HeroId::AXE, image_seen_by);
        WorldView {
            tick,
            units: vec![
                hero(0, Team::Radiant, 0, HeroId::PUDGE, SEEN_BY_BOTH),
                hero(1, Team::Dire, 1, HeroId::CHAOS_KNIGHT, heroes_seen_by),
                hero(2, Team::Dire, 2, HeroId::AXE, heroes_seen_by),
                hero(3, Team::Dire, 3, HeroId::AXE, heroes_seen_by),
                image,
            ],
            players: vec![
                test_player(SlotId(0), Team::Radiant, HeroId::PUDGE, entity(0)),
                test_player(SlotId(1), Team::Dire, HeroId::CHAOS_KNIGHT, entity(1)),
                test_player(SlotId(2), Team::Dire, HeroId::AXE, entity(2)),
                test_player(SlotId(3), Team::Dire, HeroId::AXE, entity(3)),
            ],
            ..Default::default()
        }
    }

    fn images(tick: u32, images: &[(u32, u32)]) -> SideFacts {
        SideFacts {
            tick,
            images: images
                .iter()
                .map(|&(image, hero)| (entity(image), entity(hero)))
                .collect(),
            enemy_bars: Vec::new(),
        }
    }

    fn axe_owners(view: &WorldView) -> Vec<SlotId> {
        let mut owners: Vec<SlotId> = view
            .units
            .iter()
            .filter(|unit| unit.team == Team::Dire && unit.hero == Some(HeroId::AXE))
            .filter_map(|unit| unit.owner)
            .collect();
        owners.sort_unstable();
        owners
    }

    #[test]
    fn side_facts_give_each_phantasm_the_ally_it_images_where_the_type_guess_gives_the_first() {
        let raw = phantasm_of_an_ally(100, SEEN_BY_BOTH, SEEN_BY_BOTH);
        let guessed = TeamProjector::new(Team::Radiant).project_view(&raw);
        assert_eq!(
            axe_owners(&guessed),
            [SlotId(2), SlotId(2), SlotId(3)],
            "without facts the image of the second Axe is guessed to be the first's"
        );
        let mut projector = TeamProjector::new(Team::Radiant);
        projector.note_side_facts(&images(100, &[(5, 3)]));
        let told = projector.project_view(&raw);
        assert_eq!(
            axe_owners(&told),
            [SlotId(2), SlotId(3), SlotId(3)],
            "the facts say the image is of the second Axe"
        );
    }

    #[test]
    fn side_facts_of_another_tick_project_as_a_stream_without_facts() {
        let raw = phantasm_of_an_ally(100, SEEN_BY_BOTH, SEEN_BY_BOTH);
        let plain = TeamProjector::new(Team::Radiant).project_view(&raw);
        for tick in [99, 101] {
            let mut projector = TeamProjector::new(Team::Radiant);
            projector.note_side_facts(&images(tick, &[(5, 3)]));
            assert_eq!(projector.project_view(&raw), plain, "facts of tick {tick}");
        }
    }

    #[test]
    fn side_facts_hold_for_one_snapshot_only() {
        let mut projector = TeamProjector::new(Team::Radiant);
        projector.note_side_facts(&images(100, &[(5, 3)]));
        assert_eq!(
            projector
                .project_view(&phantasm_of_an_ally(100, SEEN_BY_BOTH, SEEN_BY_BOTH))
                .tick,
            100
        );
        let next = projector.project_view(&phantasm_of_an_ally(100, SEEN_BY_BOTH, SEEN_BY_BOTH));
        assert_eq!(axe_owners(&next), [SlotId(2), SlotId(2), SlotId(3)]);
    }

    #[test]
    fn side_facts_naming_no_seat_hero_fall_back_to_the_type_guess() {
        let raw = phantasm_of_an_ally(100, SEEN_BY_BOTH, SEEN_BY_BOTH);
        let plain = TeamProjector::new(Team::Radiant).project_view(&raw);
        // The image of Radiant's own Pudge, of a unit that is nobody's, and of the image itself.
        for imaged in [0, 9, 5] {
            let mut projector = TeamProjector::new(Team::Radiant);
            projector.note_side_facts(&images(100, &[(5, imaged)]));
            assert_eq!(
                projector.project_view(&raw),
                plain,
                "image of unit {imaged}"
            );
        }
    }

    fn told_over_ticks(
        imaged: u32,
        heroes_seen_by: SeenBy,
        image_seen_by: SeenBy,
    ) -> Vec<WorldView> {
        let mut projector = TeamProjector::new(Team::Radiant);
        (100..103)
            .map(|tick| {
                projector.note_side_facts(&images(tick, &[(5, imaged)]));
                projector.project_view(&phantasm_of_an_ally(tick, heroes_seen_by, image_seen_by))
            })
            .collect()
    }

    #[test]
    fn two_worlds_differing_only_in_what_an_unseen_image_shows_as_tell_the_enemy_the_same() {
        assert_eq!(
            told_over_ticks(2, SEEN_BY_DIRE, SEEN_BY_DIRE),
            told_over_ticks(3, SEEN_BY_DIRE, SEEN_BY_DIRE),
        );
    }

    fn unit_of(view: &WorldView, slot: u8) -> Option<EntityId> {
        view.players
            .iter()
            .find(|player| player.slot == SlotId(slot))
            .expect("the seat is in the view")
            .unit
    }

    #[test]
    fn an_unseen_image_of_a_seen_hero_leaves_that_hero_seat_unit_named_as_the_live_side_does() {
        for imaged in [2, 3] {
            for view in told_over_ticks(imaged, SEEN_BY_BOTH, SEEN_BY_DIRE) {
                for slot in [2, 3] {
                    assert!(unit_of(&view, slot).is_some(), "image of unit {imaged}");
                }
            }
        }
    }

    #[test]
    fn a_seen_image_of_a_seen_hero_hides_that_hero_seat_unit_as_the_live_side_does() {
        for (imaged, hidden, shown) in [(2, 2, 3), (3, 3, 2)] {
            for view in told_over_ticks(imaged, SEEN_BY_BOTH, SEEN_BY_BOTH) {
                assert_eq!(unit_of(&view, hidden), None, "image of unit {imaged}");
                assert!(unit_of(&view, shown).is_some(), "image of unit {imaged}");
            }
        }
    }

    /// A Dire Largo seen by Radiant, in Amphibian Rhapsody: its own side's bar shows the songs.
    fn largo_in_rhapsody(tick: u32, seen_by: SeenBy) -> WorldView {
        let row = |id| AbilityView {
            alternate_action: None,
            enabled: None,
            visible: true,
            id,
            level: Some(3),
            max_level: 4,
            cooldown_left: 9,
            mana_cost: Some(50),
            range: Some(600),
            aim: Aim::Unit,
            passive: false,
            on: false,
            learnable: Some(false),
            charges: 0,
            charge_restore_left: 0,
            courier_role: None,
        };
        let mut largo = test_hero(entity(1), Team::Dire, SlotId(1), HeroId::LARGO, seen_by);
        largo.effects.clear();
        largo.abilities = vec![
            row(AbilityId::LARGO_SONG_FIGHT_SONG),
            row(AbilityId::LARGO_SONG_DOUBLE_TIME),
            row(AbilityId::LARGO_SONG_GOOD_VIBRATIONS),
            row(AbilityId::AMPHIBIAN_RHAPSODY),
        ];
        let mut pudge = test_hero(
            entity(0),
            Team::Radiant,
            SlotId(0),
            HeroId::PUDGE,
            SEEN_BY_BOTH,
        );
        pudge.effects.clear();
        pudge.abilities = largo.abilities.clone();
        WorldView {
            tick,
            units: vec![pudge, largo],
            players: vec![
                test_player(SlotId(0), Team::Radiant, HeroId::PUDGE, entity(0)),
                test_player(SlotId(1), Team::Dire, HeroId::LARGO, entity(1)),
            ],
            ..Default::default()
        }
    }

    fn base_bar() -> Vec<AbilityId> {
        vec![
            AbilityId::CATCHY_LICK,
            AbilityId::FROGSTOMP,
            AbilityId::CROAK_OF_GENIUS,
            AbilityId::AMPHIBIAN_RHAPSODY,
        ]
    }

    fn bars(tick: u32, unit: u32, bar: Vec<AbilityId>) -> SideFacts {
        SideFacts {
            tick,
            images: Vec::new(),
            enemy_bars: vec![(entity(unit), bar)],
        }
    }

    fn bar_of(view: &WorldView, hero: HeroId) -> Vec<AbilityView> {
        view.units
            .iter()
            .find(|unit| unit.hero == Some(hero))
            .expect("the hero is in the view")
            .abilities
            .clone()
    }

    #[test]
    fn side_facts_give_the_enemy_the_bar_it_is_told_in_place_of_the_songs_it_is_not() {
        let raw = largo_in_rhapsody(100, SEEN_BY_BOTH);
        let plain = bar_of(
            &TeamProjector::new(Team::Radiant).project_view(&raw),
            HeroId::LARGO,
        );
        assert_eq!(plain[0].id, AbilityId::LARGO_SONG_FIGHT_SONG);
        let mut projector = TeamProjector::new(Team::Radiant);
        projector.note_side_facts(&bars(100, 1, base_bar()));
        let told = bar_of(&projector.project_view(&raw), HeroId::LARGO);
        assert_eq!(
            told.iter().map(|ability| ability.id).collect::<Vec<_>>(),
            base_bar()
        );
        let kept = told[3];
        assert_eq!(
            kept, plain[3],
            "an ability the bars share keeps the row the snapshot has of it"
        );
        for ability in &told {
            assert_eq!(
                (
                    ability.level,
                    ability.mana_cost,
                    ability.range,
                    ability.cooldown_left
                ),
                (None, None, None, 0),
                "{:?} stays redacted for the other side",
                ability.id
            );
        }
    }

    #[test]
    fn side_facts_never_change_the_bar_of_a_unit_of_the_projected_side() {
        let raw = largo_in_rhapsody(100, SEEN_BY_BOTH);
        let own = |facts: Option<SideFacts>| {
            let mut projector = TeamProjector::new(Team::Radiant);
            if let Some(facts) = facts {
                projector.note_side_facts(&facts);
            }
            bar_of(&projector.project_view(&raw), HeroId::PUDGE)
        };
        assert_eq!(own(Some(bars(100, 0, base_bar()))), own(None));
    }

    #[test]
    fn side_facts_about_a_unit_in_fog_show_it_to_nobody() {
        let raw = largo_in_rhapsody(100, SEEN_BY_DIRE);
        let mut projector = TeamProjector::new(Team::Radiant);
        projector.note_side_facts(&bars(100, 1, base_bar()));
        let told = projector.project_view(&raw);
        assert!(
            told.units
                .iter()
                .all(|unit| unit.hero != Some(HeroId::LARGO)),
            "a bar fact does not put an unseen hero into the view"
        );
    }

    #[test]
    fn project_record_takes_side_facts_into_the_next_snapshot_and_other_records_into_nothing() {
        let raw = phantasm_of_an_ally(100, SEEN_BY_BOTH, SEEN_BY_BOTH);
        let mut projector = TeamProjector::new(Team::Radiant);
        assert_eq!(
            projector.project_record(&ReplayRecord::SideFacts(images(100, &[(5, 3)]))),
            None
        );
        assert_eq!(
            projector.project_record(&ReplayRecord::Leave {
                tick: 100,
                slot: SlotId(1)
            }),
            None
        );
        let Some(ServerMsg::Snapshot { view }) =
            projector.project_record(&ReplayRecord::Msg(ServerMsg::Snapshot { view: raw }))
        else {
            panic!("a snapshot record projects to a snapshot");
        };
        assert_eq!(axe_owners(&view), [SlotId(2), SlotId(3), SlotId(3)]);
    }
}
