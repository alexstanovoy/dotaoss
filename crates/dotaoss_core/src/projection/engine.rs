//! Team-perspective Fog-of-War projection for spectator [`WorldView`] snapshots and [`ServerMsg`]
//! streams (e.g. `.drp` replay playback and pretrain dataset projection).
//!
//! Mirrors `dotaoss_world`'s side-projection rules so no enemy private cooldowns, mutes, cast rates,
//! economy, aggro, tethers, talents, fogged forest/pool changes, global entity handles, or fogged
//! units leak across teams.

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};

use crate::disclosure::{
    attack_target, enemy_seat_hero_visible, has_sighted_state, infer_lotuses, knows_unit_event,
    lotus_next_growth, objective_actor, project_planted_trees, redact_fogged_objective,
    sees_rooted_tree, unit_attack_animation_ms, wear_disguise_activity, wear_sheet,
    wearer_only_stun, wearer_statuses, worn_attack_phase,
};
use crate::visibility::{
    breaks_disguise, finalize_ground_zones, item_used_visibility, jump_visibility,
    mischief_disguise, mischief_revealed_to, project_ground_zone, redact_item_used, redact_jump,
    team_knows_prognosticate, teleport_visible_to,
};
use dotaoss_proto::{
    AbilityId, AbilityView, Aim, Audience, Body, EffectId, EntityId, EventKind, Fixed, Heard,
    LotusTier, PlantedTreeView, PoolView, ProjectileView, SeenBy, ServerMsg, SideFacts, SlotId,
    Speaker, Team, TeleportView, Tick, Ticks, UnitKind, UnitView, Vec2, WorldView,
};

use crate::match_info::MatchGeometry;
use crate::vision::{ExtraSight, Sight, SightGround, SightViewers};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct LastRawSnapshot {
    pub(super) tick: Tick,
    pub(super) game_tick: Tick,
    pub(super) clock_shift: Ticks,
    pub(super) all_vision: bool,
    pub(super) players: Vec<(SlotId, Team, Option<EntityId>)>,
    pub(super) projectiles: Vec<ProjectileView>,
    pub(super) teleports: Vec<TeleportView>,
    pub(super) unit_viewers: Option<SightViewers>,
    pub(super) fallback_sources: Vec<(Vec2, Fixed, Option<crate::SightCone>)>,
}

impl LastRawSnapshot {
    pub(super) fn from_view(raw: &WorldView, team: Team, sight: Option<&SightGround>) -> Self {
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

    pub(super) fn player_team(&self, slot: SlotId) -> Option<Team> {
        self.players
            .iter()
            .find(|&&(s, _, _)| s == slot)
            .map(|&(_, team, _)| team)
    }
}

/// Visibility query abstraction: prefers a precomputed tick [`Sight`], then geometric
/// [`SightGround`] (terrain cliffs, `SightBlock` opaque walls and standing trees, Roshan pit,
/// flying vision, `vision_grant`, and `all_vision`), falling back to circular viewer sight
/// when no static map geometry is available.
pub(super) enum SightOracle<'a> {
    Precomputed {
        sight: &'a Sight,
        team: Team,
    },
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
        sources: Vec<(Vec2, Fixed, Option<crate::SightCone>)>,
    },
}

impl<'a> SightOracle<'a> {
    pub(super) fn from_view(
        raw: &'a WorldView,
        team: Team,
        precomputed: Option<&'a Sight>,
        ground: Option<&'a SightGround>,
        extra: &'a [ExtraSight],
    ) -> Self {
        if let Some(sight) = precomputed {
            return Self::Precomputed { sight, team };
        }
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

    pub(super) fn from_last(
        last: &LastRawSnapshot,
        team: Team,
        precomputed: Option<&'a Sight>,
        ground: Option<&'a SightGround>,
        extra: &[ExtraSight],
    ) -> Self {
        if let Some(sight) = precomputed {
            return Self::Precomputed { sight, team };
        }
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
            let max_vis = Fixed::from_int(crate::MAX_VISION);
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
    ) -> Vec<(Vec2, Fixed, Option<crate::SightCone>)> {
        let all_vision = raw.cheats.is_some_and(|c| c.all_vision);
        let max_vis = Fixed::from_int(crate::MAX_VISION);
        let mut sources = Vec::new();
        for u in &raw.units {
            let serves = u.team == team
                || (all_vision
                    && team != Team::Neutral
                    && matches!(u.team, Team::Radiant | Team::Dire));
            if serves && let Some(radius) = u.vision_radius.filter(|&radius| radius > Fixed::ZERO) {
                sources.push((u.pos, radius.min(max_vis), crate::SightCone::from_unit(u)));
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
            Self::Precomputed { .. } | Self::Geometric { .. } | Self::Prepared { .. } => {
                self.sees_circle(at, 0)
            }
            Self::Fallback { sources } => sources.iter().any(|&(pos, _, _)| pos == at),
        }
    }

    fn sees_circle(&self, center: Vec2, radius: i32) -> bool {
        match self {
            Self::Precomputed { sight, team } => sight.lit_circle(*team, center, radius),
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
                crate::circle_sight_probe(from, reach, center, radius)
                    .is_some_and(|at| crate::SightCone::permits(cone, from, at))
            }),
        }
    }

    fn static_trees(&self) -> Option<&[Vec2]> {
        match self {
            Self::Precomputed { sight, .. } => Some(sight.trees()),
            Self::Geometric { ground, .. } | Self::Prepared { ground, .. } => {
                Some(ground.geometry().trees())
            }
            Self::Fallback { .. } => None,
        }
    }

    fn schedule(&self) -> Option<crate::rules::MatchSchedule> {
        match self {
            Self::Precomputed { sight, .. } => Some(sight.schedule()),
            Self::Geometric { ground, .. } | Self::Prepared { ground, .. } => {
                Some(ground.geometry().schedule())
            }
            Self::Fallback { .. } => None,
        }
    }
}

pub(super) fn unit_is_illusion(unit: &UnitView) -> bool {
    unit.is_illusion || crate::disclosure::shown_illusion(&unit.effects)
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
        .any(|effect| crate::disclosure::public_illusion_effect(effect.id, effect.inflictor))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct RawUnitMeta {
    pub(super) team: Team,
    pub(super) kind: UnitKind,
    pub(super) pos: Vec2,
    pub(super) is_illusion: bool,
}

/// Optional stateful memory carried across ticks by [`super::SideProjector`].
pub(super) struct StatefulMemory<'a> {
    pub(super) enemy_sightings: &'a mut BTreeMap<SlotId, (u8, u32)>,
    pub(super) known_felled: &'a mut BTreeSet<u32>,
    pub(super) known_planted: &'a mut Vec<Vec2>,
    pub(super) known_planted_set: &'a mut BTreeSet<(i32, i32)>,
    pub(super) known_planted_states: &'a mut BTreeMap<u32, PlantedTreeView>,
    pub(super) planted_raw_to_local: &'a mut BTreeMap<u32, u32>,
    pub(super) next_planted_id: &'a mut u32,
    pub(super) known_pools: &'a mut BTreeMap<EntityId, PoolView>,
    pub(super) known_effect_caster_teams: &'a mut BTreeMap<(EntityId, EffectId), Team>,
    pub(super) extra_sights: &'a [ExtraSight],
    pub(super) prev_clock: Option<(Tick, Ticks)>,
    pub(super) prev_raw_units: &'a BTreeMap<EntityId, RawUnitMeta>,
    pub(super) prev_projectiles: &'a [ProjectileView],
    pub(super) prev_visible_units: &'a BTreeSet<EntityId>,
    pub(super) prev_disguise_bodies: &'a BTreeSet<EntityId>,
    pub(super) prev_teleports: &'a [TeleportView],
}

pub(super) struct ProjectedMeta {
    pub(super) raw_unit_meta: BTreeMap<EntityId, RawUnitMeta>,
    pub(super) visible_units: BTreeSet<EntityId>,
    pub(super) raw_disguise_groups: BTreeMap<SlotId, BTreeSet<EntityId>>,
    pub(super) raw_mischief_slots: BTreeSet<SlotId>,
    pub(super) visible_mischief_units: BTreeSet<EntityId>,
    pub(super) visible_disguise_illusions: BTreeMap<EntityId, Vec<EntityId>>,
    pub(super) disguise_bodies: BTreeSet<EntityId>,
    pub(super) disguised_heroes: BTreeSet<EntityId>,
    pub(super) skipped_level_up_runs: Vec<Vec<core::ops::Range<usize>>>,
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
///   `dotaoss_world`'s effect projection) and projectile sources/targets (preserving attack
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
/// For sequential streams (`.drp` replay playback / pretrain pipelines), prefer
/// [`super::SideProjector`], which also uses geometric vision, freezes enemy `PlayerView::level`
/// and forest/pool knowledge in fog, and remaps `EntityId`s into a per-team monotonic namespace.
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
    let (view, _) = project_view_inner(src, team, None, sight, None, facts);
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
        max_level: crate::ability_def(id).map_or(0, |def| def.max_level),
        cooldown_left: 0,
        mana_cost: None,
        range: None,
        aim: Aim::Own,
        passive: false,
        on: false,
        learnable: None,
        charges: 0,
        charge_restore_left: 0,
        courier_role: crate::ability_def(id).and_then(|def| def.courier_role),
    }
}

pub(super) fn project_view_inner(
    src: &WorldView,
    team: Team,
    precomputed: Option<&Sight>,
    sight: Option<&SightGround>,
    mut state: Option<StatefulMemory<'_>>,
    facts: Option<&SideFacts>,
) -> (WorldView, ProjectedMeta) {
    let extra_sights = state.as_ref().map_or(&[][..], |mem| mem.extra_sights);
    let oracle = SightOracle::from_view(src, team, precomputed, sight, extra_sights);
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
                        crate::exact_attack_speed(u),
                        actual_point,
                        crate::exact_attack_speed(real_sheet),
                        shown_point,
                        shown_backswing,
                    );
                }
                let hero_activity = real_sheet.activity;
                let hero_move_speed = real_sheet.move_speed;
                let hero_base_ms = real_sheet
                    .hero
                    .and_then(crate::hero_def)
                    .map_or(0, |def| def.unit.move_speed);
                let hero_attack_speed = crate::exact_attack_speed(real_sheet);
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
            crate::effect_def(effect.id).is_none_or(|def| {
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
                                && def.audience == crate::EffectAudience::CasterSide
                                && def.harmful
                                && matches!(unit_team, Team::Radiant | Team::Dire))
                            .then(|| unit_team.enemy())
                        })
                }) || (effect.id == EffectId::ILLUSION && public_illusion)
            })
        });
        u.is_illusion = crate::disclosure::shown_illusion(&u.effects);
        if u.team != team && is_illusion {
            crate::disclosure::redact_illusion_timer(&mut u.effects);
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
                crate::redact_neutral_runtime(neutral);
            }
            u.ability_layout_epoch = 0;
            u.active_item = None;
            u.cast_rates = None;
            if u.team != Team::Neutral {
                u.cast = None;
            }
            for ab in &mut u.abilities {
                crate::redact_enemy_ability(ab);
                ab.visible = crate::ability_visible(ab.id, false, |effect| {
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
                it.aim = crate::item_def(it.id).and_then(|def| def.aim);
                if let Some(rune) = &mut it.rune {
                    rune.ticks_left = None;
                }
                it.mana_cost = crate::item_def(it.id).map_or(0, |def| def.mana_cost);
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
                            oracle.sees_point(crate::CellGrid::cell_center(cell))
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
                            oracle.sees_point(crate::CellGrid::cell_center(cell))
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
                    *mem.next_planted_id = id.saturating_add(1);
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
                        oracle.sees_point(crate::CellGrid::cell_center(cell))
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

pub(super) struct EventProjectionCtx<'a> {
    pub(super) team: Team,
    pub(super) team_slots: &'a BTreeSet<SlotId>,
    pub(super) teleports: &'a [TeleportView],
    pub(super) prev_teleports: &'a [TeleportView],
    pub(super) visible_units: &'a BTreeSet<EntityId>,
    pub(super) visible_objects: &'a BTreeSet<EntityId>,
    pub(super) prev_visible_units: Option<&'a BTreeSet<EntityId>>,
    pub(super) prev_disguise_bodies: Option<&'a BTreeSet<EntityId>>,
    pub(super) raw_unit_meta: &'a BTreeMap<EntityId, RawUnitMeta>,
    pub(super) prev_raw_units: Option<&'a BTreeMap<EntityId, RawUnitMeta>>,
    pub(super) projectiles: &'a [ProjectileView],
    pub(super) prev_projectiles: &'a [ProjectileView],
    pub(super) scoreboard_units: &'a BTreeSet<EntityId>,
    pub(super) disguise_bodies: &'a BTreeSet<EntityId>,
    pub(super) disguised_heroes: &'a BTreeSet<EntityId>,
    pub(super) visible_mischief_units: &'a BTreeSet<EntityId>,
    pub(super) visible_disguise_illusions: &'a BTreeMap<EntityId, Vec<EntityId>>,
    pub(super) oracle: &'a SightOracle<'a>,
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

pub(super) fn sort_level_up_runs(events: &mut [EventKind], runs: &[core::ops::Range<usize>]) {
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

pub(super) fn project_events_inner(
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
                let announced = kind.and_then(|kind| crate::announced_fall(kind, is_seated_hero));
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
                crate::visibility::project_scene_event(&mut ev, ctx.team)
            }
            EventKind::AbilityCast {
                caster, audience, ..
            } => {
                let delivered = audience.is_some()
                    || (ctx.visible_units.contains(caster)
                        && !ctx.visible_mischief_units.contains(caster));
                delivered && crate::visibility::project_scene_event(&mut ev, ctx.team)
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
                crate::visibility::redact_item_proc(carrier, target, show_carrier, show_target)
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
                crate::item_def(*item).is_some_and(|def| def.public_loot)
            }
            EventKind::ItemPlaced { item, .. } => {
                crate::item_def(*item).is_some_and(|def| def.public_placement)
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
pub(super) fn project_events_for_team(
    events: &[EventKind],
    view: &WorldView,
    team: Team,
) -> Vec<EventKind> {
    project_events_for_team_with_sight(events, view, team, None)
}

/// Like [`project_events_for_team`], using geometric [`SightGround`] visibility when available.
#[must_use]
pub(super) fn project_events_for_team_with_sight(
    events: &[EventKind],
    view: &WorldView,
    team: Team,
    sight: Option<&SightGround>,
) -> Vec<EventKind> {
    let oracle = SightOracle::from_view(view, team, None, sight, &[]);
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
/// entity handle, and for a snapshot: a team's snapshot is made by [`super::SideProjector`], which
/// has the side facts of its tick.
#[must_use]
pub(super) fn project_msg_for_team_with_view(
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

pub(super) fn project_heard(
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
        && crate::ping_fault(ping)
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
