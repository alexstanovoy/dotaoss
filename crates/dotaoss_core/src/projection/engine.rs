//! Team-perspective Fog-of-War projection for spectator [`WorldView`] snapshots and [`ServerMsg`]
//! streams (e.g. `.drp` replay playback and pretrain dataset projection).
//!
//! Mirrors `dotaoss_world`'s side-projection rules so no enemy private cooldowns, mutes, cast rates,
//! economy, aggro, tethers, talents, fogged forest/pool changes, global entity handles, or fogged
//! units leak across teams.

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};

use crate::disclosure::{
    ZoneKeyMap, attack_target, enemy_seat_hero_visible, has_sighted_state, infer_lotuses,
    knows_unit_event, objective_actor, project_planted_trees, redact_fogged_objective,
    sees_rooted_tree, unit_attack_animation_ms, wear_disguise_activity, wear_sheet,
    wearer_only_stun, wearer_statuses, worn_attack_phase,
};
use crate::visibility::{
    MischiefCreepForm, MischiefFlagbearerAura, breaks_disguise, finalize_ground_zones,
    inflictor_hides_fogged_target, item_used_visibility, jump_visibility, merge_mischief_trees,
    mischief_creep_disguise, mischief_creep_mimic_radius, mischief_revealed_to,
    project_ground_zones_into, project_mischief_trees, redact_item_used, redact_jump,
    team_knows_prognosticate, teleport_visible_to,
};
use dotaoss_proto::{
    AbilityId, AbilityView, ActivityFlags, Aim, Audience, Body, CreepTier, EffectId, EntityId,
    EventKind, Fixed, Heard, LaterFact, PlantedTreeView, PoolView, ProjectileView, SeenBy,
    SideFacts, SlotId, Speaker, StatusFlags, Team, TeleportView, Tick, Ticks, UnitKind, UnitView,
    Vec2, WorldView,
};

fn raw_teleports(view: &WorldView) -> impl Iterator<Item = TeleportView> + '_ {
    view.teleports
        .iter()
        .copied()
        .chain(view.later.iter().filter_map(|fact| match *fact {
            LaterFact::ExtraTeleport(tp) => Some(tp),
            _ => None,
        }))
}

use crate::match_info::MatchGeometry;
use crate::vision::{ExtraSight, Sight, SightGround, SightViewers};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct LastRawSnapshot {
    pub(super) tick: Tick,
    pub(super) clock_game: i32,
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
            tick: raw.tick,
            clock_game: raw.clock.game,
            all_vision: raw.cheats.is_some_and(|c| c.all_vision),
            players: raw
                .players
                .iter()
                .map(|pl| (pl.slot, pl.team, pl.unit))
                .collect(),
            projectiles: raw.projectiles.clone(),
            teleports: raw_teleports(raw).collect(),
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
        extra: &'a [ExtraSight],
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
            return Self::Precomputed { sight, team, extra };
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
        extra: &'a [ExtraSight],
    ) -> Self {
        if let Some(sight) = precomputed {
            return Self::Precomputed { sight, team, extra };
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
            if serves && let Some(radius) = u.vision_radius().filter(|&radius| radius > Fixed::ZERO)
            {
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
            Self::Precomputed { sight, team, extra } => {
                sight.lit_circle_with_extra(*team, center, radius, extra)
            }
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
    let hidden_body =
        !unit.has_world_body() && !unit.effects.iter().any(|e| e.id == EffectId::WAVEFORM);
    unit.team != team
        && (hidden_body
            || (!all_vision
                && unit.effects.iter().any(|e| {
                    matches!(
                        e.id,
                        EffectId::SHADOW_DANCE
                            | EffectId::DEPTH_SHROUD
                            | EffectId::BLUR_ACTIVE
                            | EffectId::RUNE_DISGUISE
                    )
                })))
}

fn is_mischief_enemy(unit: &UnitView, team: Team, raw: &WorldView) -> bool {
    unit.team != team
        && unit.effects.iter().any(|effect| match effect.id {
            EffectId::WUKONGS_COMMAND_SOLDIER | EffectId::TRANSFIGURATION_HIDDEN => true,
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
    pub(super) owner: Option<SlotId>,
    pub(super) is_illusion: bool,
    pub(super) hidden_body: bool,
    pub(super) spot_named_hidden: bool,
    pub(super) solar_guardian_air: bool,
}

/// Optional stateful memory carried across ticks by [`super::SideProjector`].
pub(super) struct StatefulMemory<'a> {
    pub(super) enemy_sightings: &'a mut BTreeMap<SlotId, (u8, Tick)>,
    pub(super) illusion_sheets: &'a mut BTreeMap<EntityId, crate::disclosure::CachedHeroSheet>,
    pub(super) known_felled: &'a mut BTreeSet<u32>,
    pub(super) known_planted: &'a mut BTreeMap<u32, PlantedTreeView>,
    pub(super) planted_raw_to_local: &'a mut BTreeMap<u32, u32>,
    pub(super) mischief_tree_ids: &'a mut BTreeMap<EntityId, u32>,
    pub(super) next_planted_id: &'a mut u32,
    pub(super) zone_keys: &'a mut ZoneKeyMap,
    pub(super) known_pools: &'a mut BTreeMap<EntityId, PoolView>,
    pub(super) known_effect_caster_teams: &'a mut BTreeMap<(EntityId, EffectId), Team>,
    pub(super) mischief_forms: &'a mut BTreeMap<EntityId, Option<MischiefCreepForm>>,
    pub(super) extra_sights: &'a [ExtraSight],
    pub(super) prev_clock_game: Option<i32>,
    pub(super) prev_raw_units: &'a BTreeMap<EntityId, RawUnitMeta>,
    pub(super) prev_projectiles: &'a [ProjectileView],
    pub(super) prev_visible_units: &'a BTreeSet<EntityId>,
    pub(super) prev_disguise_bodies: &'a BTreeSet<EntityId>,
    pub(super) prev_teleports: &'a [TeleportView],
}

pub(super) struct ProjectedMeta {
    pub(super) raw_unit_meta: BTreeMap<EntityId, RawUnitMeta>,
    pub(super) visible_units: BTreeSet<EntityId>,
    pub(super) open_mischief_units: BTreeSet<EntityId>,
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
///   unsighted `planted_trees`, and unsighted `pools` lotus counts.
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
    let mut view = WorldView::default();
    let _ = project_view_inner_into(src, team, None, sight, None, facts, &mut view);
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
pub(super) struct UnitVisibility {
    pub(super) raw_unit_meta: BTreeMap<EntityId, RawUnitMeta>,
    pub(super) visible_units: BTreeSet<EntityId>,
    real_enemy_slots: BTreeMap<EntityId, SlotId>,
    pub(super) disguise_bodies: BTreeSet<EntityId>,
    pub(super) disguised_heroes: BTreeSet<EntityId>,
    disguise_groups: BTreeMap<SlotId, BTreeSet<EntityId>>,
    mischief_slots: BTreeSet<SlotId>,
    seats_with_images: BTreeSet<SlotId>,
    pub(super) visible_mischief_units: BTreeSet<EntityId>,
    disguising_illusion_slots: BTreeMap<EntityId, SlotId>,
    pub(super) visible_disguise_illusions: BTreeMap<EntityId, Vec<EntityId>>,
}

pub(super) fn unit_visibility(
    raw: &WorldView,
    team: Team,
    facts: Option<&SideFacts>,
) -> UnitVisibility {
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
                owner: u.owner,
                is_illusion,
                hidden_body: (u.statuses.bits
                    & (StatusFlags::HIDDEN_BODY | StatusFlags::OUT_OF_GAME))
                    != 0,
                spot_named_hidden: u.effects.iter().any(|e| {
                    matches!(
                        e.id,
                        EffectId::PHASE_SHIFT
                            | EffectId::FIRE_REMNANT_DASH
                            | EffectId::SLEIGHT_OF_FIST_CASTER
                            | EffectId::BALL_LIGHTNING
                    )
                }),
                solar_guardian_air: u
                    .effects
                    .iter()
                    .any(|e| e.id == EffectId::SOLAR_GUARDIAN_AIR),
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
        if is_mischief_enemy(u, team, raw) {
            if visible {
                units.disguise_bodies.insert(u.id);
                units.visible_mischief_units.insert(u.id);
            }
            if let Some(&slot) = units.real_enemy_slots.get(&u.id) {
                units.mischief_slots.insert(slot);
                units.disguise_groups.entry(slot).or_default().insert(u.id);
                if visible {
                    units.disguised_heroes.insert(u.id);
                }
            }
        } else if !units.real_enemy_slots.contains_key(&u.id)
            && u.effects.iter().any(|e| e.id == EffectId::ILLUSION)
            && !is_public_enemy_illusion(u)
            && let Some(slot) = image_slot
        {
            let group = units.disguise_groups.entry(slot).or_default();
            group.insert(u.id);
            if visible {
                units.disguising_illusion_slots.insert(u.id, slot);
            }
            if let Some(real_id) = raw.player(slot).and_then(|p| p.unit) {
                group.insert(real_id);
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
    for (&slot, bodies) in &units.disguise_groups {
        if units.seats_with_images.contains(&slot) {
            units.disguise_bodies.extend(bodies.iter().copied());
            if let Some(real_id) = raw.player(slot).and_then(|p| p.unit) {
                units.disguised_heroes.insert(real_id);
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
        id,
        level: None,
        max_level: crate::ability_def(id).map_or(0, |def| def.max_level),
        aim: Aim::Own,
        passive: false,
        on: false,
        own: None,
    }
}

pub(super) fn project_view_inner_into(
    src: &WorldView,
    team: Team,
    precomputed: Option<&Sight>,
    sight: Option<&SightGround>,
    mut state: Option<StatefulMemory<'_>>,
    facts: Option<&SideFacts>,
    out: &mut WorldView,
) -> ProjectedMeta {
    let extra_sights = state.as_ref().map_or(&[][..], |mem| mem.extra_sights);
    let oracle = SightOracle::from_view(src, team, precomputed, sight, extra_sights);
    let UnitVisibility {
        raw_unit_meta,
        mut visible_units,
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

    let mimic_radius = mischief_creep_mimic_radius();
    let near_lane_creep = |u: &UnitView| -> Option<MischiefCreepForm> {
        let near_any_lane_creep = src.units.iter().any(|other| {
            crate::kind_def(other.kind).lane_creep
                && other.hp > 0
                && other.pos.within(u.pos, mimic_radius)
        });
        if !near_any_lane_creep {
            return None;
        }
        // Mischief always draws an allied melee lane creep, so copy tier and upgrades only from
        // the nearest living allied melee or flagbearer creep (falling back to the nearest one
        // anywhere on the map when hiding beside a ranged or enemy creep).
        let best = src
            .units
            .iter()
            .filter(|other| {
                other.team == u.team
                    && other.hp > 0
                    && matches!(other.kind, UnitKind::CreepMelee | UnitKind::CreepFlagbearer)
            })
            .min_by_key(|other| (other.pos.distance_squared(u.pos), other.id));
        let Some(best) = best else {
            return Some(MischiefCreepForm {
                tier: CreepTier::Normal,
                upgrades: crate::lane_creep_upgrade_steps(src.clock.game, oracle.schedule()),
            });
        };
        let tier = best.creep_tier.unwrap_or(CreepTier::Normal);
        let upgrades = if tier == CreepTier::Mega {
            0
        } else {
            crate::lane_creep_def_for_tier(best.kind, tier)
                .filter(|def| def.per_upgrade.hp > 0)
                .map_or_else(
                    || crate::lane_creep_upgrade_steps(src.clock.game, oracle.schedule()),
                    |def| ((best.max_hp - def.max_hp).max(0) / def.per_upgrade.hp) as u32,
                )
                .min(crate::rules::WAVE_UPGRADE_CAP)
        };
        Some(MischiefCreepForm { tier, upgrades })
    };
    if let Some(mem) = state.as_mut() {
        let mut active_mischief = BTreeSet::new();
        for u in &src.units {
            if u.effects
                .iter()
                .any(|e| e.id == EffectId::MISCHIEF_TRANSFORM)
            {
                active_mischief.insert(u.id);
                mem.mischief_forms
                    .entry(u.id)
                    .or_insert_with(|| near_lane_creep(u));
            }
        }
        mem.mischief_forms
            .retain(|id, _| active_mischief.contains(id));
    }
    let mut open_mischief_units: BTreeSet<EntityId> = BTreeSet::new();
    let mut mischief_creep_forms: BTreeMap<EntityId, MischiefCreepForm> = BTreeMap::new();
    let mut mischief_trees: Vec<(EntityId, Vec2)> = Vec::new();
    for u in &src.units {
        if !visible_mischief_units.contains(&u.id) {
            continue;
        }
        let has_transform = u
            .effects
            .iter()
            .any(|e| e.id == EffectId::MISCHIEF_TRANSFORM);
        let creep_form = if has_transform {
            state.as_ref().map_or_else(
                || near_lane_creep(u),
                |mem| mem.mischief_forms.get(&u.id).copied().flatten(),
            )
        } else {
            None
        };
        if let Some(form) = creep_form {
            mischief_creep_forms.insert(u.id, form);
        } else {
            open_mischief_units.insert(u.id);
            if has_transform {
                mischief_trees.push((u.id, u.pos));
            }
        }
    }
    // Unified unit-visibility predicate: heroes disguised as non-units (open-ground Mischief
    // tree or Transfiguration hidden inside Wukong's Command) are removed from `visible_units`
    // so view projection, event projection, and order remapping all agree with live `shows_unit`.
    for id in &open_mischief_units {
        visible_units.remove(id);
    }
    // Opposing hero portals (Fiend's Gate) are disclosed only by sight of each endpoint.
    for u in &src.units {
        if u.kind == UnitKind::TwinGate
            && u.team != Team::Neutral
            && u.team != team
            && u.seen_by.is_none()
            && !oracle.sees_point(u.pos)
        {
            visible_units.remove(&u.id);
        }
    }
    let shown_unit = |id: EntityId| visible_units.contains(&id);

    out.tick = src.tick;
    out.viewer = Some(team);
    {
        let mut written = 0usize;
        for unit in src.units.iter().filter(|u| shown_unit(u.id)) {
            if let Some(dst) = out.units.get_mut(written) {
                dst.clone_from(unit);
            } else {
                out.units.push(unit.clone());
            }
            written += 1;
        }
        out.units.truncate(written);
    }
    out.projectiles.clear();
    out.projectiles.extend(
        src.projectiles
            .iter()
            .filter(|p| p.seen_by.is_none_or(|s| s.by(team)))
            .cloned(),
    );
    {
        let mut written = 0usize;
        for pl in &src.players {
            if let Some(dst) = out.players.get_mut(written) {
                if pl.team == team {
                    dst.clone_from(pl);
                } else {
                    *dst = dotaoss_proto::PlayerView { own: None, ..*pl };
                }
            } else if pl.team == team {
                out.players.push(pl.clone());
            } else {
                out.players
                    .push(dotaoss_proto::PlayerView { own: None, ..*pl });
            }
            written += 1;
        }
        out.players.truncate(written);
    }
    out.felled_trees.clear();
    if state.is_none() {
        out.felled_trees.extend_from_slice(&src.felled_trees);
    }
    out.planted_trees.clear();
    if state.is_none() {
        out.planted_trees.extend_from_slice(&src.planted_trees);
    }
    out.loot.clear();
    out.loot.extend(
        src.loot
            .iter()
            .filter(|l| l.seen_by.is_none_or(|s| s.by(team)))
            .copied(),
    );
    out.aggro.clone_from(&src.aggro);
    out.order_delays.clone_from(&src.order_delays);
    out.skipped_ticks.clone_from(&src.skipped_ticks);
    out.stock.clear();
    out.stock
        .extend(src.stock.iter().filter(|s| s.team == team).copied());
    out.talents.clone_from(&src.talents);
    out.glyphs.clone_from(&src.glyphs);
    {
        let mut written = 0usize;
        for scan in src.scans.iter().filter(|s| s.team == team) {
            if let Some(dst) = out.scans.get_mut(written) {
                dst.team = scan.team;
                dst.charges = scan.charges;
                dst.next_charge_in = scan.next_charge_in;
                dst.radars.clone_from(&scan.radars);
            } else {
                out.scans.push(scan.clone());
            }
            written += 1;
        }
        out.scans.truncate(written);
    }
    out.clock = src.clock;
    out.scores = src.scores;
    out.runes.clear();
    out.runes.extend(
        src.runes
            .iter()
            .filter(|r| r.seen_by.is_none_or(|s| s.by(team)))
            .copied(),
    );
    out.pools.clone_from(&src.pools);
    out.lairs.clone_from(&src.lairs);
    out.tethers.clear();
    out.tethers
        .extend(src.tethers.iter().filter(|t| t.viewer == team).cloned());
    out.cheats = src.cheats;
    out.predicted_power_rune = src.predicted_power_rune;
    out.relocate_warnings.clone_from(&src.relocate_warnings);
    out.portals.clear();
    for portal in &src.portals {
        if let Some(projected) = crate::visibility::project_portal_for_viewer(
            Some(team),
            *portal,
            |at| oracle.sees_point(at),
            shown_unit,
        ) {
            out.portals.push(projected);
        }
    }
    out.sights.clear();
    out.sights
        .extend(src.sights.iter().filter(|s| s.team == team).copied());
    out.pause = src.pause;
    crate::visibility::project_later_facts(
        Some(team),
        &src.later,
        &mut out.later,
        |at| oracle.sees_point(at),
        |id| visible_units.contains(&id) && !visible_mischief_units.contains(&id),
    );
    let watchers_awake = src.clock.game >= crate::OBJECTIVES_OPEN_AFTER_HORN as i32;
    let v = out;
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

    // Keep each opposing disguising illusion's hero sheet cached beside projector state:
    // captured from the hero's redacted row at creation and refreshed only when this side sees
    // the real hero (never from fogged updates).
    if let Some(mem) = state.as_mut() {
        let tick_rate = oracle
            .schedule()
            .map_or(crate::rules::TICKS_PER_SECOND, |s| {
                u32::from(s.tick_rate().per_second())
            });
        mem.illusion_sheets.retain(|ill, _| {
            raw_disguise_groups.iter().any(|(&slot, bodies)| {
                src.player(slot).and_then(|p| p.unit) != Some(*ill) && bodies.contains(ill)
            })
        });
        let raw_ill_state = |id: EntityId| {
            src.units
                .iter()
                .find(|u| u.id == id)
                .map_or((0, Fixed::ZERO, Fixed::ZERO), |u| {
                    (u.mana, u.mana_regen, u.evasion)
                })
        };
        let make_cached_sheet =
            |hero: &UnitView, bar_applied: bool, ill_mana: i32, ill_evasion: Fixed| {
                let mut body = hero.clone();
                if !bar_applied && let Some(facts) = facts {
                    tell_enemy_bars(core::slice::from_mut(&mut body), team, &facts.enemy_bars);
                }
                let base_move_speed = body
                    .hero
                    .and_then(crate::hero_def)
                    .map_or(0, |def| def.unit.move_speed);
                let (attack_point_ms, attack_backswing_ms) =
                    unit_attack_animation_ms(&body).unwrap_or((0, 0));
                crate::disclosure::CachedHeroSheet::from_hero(
                    body,
                    base_move_speed,
                    attack_point_ms,
                    attack_backswing_ms,
                    ill_mana,
                    ill_evasion,
                    src.tick,
                )
            };
        for (&slot, bodies) in &raw_disguise_groups {
            let Some(real_id) = src.player(slot).and_then(|p| p.unit) else {
                continue;
            };
            if !bodies.iter().any(|&id| id != real_id) {
                continue;
            }
            if let Some(real_sheet) = visible_real_enemy_sheets.get(&slot) {
                let template = make_cached_sheet(real_sheet, true, 0, Fixed::ZERO);
                for &ill in bodies {
                    if ill == real_id {
                        continue;
                    }
                    let (ill_mana, ill_regen, ill_evasion) = raw_ill_state(ill);
                    match mem.illusion_sheets.entry(ill) {
                        std::collections::btree_map::Entry::Occupied(mut entry) => {
                            entry.get_mut().refresh_from_hero(
                                template.clone(),
                                ill_mana,
                                ill_regen,
                                ill_evasion,
                                src.tick,
                                tick_rate,
                            );
                        }
                        std::collections::btree_map::Entry::Vacant(entry) => {
                            entry.insert(make_cached_sheet(
                                real_sheet,
                                true,
                                ill_mana,
                                ill_evasion,
                            ));
                        }
                    }
                }
            } else {
                for &ill in bodies {
                    if ill != real_id
                        && let Some(sheet) = mem.illusion_sheets.get_mut(&ill)
                    {
                        let (ill_mana, ill_regen, _) = raw_ill_state(ill);
                        sheet.advance_mana(ill_mana, ill_regen, src.tick, tick_rate);
                    }
                }
                if let Some(raw_hero) = src.units.iter().find(|u| u.id == real_id) {
                    let has_prev = !mem.prev_raw_units.is_empty();
                    let born_now =
                        |ill: EntityId| has_prev && !mem.prev_raw_units.contains_key(&ill);
                    for &ill in bodies {
                        if ill != real_id
                            && !mem.illusion_sheets.contains_key(&ill)
                            && born_now(ill)
                        {
                            let (ill_mana, _, ill_evasion) = raw_ill_state(ill);
                            mem.illusion_sheets.insert(
                                ill,
                                make_cached_sheet(raw_hero, false, ill_mana, ill_evasion),
                            );
                        }
                    }
                }
            }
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

    let fallback_creep_upgrades =
        crate::lane_creep_upgrade_steps(src.clock.game, oracle.schedule());
    let flagbearer_reach =
        Fixed::from_int(crate::rules::FLAGBEARER_AURA_RADIUS + crate::rules::MELEE_CREEP_BOUND);
    let flagbearer_mr_pct = crate::flagbearer_aura_magic_resist_pct(src.clock.game);
    for u in &mut v.units {
        if visible_mischief_units.contains(&u.id) {
            let moving = (u.activity.modifiers.bits & ActivityFlags::MOVING) != 0;
            let form = mischief_creep_forms
                .get(&u.id)
                .copied()
                .unwrap_or(MischiefCreepForm {
                    tier: CreepTier::Normal,
                    upgrades: fallback_creep_upgrades,
                });
            let mut flagbearer_aura: Option<MischiefFlagbearerAura> = None;
            for other in &src.units {
                if other.kind != UnitKind::CreepFlagbearer
                    || other.team != u.team
                    || other.hp <= 0
                    || (other.statuses.bits & StatusFlags::OUT_OF_GAME) != 0
                    || !other.pos.within(u.pos, flagbearer_reach)
                {
                    continue;
                }
                let broken = (other.statuses.bits & StatusFlags::BROKEN) != 0;
                let candidate = MischiefFlagbearerAura {
                    caster: shown_unit(other.id).then_some(other.id),
                    broken,
                    magic_resist_pct: flagbearer_mr_pct,
                };
                if !broken || flagbearer_aura.is_none_or(|prev| prev.broken) {
                    flagbearer_aura = Some(candidate);
                }
            }
            *u = mischief_creep_disguise(
                u.id,
                u.pos,
                u.facing,
                u.team,
                form,
                moving,
                flagbearer_aura,
            );
            continue;
        }
        // Use the visible hero's sheet before redacting private fields. In fog, keep the
        // illusion's spawn sheet and mask its controller to the mimicked hero's slot.
        if let Some(&slot) = disguising_illusion_slots.get(&u.id) {
            if let Some(real_sheet) = visible_real_enemy_sheets.get(&slot) {
                let raw_ill_mana = u.mana;
                let raw_ill_max_mana = u.max_mana;
                let illusion_moving = (u.activity.modifiers.bits & ActivityFlags::MOVING) != 0;
                if let (Some((actual_point, _)), Some((shown_point, shown_backswing))) = (
                    unit_attack_animation_ms(u),
                    unit_attack_animation_ms(real_sheet),
                ) {
                    u.action = worn_attack_phase(
                        u.action,
                        src.tick,
                        u.attack_speed,
                        actual_point,
                        real_sheet.attack_speed,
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
                let hero_attack_speed = real_sheet.attack_speed;
                wear_sheet(u, real_sheet.clone());
                u.activity = wear_disguise_activity(
                    hero_activity,
                    illusion_moving,
                    hero_move_speed,
                    hero_base_ms,
                    hero_attack_speed,
                    u.action.map(|action| action.phase),
                );
                if let Some(cached) = state
                    .as_ref()
                    .and_then(|mem| mem.illusion_sheets.get(&u.id))
                {
                    u.mana = cached.shown_mana(raw_ill_mana, raw_ill_max_mana);
                }
            } else if let Some(cached) = state
                .as_ref()
                .and_then(|mem| mem.illusion_sheets.get(&u.id))
            {
                let actual_point = unit_attack_animation_ms(u).map_or(0, |(pt, _)| pt);
                crate::disclosure::apply_cached_hero_sheet(
                    u,
                    src.tick,
                    u.attack_speed,
                    actual_point,
                    cached,
                );
            } else {
                u.owner = Some(slot);
            }
        }
        u.seen_by = None;
        let infested = u
            .effects
            .iter()
            .any(|effect| matches!(effect.id, EffectId::INFEST | EffectId::INFEST_EFFECT));
        if u.host
            .is_some_and(|host| !shown_unit(host) || (u.team != team && infested))
        {
            u.host = None;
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
                if def.audience == crate::EffectAudience::Hidden {
                    return false;
                }
                if def.hidden && !def.shown_in_world && unit_team != team {
                    return false;
                }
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
                let self_opposing = u.team != team && c == u.id;
                let disguised_stateless = state.is_none() && disguise_bodies.contains(&c);
                if !shown_unit(c) || self_opposing || disguised_stateless {
                    e.caster = None;
                }
            }
        }
        if u.team != team {
            // Single-line `own = None` fog redaction: every private unit field lives in `own`.
            u.own = None;
            crate::redact_enemy_cast(u);
            if let Some(neutral) = &mut u.neutral {
                crate::redact_neutral_runtime(neutral);
            }
            let look = u.look;
            for ab in &mut u.abilities {
                crate::redact_enemy_ability_for_look(ab, look);
            }
            for it in u.items.iter_mut().flatten().chain(&mut u.town_portal) {
                it.own = None;
                it.aim = crate::item_def(it.id).and_then(|def| def.aim);
            }
            if has_sighted_state(u) && !oracle.sees_point(u.pos) {
                redact_fogged_objective(u, team, watchers_awake);
            }
        } else {
            u.retain_deny_issuers(shown_unit);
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
    if state.is_none() {
        for u in &mut v.units {
            for (idx, effect) in u.effects.iter_mut().enumerate() {
                effect.key = (idx as u32).saturating_add(1);
            }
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
            && (!shown_unit(s)
                || (state.is_none()
                    && p.team != team
                    && p.inflictor.is_some()
                    && disguise_bodies.contains(&s)))
        {
            p.source = None;
        }
        if let Some(t) = p.target
            && !shown_unit(t)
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
        let player_controlled = u_kind == UnitKind::Hero || user.owner.is_some();
        let raw_target = entry.target;
        if raw_target.is_some_and(|t| !shown_unit(t)) {
            entry.chasing = false;
        }
        if !own {
            entry.swing = None;
        }
        if !own && player_controlled {
            // Opposing player-controlled units withhold their target until the first swing starts.
            if !entry.engaged {
                entry.target = None;
            }
            entry.draw_wait = None;
        }
        if !matches!(u_kind, UnitKind::Hero | UnitKind::Tower) {
            entry.draw_wait = None;
        }
        if entry
            .target
            .is_some_and(|t| !shown_unit(t) && !visible_objects.contains(&t))
        {
            entry.target = None;
        }
        if entry.target.is_none() {
            entry.held_for = None;
            entry.engaged = false;
        }
        if entry
            .swing
            .is_some_and(|s| !shown_unit(s.target) && !visible_objects.contains(&s.target))
        {
            entry.swing = None;
        }
        let quiet = entry.target.is_none()
            && entry.swing.is_none()
            && !entry.aggressive
            && !entry.chasing
            && entry.draw_wait.is_none_or(|w| w == Ticks::ZERO)
            && !entry.returning;
        !quiet
    });

    // Forest (`felled_trees`, `planted_trees`) and Lotus `pools` FoW.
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
        v.felled_trees.clear();
        v.felled_trees.extend(mem.known_felled.iter().copied());
        v.planted_trees = project_planted_trees(
            mem.known_planted,
            mem.planted_raw_to_local,
            mem.next_planted_id,
            &src.planted_trees,
            |p| oracle.sees_point(p),
        );
        // Open-ground Mischief tree disguises share the viewer's monotonic `next_planted_id`
        // counter so planting a real tree never shifts the fake tree's ID. Because a disguised
        // hero is a living unit rather than a remembered map tree, losing sight drops the entry
        // immediately and re-spotting him after fog assigns a fresh tree ID.
        project_mischief_trees(
            mem.mischief_tree_ids,
            mem.next_planted_id,
            &mut v.planted_trees,
            &mut mischief_trees,
        );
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
        v.planted_trees.retain(|st| oracle.sees_point(st.pos));
        for (idx, st) in v.planted_trees.iter_mut().enumerate() {
            st.id = idx as u32;
        }
        let mut next_id = v.planted_trees.len() as u32;
        merge_mischief_trees(&mut v.planted_trees, &mut mischief_trees, |_| {
            let id = next_id;
            next_id = id.saturating_add(1);
            id
        });
    }
    let schedule = oracle.schedule();
    let horn = schedule.map_or(0, |schedule| schedule.horn().index());
    let game_tick_of = |game: i32| -> u32 {
        (i64::from(horn) + i64::from(game)).clamp(0, i64::from(u32::MAX)) as u32
    };
    let clock = game_tick_of(src.clock.game);
    let before = state
        .as_ref()
        .and_then(|mem| mem.prev_clock_game)
        .map_or_else(
            || {
                if src.clock.game <= -(horn as i32) {
                    0
                } else {
                    clock.saturating_sub(1)
                }
            },
            |prev_game| {
                if src.clock.game >= prev_game && src.clock.game - prev_game <= 1 {
                    game_tick_of(prev_game)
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
            pool.lotuses = schedule.map_or(held, |schedule| {
                let tier = crate::pool_tier(before, schedule);
                infer_lotuses(held, tier, before, clock, schedule)
            });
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
            // Single-line `own = None` fog redaction: every private seat field lives in `own`.
            pl.own = None;
        }
    }

    v.order_delays.retain(|d| team_slots.contains(&d.slot));

    for g in &mut v.glyphs {
        if g.team != team {
            g.ready_after = None;
            g.charges = None;
        }
    }

    v.talents.retain_mut(|t| {
        if team_slots.contains(&t.slot) {
            return true;
        }
        let visible_enemy = v
            .players
            .iter()
            .any(|pl| pl.slot == t.slot && pl.unit.is_some());
        if visible_enemy {
            t.may_learn = None;
            t.may_learn_attribute_bonus = None;
            true
        } else {
            false
        }
    });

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

    v.teleports.clear();
    let mut seen_tp_slots = 0u32;
    for tp in raw_teleports(src) {
        let bit = 1u32.checked_shl(u32::from(tp.slot.index())).unwrap_or(0);
        if (seen_tp_slots & bit) != 0 {
            continue;
        }
        if teleport_visible_to(team, tp.team, || {
            shown_unit(tp.building) && oracle.sees_action_point(tp.destination)
        }) {
            seen_tp_slots |= bit;
            v.teleports.push(tp);
        }
    }

    v.ground_zones.clear();
    for &zone in &src.ground_zones {
        project_ground_zones_into(
            zone,
            team,
            |at, radius| oracle.sees_circle(at, radius),
            shown_unit,
            &mut v.ground_zones,
        );
    }
    finalize_ground_zones(Some(team), &mut v.ground_zones);
    if let Some(mem) = state.as_mut() {
        mem.zone_keys.remap_zones(&mut v.ground_zones);
    } else {
        for (idx, zone) in v.ground_zones.iter_mut().enumerate() {
            zone.id = (idx as u32).saturating_add(1);
        }
    }

    let scoreboard_units: BTreeMap<EntityId, Team> = src
        .players
        .iter()
        .filter_map(|p| p.unit.map(|uid| (uid, p.team)))
        .collect();

    let mut skipped_level_up_runs = Vec::with_capacity(v.skipped_ticks.len());
    if !v.skipped_ticks.is_empty() {
        let raw_tps: Vec<TeleportView> = raw_teleports(src).collect();
        let ev_ctx = EventProjectionCtx {
            team,
            team_slots: &team_slots,
            teleports: &raw_tps,
            prev_teleports: state.as_ref().map_or(&[], |m| m.prev_teleports),
            visible_units: &visible_units,
            visible_objects: &visible_objects,
            prev_visible_units: state.as_ref().map(|m| m.prev_visible_units),
            prev_disguise_bodies: state
                .as_ref()
                .map(|m| EntitySet::Tree(m.prev_disguise_bodies)),
            raw_unit_meta: &raw_unit_meta,
            prev_raw_units: state.as_ref().map(|m| m.prev_raw_units),
            projectiles: &src.projectiles,
            prev_projectiles: state.as_ref().map_or(&[], |m| m.prev_projectiles),
            scoreboard_units: &scoreboard_units,
            disguise_bodies: EntitySet::Tree(&disguise_bodies),
            disguised_heroes: EntitySet::Tree(&disguised_heroes),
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

    ProjectedMeta {
        raw_unit_meta,
        visible_units,
        open_mischief_units,
        raw_disguise_groups,
        raw_mischief_slots,
        visible_mischief_units,
        visible_disguise_illusions,
        disguise_bodies,
        disguised_heroes,
        skipped_level_up_runs,
    }
}

#[derive(Clone, Copy)]
pub(super) enum EntitySet<'a> {
    Tree(&'a BTreeSet<EntityId>),
    Sorted(&'a [EntityId]),
}

impl EntitySet<'_> {
    #[inline]
    pub(super) fn contains(&self, id: &EntityId) -> bool {
        match *self {
            Self::Tree(set) => set.contains(id),
            Self::Sorted(slice) => slice.binary_search(id).is_ok(),
        }
    }
}

pub(super) struct EventProjectionCtx<'a> {
    pub(super) team: Team,
    pub(super) team_slots: &'a BTreeSet<SlotId>,
    pub(super) teleports: &'a [TeleportView],
    pub(super) prev_teleports: &'a [TeleportView],
    pub(super) visible_units: &'a BTreeSet<EntityId>,
    pub(super) visible_objects: &'a BTreeSet<EntityId>,
    pub(super) prev_visible_units: Option<&'a BTreeSet<EntityId>>,
    pub(super) prev_disguise_bodies: Option<EntitySet<'a>>,
    pub(super) raw_unit_meta: &'a BTreeMap<EntityId, RawUnitMeta>,
    pub(super) prev_raw_units: Option<&'a BTreeMap<EntityId, RawUnitMeta>>,
    pub(super) projectiles: &'a [ProjectileView],
    pub(super) prev_projectiles: &'a [ProjectileView],
    pub(super) scoreboard_units: &'a BTreeMap<EntityId, Team>,
    pub(super) disguise_bodies: EntitySet<'a>,
    pub(super) disguised_heroes: EntitySet<'a>,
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
            || self.scoreboard_units.get(&id).copied() == Some(self.team)
    }

    fn dead_seated_hero(&self, id: EntityId) -> bool {
        !self.raw_unit_meta.contains_key(&id) && self.scoreboard_units.contains_key(&id)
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

    fn was_visible_before_hiding(&self, id: EntityId) -> bool {
        self.was_visible(id)
            || (self
                .raw_unit_meta
                .get(&id)
                .is_some_and(|meta| meta.hidden_body)
                && self
                    .prev_visible_units
                    .is_some_and(|prev| prev.contains(&id)))
    }

    fn was_identified(&self, id: EntityId) -> bool {
        self.was_visible(id)
            && !self.disguise_bodies.contains(&id)
            && !self
                .prev_disguise_bodies
                .is_some_and(|hidden| !self.raw_unit_meta.contains_key(&id) && hidden.contains(&id))
    }

    fn knows_unit_event(&self, id: EntityId) -> bool {
        knows_unit_event(
            self.team,
            self.raw_meta(id).map(|meta| meta.team),
            self.was_visible_before_hiding(id),
        )
    }

    fn sees_unit_pos(&self, id: EntityId) -> bool {
        self.raw_meta(id)
            .is_some_and(|meta| self.sees_point(meta.pos))
    }

    fn names_hidden_caster(&self, id: EntityId) -> bool {
        self.raw_meta(id).is_some_and(|meta| {
            meta.solar_guardian_air
                || (meta.spot_named_hidden && (meta.team == self.team || self.sees_point(meta.pos)))
        })
    }

    fn may_name_source(&self, id: EntityId) -> bool {
        !self.is_exposed_disguise_body(id)
            && (self.dead_seated_hero(id) || self.was_visible(id) || self.names_hidden_caster(id))
    }

    fn identifies(&self, id: EntityId) -> bool {
        self.visible_units.contains(&id) && !self.disguise_bodies.contains(&id)
    }

    fn is_exposed_disguise_body(&self, id: EntityId) -> bool {
        self.disguise_bodies.contains(&id)
            || (!self.raw_unit_meta.contains_key(&id)
                && self
                    .prev_disguise_bodies
                    .is_some_and(|hidden| hidden.contains(&id)))
    }
}

pub(super) fn sort_level_up_runs(events: &mut [EventKind], runs: &[core::ops::Range<usize>]) {
    for run in runs {
        if let Some(slice) = events.get_mut(run.clone()) {
            slice.sort_unstable_by_key(|ev| match *ev {
                EventKind::LevelUp { unit, .. } => unit,
                _ => EntityId::new(u32::MAX, u32::MAX),
            });
        }
    }
}

struct SlotTeleportPlan {
    landed_keep: Vec<bool>,
    landed_next: usize,
    broken_keep: Vec<bool>,
    broken_next: usize,
}

impl SlotTeleportPlan {
    fn take(&mut self, landed: bool) -> bool {
        if landed {
            let keep = self
                .landed_keep
                .get(self.landed_next)
                .copied()
                .unwrap_or(false);
            self.landed_next += 1;
            keep
        } else {
            let keep = self
                .broken_keep
                .get(self.broken_next)
                .copied()
                .unwrap_or(false);
            self.broken_next += 1;
            keep
        }
    }
}

fn plan_slot_teleports(
    slot: SlotId,
    events: &[EventKind],
    ctx: &EventProjectionCtx<'_>,
) -> SlotTeleportPlan {
    let mut n_landed = 0usize;
    let mut n_broken = 0usize;
    for ev in events {
        if let EventKind::Teleported { slot: s, landed } = *ev
            && s == slot
        {
            if landed {
                n_landed += 1;
            } else {
                n_broken += 1;
            }
        }
    }

    let prev_for_slot: Vec<&TeleportView> = ctx
        .prev_teleports
        .iter()
        .filter(|tp| tp.slot == slot)
        .collect();
    let cur_for_slot: Vec<&TeleportView> =
        ctx.teleports.iter().filter(|tp| tp.slot == slot).collect();
    let mut prev_continuing = vec![false; prev_for_slot.len()];
    let mut cur_used = vec![false; cur_for_slot.len()];

    // Pass 1: match continuing channels whose total matches and remaining ticks decreased.
    for (pi, prev) in prev_for_slot.iter().enumerate() {
        if let Some(ci) = cur_for_slot.iter().enumerate().find_map(|(ci, cur)| {
            (!cur_used[ci]
                && cur.building == prev.building
                && cur.destination == prev.destination
                && cur.ticks_total == prev.ticks_total
                && cur.ticks_left < prev.ticks_left)
                .then_some(ci)
        }) {
            prev_continuing[pi] = true;
            cur_used[ci] = true;
        }
    }
    // Pass 2: match any remaining unchanged (building, destination) pair.
    for (pi, prev) in prev_for_slot.iter().enumerate() {
        if prev_continuing[pi] {
            continue;
        }
        if let Some(ci) = cur_for_slot.iter().enumerate().find_map(|(ci, cur)| {
            (!cur_used[ci] && cur.building == prev.building && cur.destination == prev.destination)
                .then_some(ci)
        }) {
            prev_continuing[pi] = true;
            cur_used[ci] = true;
        }
    }

    struct EndedTeleport {
        tp: TeleportView,
        seen: bool,
        due: bool,
        aim: Vec2,
    }

    let teleport_seen = |tp: &TeleportView| {
        teleport_visible_to(ctx.team, tp.team, || {
            ctx.oracle.sees_action_point(tp.destination)
        })
    };
    let teleport_aim = |tp: &TeleportView| {
        ctx.raw_unit_meta
            .get(&tp.building)
            .filter(|meta| !crate::kind_def(meta.kind).structure)
            .map_or(tp.destination, |meta| meta.pos)
    };

    let mut ended: Vec<EndedTeleport> = prev_for_slot
        .iter()
        .enumerate()
        .filter(|&(pi, _)| !prev_continuing[pi])
        .map(|(_, tp)| EndedTeleport {
            tp: **tp,
            seen: teleport_seen(tp),
            due: tp.ticks_left.count() <= 1,
            aim: teleport_aim(tp),
        })
        .collect();

    if ended.is_empty() {
        let fallback = if !cur_for_slot.is_empty() {
            &cur_for_slot
        } else {
            &prev_for_slot
        };
        for tp in fallback {
            ended.push(EndedTeleport {
                tp: **tp,
                seen: teleport_seen(tp),
                due: tp.ticks_left.count() <= 1,
                aim: teleport_aim(tp),
            });
        }
    }

    let dist_sq = |a: Vec2, b: Vec2| -> u128 {
        let dx = i128::from(a.x.raw) - i128::from(b.x.raw);
        let dy = i128::from(a.y.raw) - i128::from(b.y.raw);
        (dx * dx + dy * dy) as u128
    };
    let landing_reach = Fixed::from_int(crate::clear_space::CLEAR_SPACE_REACH + 256);

    let mut used = vec![false; ended.len()];
    let mut landed_keep = Vec::with_capacity(n_landed);

    if n_landed > 0 {
        let is_slot_unit =
            |entity: EntityId| -> bool { ctx.raw_meta(entity).and_then(|m| m.owner) == Some(slot) };
        let is_explicit_tp_inflictor = |inflictor: Option<dotaoss_proto::Inflictor>| -> bool {
            match inflictor {
                Some(dotaoss_proto::Inflictor::Item(item)) => crate::item_def(item)
                    .is_some_and(|def| matches!(def.effect, crate::UseSpec::Teleport(_))),
                Some(dotaoss_proto::Inflictor::Ability(AbilityId::KEEN_TELEPORT)) => true,
                _ => false,
            }
        };
        let collect_jumps = |allow_none_inflictor: bool| -> Vec<Vec2> {
            events
                .iter()
                .filter_map(|ev| match *ev {
                    EventKind::PositionDiscontinuity {
                        entity,
                        to: Some(to),
                        cause: dotaoss_proto::RelocationCause::Teleport,
                        inflictor,
                        ..
                    } if is_slot_unit(entity)
                        && (is_explicit_tp_inflictor(inflictor)
                            || (allow_none_inflictor && inflictor.is_none())) =>
                    {
                        Some(to)
                    }
                    _ => None,
                })
                .collect()
        };
        let mut jumps = collect_jumps(false);
        if jumps.is_empty() {
            jumps = collect_jumps(true);
        }

        // Match teleport jumps in chronological order to preserve exact event order and
        // disambiguate same-tick completions vs final-tick interrupts (ticks_left == 1).
        for to in jumps {
            if landed_keep.len() >= n_landed {
                break;
            }
            let best = ended
                .iter()
                .enumerate()
                .filter(|&(i, row)| !used[i] && to.within(row.aim, landing_reach))
                .min_by_key(|&(_, row)| (!row.due, dist_sq(to, row.aim)))
                .map(|(i, _)| i);
            if let Some(idx) = best {
                used[idx] = true;
                landed_keep.push(ended[idx].seen);
            }
        }

        // Any landed event without a matching jump (e.g., zero-distance landing or event-only
        // projection) claims channels due to complete (ticks_left <= 1) before earlier ones.
        if landed_keep.len() < n_landed {
            let slot_unit_positions: Vec<Vec2> = ctx
                .raw_unit_meta
                .values()
                .filter(|meta| meta.owner == Some(slot))
                .map(|meta| meta.pos)
                .collect();
            let min_unit_dist_sq = |aim: Vec2| -> u128 {
                slot_unit_positions
                    .iter()
                    .map(|&pos| dist_sq(pos, aim))
                    .min()
                    .unwrap_or(u128::MAX)
            };
            let mut remaining: Vec<usize> = (0..ended.len()).filter(|&i| !used[i]).collect();
            remaining.sort_by_key(|&i| {
                let row = &ended[i];
                (
                    !row.due,
                    row.tp.ticks_left.count(),
                    min_unit_dist_sq(row.aim),
                )
            });
            for idx in remaining {
                if landed_keep.len() >= n_landed {
                    break;
                }
                used[idx] = true;
                landed_keep.push(ended[idx].seen);
            }
        }
    }

    let mut broken_keep = Vec::with_capacity(n_broken);
    if n_broken > 0 {
        let seen_broken = ended
            .iter()
            .enumerate()
            .filter(|&(i, row)| !used[i] && row.seen)
            .count();
        for k in 0..n_broken {
            broken_keep.push(k < seen_broken);
        }
    }

    SlotTeleportPlan {
        landed_keep,
        landed_next: 0,
        broken_keep,
        broken_next: 0,
    }
}

pub(super) fn project_events_inner(
    events: &[EventKind],
    ctx: &EventProjectionCtx<'_>,
) -> (Vec<EventKind>, Vec<core::ops::Range<usize>>) {
    let mut out = Vec::with_capacity(events.len());
    let mut level_up_runs = Vec::new();
    let mut teleport_plans: Vec<(SlotId, SlotTeleportPlan)> = Vec::new();
    for ev in events {
        let mut ev = ev.clone();
        let mut extra_level_ups: Option<(u8, &[EntityId])> = None;
        let keep = match &mut ev {
            EventKind::ItemBought { slot, .. } => ctx.team_slots.contains(slot),
            EventKind::Died {
                unit,
                killer,
                assists,
                credited_hero,
                pose,
                audience,
                ..
            } => {
                let seen_pose = audience.take();
                if !seen_pose
                    .as_deref()
                    .is_some_and(|seen| seen.event.by(ctx.team))
                {
                    *pose = None;
                }
                let raw = ctx.raw_meta(*unit);
                let is_seated_hero = ctx.scoreboard_units.contains_key(unit);
                let kind = raw
                    .map(|m| m.kind)
                    .or(is_seated_hero.then_some(UnitKind::Hero));
                let announced = kind.and_then(|kind| crate::announced_fall(kind, is_seated_hero));
                let killed_by_own = killer.is_some_and(|k| ctx.is_own_unit(k));
                if announced.is_none()
                    && !ctx.is_own_unit(*unit)
                    && !ctx.was_visible(*unit)
                    && !killed_by_own
                {
                    false
                } else {
                    let hide_dealer = killer.is_some_and(|k| {
                        let public_credit = announced.is_some_and(|def| def.killer_announced)
                            && (ctx.scoreboard_units.contains_key(&k)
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
                    if !is_seated_hero && !killed_by_own {
                        *assists = 0;
                        if killer.is_none() {
                            *credited_hero = None;
                        }
                    }
                    true
                }
            }
            EventKind::Paid {
                team: paid_team,
                from,
                ..
            } => {
                if *paid_team != ctx.team {
                    false
                } else {
                    if from.is_some_and(|source| {
                        !ctx.is_own_unit(source) && !ctx.was_identified(source)
                    }) {
                        *from = None;
                    }
                    true
                }
            }
            EventKind::ProjectileLaunched { .. } => {
                let keep = crate::visibility::project_scene_event(&mut ev, ctx.team);
                if keep
                    && let EventKind::ProjectileLaunched { source, .. } = &mut ev
                    && source
                        .as_deref()
                        .is_some_and(|&id| ctx.is_exposed_disguise_body(id))
                {
                    *source = None;
                }
                keep
            }
            EventKind::UnitSpawned { .. } => {
                let keep = crate::visibility::project_scene_event(&mut ev, ctx.team);
                if keep
                    && let EventKind::UnitSpawned { source, .. } = &mut ev
                    && source
                        .as_deref()
                        .is_some_and(|&id| ctx.is_exposed_disguise_body(id))
                {
                    *source = None;
                }
                keep
            }
            EventKind::ProjectileEnded { .. } | EventKind::UnitRespawned { .. } => {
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
            EventKind::Damaged { source, target, .. }
            | EventKind::Healed { source, target, .. } => {
                if !ctx.knows_unit_event(*target) {
                    false
                } else {
                    if source.is_some_and(|s| !ctx.may_name_source(s)) {
                        *source = None;
                    }
                    true
                }
            }
            EventKind::Missed { source, target } => {
                if !ctx.knows_unit_event(*target) {
                    false
                } else {
                    if source.is_some_and(|s| !ctx.may_name_source(s)) {
                        *source = None;
                    }
                    true
                }
            }
            EventKind::AttackLaunched { attacker, target } => {
                if !ctx.was_visible(*attacker) {
                    false
                } else {
                    attack_target(target, |id| {
                        ctx.was_visible(id) || ctx.visible_objects.contains(&id)
                    });
                    true
                }
            }
            EventKind::Proc {
                carrier, target, ..
            } => {
                let sees = |id: EntityId| ctx.is_own_unit(id) || ctx.was_identified(id);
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
                    target.map(|id| ctx.was_identified(id)),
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
                inflictor,
                caster,
                at,
                missile,
            } => {
                let flights = || ctx.projectiles.iter().chain(ctx.prev_projectiles);
                let flight = missile.and_then(|id| flights().find(|p| p.id == id));
                let ended = missile.and_then(|id| {
                    events.iter().find_map(|other| match other {
                        EventKind::ProjectileEnded {
                            missile: ended_id,
                            target,
                            audience,
                            ..
                        } if *ended_id == id => {
                            Some((*target, audience.as_ref().map(|aud| aud.event.by(ctx.team))))
                        }
                        _ => None,
                    })
                });
                let unit_target = flight
                    .and_then(|p| p.target)
                    .or_else(|| ended.and_then(|(target, _)| target));
                let own_cast = caster.is_some_and(|id| ctx.is_own_unit(id));
                let visible = match unit_target {
                    Some(target) => ctx.knows_unit_event(target),
                    None => {
                        ctx.sees_point(*at)
                            || (*inflictor
                                == dotaoss_proto::Inflictor::Ability(AbilityId::FREEZING_FIELD)
                                && caster.is_some_and(|c| ctx.visible_units.contains(&c)))
                    }
                };
                let own_sees_landing = own_cast
                    && match ended.and_then(|(_, seen)| seen) {
                        Some(seen) => seen,
                        None => match unit_target {
                            None => true,
                            Some(_) => {
                                flight
                                    .is_none_or(|p| p.seen_by.is_none_or(|seen| seen.by(ctx.team)))
                                    && !inflictor_hides_fogged_target(*inflictor)
                            }
                        },
                    };
                if !own_sees_landing && !visible {
                    false
                } else {
                    if !own_cast
                        && caster.is_some_and(|id| !ctx.dead_seated_hero(id) && !ctx.identifies(id))
                    {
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
                    if by.is_some_and(|b| !ctx.may_name_source(b)) {
                        *by = None;
                    }
                    true
                }
            }
            EventKind::TreeGrew { at } => ctx.sees_point(*at),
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
            EventKind::Teleported { slot, landed } => {
                ctx.team_slots.contains(slot) || {
                    let plan =
                        if let Some(idx) = teleport_plans.iter().position(|(at, _)| *at == *slot) {
                            &mut teleport_plans[idx].1
                        } else {
                            teleport_plans.push((*slot, plan_slot_teleports(*slot, events, ctx)));
                            &mut teleport_plans
                                .last_mut()
                                .expect("just pushed slot teleport plan")
                                .1
                        };
                    plan.take(*landed)
                }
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
            | EventKind::BoughtBack { .. } => true,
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

/// Projects an event batch without an accompanying [`WorldView`], keeping only strictly
/// public match-wide announcements with unverified killer handles cleared.
#[must_use]
pub(super) fn project_events_without_view(events: &[EventKind]) -> Vec<EventKind> {
    events
        .iter()
        .filter_map(|ev| match ev {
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
            | EventKind::BoughtBack { .. } => Some(ev.clone()),
            _ => None,
        })
        .collect()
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
