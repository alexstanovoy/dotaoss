//! Shared team-perspective Fog-of-War projection and per-side opaque handle aliasing.
//!
//! [`SideProjector`] is the single stateful FoW projector shared by live `Match` verification,
//! `dotaoss_replay` playback, and `dotaoss_dem_convert`. It pairs [`crate::vision::Sight`] with
//! [`SideHandles`] (pure-Rust ChaCha8 handle shuffling keyed by [`ProjectionKey`]) so live team
//! feeds and projected replay feeds follow identical redaction, disguise, and handle rules.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;

use dotaoss_proto::{
    EffectId, EntityId, EventKind, MatchInfo, PlantedTreeView, PoolView, ProjectileView,
    ReplayRecord, ServerMsg, SideFacts, SlotId, SlotOrder, Team, TeleportView, Tick, WorldView,
};

use crate::match_info::{MatchGeometry, MatchInfoError};
use crate::vision::{
    ExtraSight, GroundDistillerTracker, Sight, SightCache, SightError, SightGround, SightMap,
    VisionFrame,
};

mod engine;
pub mod handles;
#[cfg(test)]
mod tests;

pub use engine::{project_view_for_team, project_view_for_team_with_sight};
pub use handles::{
    DisguiseGroup, KEPT_TICKS, NAME_GENERATION, NOBODY, ProjectionKey, SWEEP_TICKS, Side,
    SideHandles, projected_name,
};

use engine::{
    EventProjectionCtx, LastRawSnapshot, ProjectedMeta, RawUnitMeta, SightOracle, StatefulMemory,
    project_events_inner, project_heard, project_msg_for_team_with_view, project_view_inner_into,
    sort_level_up_runs, unit_is_illusion,
};

/// Complete omniscient tick record for spectators, replay writers, and [`SideProjector`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SpectatorRecord {
    pub tick: Tick,
    pub view: WorldView,
    pub side_facts: SideFacts,
    pub events: Vec<EventKind>,
    pub orders: Vec<SlotOrder>,
}

/// Fog-filtered, handle-aliased tick record for one team side.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SideRecord {
    pool_owner: u64,
    pub tick: Tick,
    pub team: Team,
    pub view: WorldView,
    pub events: Vec<EventKind>,
    pub orders: Vec<SlotOrder>,
}

impl SideRecord {
    /// Construct an empty [`SideRecord`] for `team` (suitable for reuse with
    /// [`SideProjector::project_into`]).
    #[must_use]
    pub fn empty(team: Team) -> Self {
        Self {
            pool_owner: 0,
            tick: Tick::ZERO,
            team,
            view: WorldView::default(),
            events: Vec::new(),
            orders: Vec::new(),
        }
    }

    #[doc(hidden)]
    #[must_use]
    pub fn with_pool_owner(pool_owner: u64, team: Team) -> Self {
        Self {
            pool_owner,
            ..Self::empty(team)
        }
    }

    #[doc(hidden)]
    #[inline]
    pub const fn pool_owner(&self) -> u64 {
        self.pool_owner
    }

    #[doc(hidden)]
    #[inline]
    pub fn tag_pool_owner(&mut self, pool_owner: u64) {
        self.pool_owner = pool_owner;
    }
}

/// Open-spectator tick record produced by [`full_record`].
///
/// Omits private `side_facts` (illusion disguise images and enemy bars), raw player `orders`,
/// order-delay settlement identities, and spatial scene `audience` permissions.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FullRecord {
    pub tick: Tick,
    pub view: WorldView,
    pub events: Vec<EventKind>,
}

/// Redact an omniscient [`SpectatorRecord`] into a safe open-spectator [`FullRecord`].
///
/// Strips `order_delays[*].settled`, strips spatial `EventKind::*::audience` fields, and omits
/// `side_facts` (disguise mappings and enemy bars) and `orders`.
#[must_use]
pub fn full_record(record: &SpectatorRecord) -> FullRecord {
    let mut view = record.view.clone();
    for delay in &mut view.order_delays {
        delay.settled = None;
    }
    let mut events = record.events.clone();
    for event in &mut events {
        strip_event_audience(event);
    }
    FullRecord {
        tick: record.tick,
        view,
        events,
    }
}

fn strip_event_audience(event: &mut EventKind) {
    match event {
        EventKind::AbilityCast { audience, .. } => {
            *audience = None;
        }
        EventKind::ProjectileLaunched { audience, .. } => {
            *audience = None;
        }
        EventKind::ProjectileEnded { audience, .. } => {
            *audience = None;
        }
        EventKind::UnitSpawned { audience, .. } => {
            *audience = None;
        }
        EventKind::UnitRespawned { audience, .. } | EventKind::UnitDeathPose { audience, .. } => {
            *audience = None;
        }
        _ => {}
    }
}

/// Why [`SideProjector`] construction, resumption, or projection failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProjectionError {
    MatchInfo(MatchInfoError),
    Sight(SightError),
}

impl fmt::Display for ProjectionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MatchInfo(err) => fmt::Display::fmt(err, f),
            Self::Sight(err) => fmt::Display::fmt(err, f),
        }
    }
}

impl std::error::Error for ProjectionError {}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ProjectorSnapshot {
    handles: SideHandles,
    founding_initialized: bool,
    handle_clock: u32,
    illusion_first_seen: BTreeMap<EntityId, u32>,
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
    facts: Option<SideFacts>,
}

/// Resumable snapshot and read-only counters for one side's [`SideProjector`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectorState {
    pub team: Side,
    pub next_handle: u32,
    pub known_handles: usize,
    pub disguised_heroes: usize,
    snapshot: Option<Box<ProjectorSnapshot>>,
}

impl ProjectorState {
    /// Build a [`ProjectorState`] from a live side's [`SideHandles`] (e.g. `Match::projector_states`).
    #[must_use]
    pub fn from_side_handles(team: Side, handles: &SideHandles) -> Self {
        let (next_handle, known_handles, disguised_heroes) = handles.counters();
        Self {
            team,
            next_handle,
            known_handles,
            disguised_heroes,
            snapshot: Some(Box::new(ProjectorSnapshot {
                handles: handles.clone(),
                founding_initialized: true,
                handle_clock: 0,
                illusion_first_seen: BTreeMap::new(),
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
            })),
        }
    }
}

use dotaoss_proto::Vec2;

fn default_replay_key(team: Team) -> ProjectionKey {
    let seed = match team {
        Team::Radiant => 0x517C_C1B7_2722_0A95,
        Team::Dire => 0x94D0_49BB_1331_11EB,
        Team::Neutral => 0xBF58_476D_1CE4_E5B9,
        Team::Demo => 0x38D7_3A5F_06AC_BCE2,
    };
    ProjectionKey::from_seed(seed)
}

fn key_from_geometry(statics: &MatchGeometry) -> ProjectionKey {
    let mut mix = u64::from(statics.map().0) ^ (u64::from(statics.rules().pregame_ticks) << 16);
    for pick in statics.roster() {
        mix = mix.rotate_left(7) ^ (u64::from(pick.slot.0) << 16) ^ u64::from(pick.hero.0);
    }
    ProjectionKey::from_seed(mix)
}

fn raw_founding_bound(raw: &WorldView) -> u32 {
    let mut max_bound = 0u32;
    let mut note = |id: EntityId| {
        if id.generation == 1 {
            max_bound = max_bound.max(id.idx.saturating_add(1));
        }
    };
    for u in &raw.units {
        note(u.id);
    }
    for p in &raw.pools {
        note(p.id);
    }
    for pl in &raw.players {
        if let Some(unit) = pl.unit {
            note(unit);
        }
    }
    for item in &raw.loot {
        note(item.id);
    }
    for rune in &raw.runes {
        note(rune.id);
    }
    for shot in &raw.projectiles {
        note(shot.id);
    }
    for tether in &raw.tethers {
        note(tether.id);
    }
    max_bound
}

fn raw_has_entity(raw: &WorldView, entity: EntityId) -> bool {
    raw.units.iter().any(|u| u.id == entity)
        || raw.pools.iter().any(|p| p.id == entity)
        || raw.players.iter().any(|pl| pl.unit == Some(entity))
        || raw.loot.iter().any(|item| item.id == entity)
        || raw.runes.iter().any(|rune| rune.id == entity)
        || raw.projectiles.iter().any(|shot| shot.id == entity)
        || raw.tethers.iter().any(|tether| tether.id == entity)
}

/// Stateful, geometrically exact team-perspective FoW projector shared by live verification,
/// `.drp` replay playback, and pretrain pipelines.
#[derive(Clone, Debug)]
pub struct SideProjector {
    team: Team,
    statics: Option<Arc<MatchGeometry>>,
    sight_map: Option<SightMap>,
    sight_cache: SightCache,
    sight: Sight,
    sight_ground: Option<SightGround>,
    has_explicit_key: bool,
    handles: SideHandles,
    founding_initialized: bool,
    handle_clock: u32,
    illusion_first_seen: BTreeMap<EntityId, u32>,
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
    // Side facts recorded immediately before the snapshot of their tick.
    facts: Option<SideFacts>,
}

impl SideProjector {
    /// Construct a new [`SideProjector`] for `team` validated against `info` and keyed by `key`.
    pub fn new(team: Side, info: &MatchInfo, key: ProjectionKey) -> Result<Self, ProjectionError> {
        let statics = MatchGeometry::new(info).map_err(ProjectionError::MatchInfo)?;
        let sight_map = SightMap::from_geometry(&statics).map_err(ProjectionError::Sight)?;
        let mut projector = Self::empty(team.team(), key, true);
        projector.statics = Some(statics);
        projector.sight_map = Some(sight_map);
        Ok(projector)
    }

    /// Resume a [`SideProjector`] from a previously captured [`ProjectorState`].
    pub fn resume(
        state: &ProjectorState,
        info: &MatchInfo,
        key: ProjectionKey,
    ) -> Result<Self, ProjectionError> {
        let mut projector = Self::new(state.team, info, key)?;
        if let Some(snap) = &state.snapshot {
            projector.handles = snap.handles.clone();
            projector.founding_initialized = snap.founding_initialized;
            projector.handle_clock = snap.handle_clock;
            projector.illusion_first_seen = snap.illusion_first_seen.clone();
            projector.enemy_sightings = snap.enemy_sightings.clone();
            projector.known_felled = snap.known_felled.clone();
            projector.known_planted = snap.known_planted.clone();
            projector.known_planted_set = snap.known_planted_set.clone();
            projector.known_planted_states = snap.known_planted_states.clone();
            projector.planted_raw_to_local = snap.planted_raw_to_local.clone();
            projector.next_planted_id = snap.next_planted_id;
            projector.known_pools = snap.known_pools.clone();
            projector.known_effect_caster_teams = snap.known_effect_caster_teams.clone();
            projector.ground_distillers = snap.ground_distillers.clone();
            projector.pending_orders = snap.pending_orders.clone();
            projector.last_raw = snap.last_raw.clone();
            projector.prev_projectiles = snap.prev_projectiles.clone();
            projector.prev_raw_units = snap.prev_raw_units.clone();
            projector.curr_raw_units = snap.curr_raw_units.clone();
            projector.prev_visible_units = snap.prev_visible_units.clone();
            projector.prev_disguise_bodies = snap.prev_disguise_bodies.clone();
            projector.curr_visible_units = snap.curr_visible_units.clone();
            projector.curr_order_objects = snap.curr_order_objects.clone();
            projector.prev_teleports = snap.prev_teleports.clone();
            projector.curr_visible_mischief_units = snap.curr_visible_mischief_units.clone();
            projector.curr_visible_disguise_illusions =
                snap.curr_visible_disguise_illusions.clone();
            projector.curr_disguise_bodies = snap.curr_disguise_bodies.clone();
            projector.curr_disguised_heroes = snap.curr_disguised_heroes.clone();
            projector.facts = snap.facts.clone();
        }
        Ok(projector)
    }

    /// Capture a resumable [`ProjectorState`] snapshot of this projector.
    #[must_use]
    pub fn state(&self) -> ProjectorState {
        let (next_handle, known_handles, disguised_heroes) = self.handles.counters();
        ProjectorState {
            team: Side::from_team(self.team).unwrap_or(Side::Radiant),
            next_handle,
            known_handles,
            disguised_heroes,
            snapshot: Some(Box::new(ProjectorSnapshot {
                handles: self.handles.clone(),
                founding_initialized: self.founding_initialized,
                handle_clock: self.handle_clock,
                illusion_first_seen: self.illusion_first_seen.clone(),
                enemy_sightings: self.enemy_sightings.clone(),
                known_felled: self.known_felled.clone(),
                known_planted: self.known_planted.clone(),
                known_planted_set: self.known_planted_set.clone(),
                known_planted_states: self.known_planted_states.clone(),
                planted_raw_to_local: self.planted_raw_to_local.clone(),
                next_planted_id: self.next_planted_id,
                known_pools: self.known_pools.clone(),
                known_effect_caster_teams: self.known_effect_caster_teams.clone(),
                ground_distillers: self.ground_distillers.clone(),
                pending_orders: self.pending_orders.clone(),
                last_raw: self.last_raw.clone(),
                prev_projectiles: self.prev_projectiles.clone(),
                prev_raw_units: self.prev_raw_units.clone(),
                curr_raw_units: self.curr_raw_units.clone(),
                prev_visible_units: self.prev_visible_units.clone(),
                prev_disguise_bodies: self.prev_disguise_bodies.clone(),
                curr_visible_units: self.curr_visible_units.clone(),
                curr_order_objects: self.curr_order_objects.clone(),
                prev_teleports: self.prev_teleports.clone(),
                curr_visible_mischief_units: self.curr_visible_mischief_units.clone(),
                curr_visible_disguise_illusions: self.curr_visible_disguise_illusions.clone(),
                curr_disguise_bodies: self.curr_disguise_bodies.clone(),
                curr_disguised_heroes: self.curr_disguised_heroes.clone(),
                facts: self.facts.clone(),
            })),
        }
    }

    /// Construct a replay projector that initializes geometry automatically on
    /// [`ServerMsg::MatchStart`] (or when [`Self::set_statics`] is called).
    #[must_use]
    pub fn for_replay(team: Team) -> Self {
        Self::empty(team, default_replay_key(team), false)
    }

    /// Construct a replay projector pre-initialized with [`MatchGeometry`].
    #[must_use]
    pub fn with_statics(team: Team, statics: Arc<MatchGeometry>) -> Self {
        let mut p = Self::for_replay(team);
        p.set_statics(statics);
        p
    }

    fn empty(team: Team, key: ProjectionKey, has_explicit_key: bool) -> Self {
        Self {
            team,
            statics: None,
            sight_map: None,
            sight_cache: SightCache::new(),
            sight: Sight::default(),
            sight_ground: None,
            has_explicit_key,
            handles: SideHandles::new(team, key, 0),
            founding_initialized: false,
            handle_clock: 0,
            illusion_first_seen: BTreeMap::new(),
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

    /// Attach [`MatchGeometry`] to enable geometric visibility.
    pub fn set_statics(&mut self, statics: Arc<MatchGeometry>) {
        if !self.has_explicit_key && self.handles.counters().0 == 0 {
            self.handles = SideHandles::new(self.team, key_from_geometry(&statics), 0);
        }
        self.sight_map = SightMap::from_geometry(&statics).ok();
        self.sight_ground = if self.sight_map.is_none() {
            SightGround::lay(&statics, None)
        } else {
            None
        };
        self.statics = Some(statics);
    }

    /// Note the [`SideFacts`] recorded immediately before the snapshot of their tick.
    pub fn note_side_facts(&mut self, facts: &SideFacts) {
        self.facts = Some(facts.clone());
    }

    /// The team perspective this projector outputs.
    #[must_use]
    pub const fn team(&self) -> Team {
        self.team
    }

    /// The per-team remapped [`EntityId`] previously assigned to `raw`, if any (never mints).
    #[must_use]
    pub fn remapped_id(&self, raw: EntityId) -> Option<EntityId> {
        self.handles.name_of(raw)
    }

    /// Strictly read-only reverse lookup: authoritative `EntityId` behind a currently known
    /// `side_handle`, or `None` (never mints new aliases).
    #[must_use]
    pub fn resolve_visible(&self, side_handle: EntityId) -> Option<EntityId> {
        let raw = self.handles.resolve_visible(side_handle)?;
        (self.curr_visible_units.contains(&raw) || self.curr_order_objects.contains(&raw))
            .then_some(raw)
    }

    /// Strictly read-only order remapping for a single seat (never mints new aliases).
    pub fn remap_orders_into(&self, seat: SlotId, orders: &[SlotOrder], out: &mut Vec<SlotOrder>) {
        let on_team = if let Some(last) = self.last_raw.as_ref() {
            last.player_team(seat) == Some(self.team)
        } else if let Some(statics) = self.statics.as_ref() {
            statics
                .roster()
                .iter()
                .any(|pick| pick.slot == seat && pick.team == self.team)
        } else {
            false
        };
        if !on_team {
            out.clear();
            return;
        }
        self.handles.remap_seat_orders_into(
            seat,
            orders,
            |id| self.curr_visible_units.contains(&id) || self.curr_order_objects.contains(&id),
            out,
        );
    }

    /// Project a complete [`SpectatorRecord`] into `out` in place, reusing `out.view`'s internal
    /// buffers across ticks.
    ///
    /// Pass `sight: Some(s)` to reuse an already-computed tick [`Sight`] with zero extra LOS pass,
    /// or `sight: None` to compute geometric sight via this projector's internal [`SightCache`].
    pub fn project_into(
        &mut self,
        record: &SpectatorRecord,
        sight: Option<&Sight>,
        out: &mut SideRecord,
    ) -> Result<(), ProjectionError> {
        let facts = (record.side_facts.tick == record.view.tick).then_some(&record.side_facts);
        self.project_view_into(&record.view, sight, facts, &mut out.view)?;
        out.tick = record.tick;
        out.team = self.team;
        self.project_events_into(record.tick, &record.events, sight, &mut out.events);
        self.project_orders_into(&record.orders, &mut out.orders);
        Ok(())
    }

    fn refresh_sight_if_needed(
        &mut self,
        raw: &WorldView,
        extra_sights: &[ExtraSight],
        precomputed: Option<&Sight>,
    ) -> Result<bool, SightError> {
        if precomputed.is_some() {
            return Ok(false);
        }
        if let Some(ref map) = self.sight_map {
            let frame = VisionFrame::from_view(raw).with_extra_sights(extra_sights);
            Sight::compute_into(
                map,
                raw.tick(),
                &frame,
                &mut self.sight_cache,
                &mut self.sight,
            )?;
            return Ok(true);
        }
        if let Some(statics) = &self.statics {
            SightGround::refresh_forest(
                &mut self.sight_ground,
                statics,
                &raw.felled_trees,
                &raw.planted_trees,
            );
        }
        Ok(false)
    }

    fn update_disguises_and_unmask(&mut self, raw: &WorldView, meta: &ProjectedMeta, clock: u32) {
        self.illusion_first_seen
            .retain(|id, _| meta.raw_unit_meta.contains_key(id));
        let mut disguises = Vec::with_capacity(meta.raw_disguise_groups.len());
        for (&slot, bodies) in &meta.raw_disguise_groups {
            let Some(player) = raw.player(slot) else {
                continue;
            };
            let Some(real_hero) = player.unit else {
                continue;
            };
            let mut illusions = Vec::new();
            let mut newest = 0u32;
            for &body in bodies {
                if body != real_hero {
                    let born = *self.illusion_first_seen.entry(body).or_insert(clock);
                    newest = newest.max(born);
                    illusions.push(body);
                }
            }
            disguises.push(DisguiseGroup {
                team: player.team,
                hero: real_hero,
                illusions,
                newest,
                mischief: meta.raw_mischief_slots.contains(&slot),
            });
        }
        self.handles
            .unmask(&disguises, |id| meta.visible_units.contains(&id));
    }

    /// Project a fogless spectator [`WorldView`] into this team's stateful, geometrically exact,
    /// handle-remapped FoW [`WorldView`], with the side facts last noted for its tick.
    #[must_use]
    pub fn project_view(&mut self, raw: &WorldView) -> WorldView {
        let facts = self.facts.take().filter(|facts| facts.tick == raw.tick);
        let mut view = WorldView::default();
        match self.project_view_into(raw, None, facts.as_ref(), &mut view) {
            Ok(()) => view,
            Err(_) => {
                // Only possible if a caller passes a malformed view exceeding wire limits;
                // fall back cleanly to circular sight without panicking.
                let prev_map = self.sight_map.take();
                let mut fallback = WorldView::default();
                let _res = self.project_view_into(raw, None, facts.as_ref(), &mut fallback);
                self.sight_map = prev_map;
                fallback
            }
        }
    }

    fn project_view_into(
        &mut self,
        raw: &WorldView,
        precomputed: Option<&Sight>,
        facts: Option<&SideFacts>,
        out: &mut WorldView,
    ) -> Result<(), ProjectionError> {
        if self.last_raw.is_none() && !self.founding_initialized && raw.tick <= 1 {
            self.handles.set_founding(raw_founding_bound(raw));
            self.founding_initialized = true;
        }
        let clock = if self.last_raw.is_some() && raw.tick <= self.handle_clock {
            self.handle_clock.saturating_add(1)
        } else {
            raw.tick
        };
        self.handle_clock = clock;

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
        let computed_local = self
            .refresh_sight_if_needed(raw, &extra_sights, precomputed)
            .map_err(ProjectionError::Sight)?;
        let effective_sight = precomputed.or_else(|| computed_local.then_some(&self.sight));
        let ground = self.sight_ground.as_ref();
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
        let meta = project_view_inner_into(
            raw,
            self.team,
            effective_sight,
            ground,
            Some(state),
            facts,
            out,
        );

        self.curr_order_objects.clear();
        self.curr_order_objects
            .extend(out.loot.iter().map(|item| item.id));
        self.curr_order_objects
            .extend(out.runes.iter().map(|rune| rune.id));
        if raw.tick.is_multiple_of(SWEEP_TICKS) {
            self.handles
                .sweep(clock, |entity| raw_has_entity(raw, entity));
        }
        self.update_disguises_and_unmask(raw, &meta, clock);
        self.handles.rename(clock, |visit| out.visit_ids(visit));
        for (skipped, runs) in out
            .skipped_ticks
            .iter_mut()
            .zip(&meta.skipped_level_up_runs)
        {
            sort_level_up_runs(&mut skipped.events, runs);
        }
        out.canonicalize_after_rename();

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
        let last_ground = if self.sight_map.is_some() {
            None
        } else {
            self.sight_ground.as_ref()
        };
        if let Some(previous) =
            self.last_raw
                .replace(LastRawSnapshot::from_view(raw, self.team, last_ground))
        {
            self.prev_projectiles = previous.projectiles;
            self.prev_teleports = previous.teleports;
        }

        Ok(())
    }

    /// Project an event batch against the last projected snapshot and remap entity handles into
    /// this team's namespace.
    #[must_use]
    pub fn project_events(&mut self, events: &[EventKind]) -> Vec<EventKind> {
        let tick = self.last_raw.as_ref().map_or(Tick::ZERO, |last| last.tick);
        let mut out = Vec::new();
        self.project_events_into(tick, events, None, &mut out);
        out
    }

    fn project_events_into(
        &mut self,
        tick: Tick,
        events: &[EventKind],
        precomputed: Option<&Sight>,
        out: &mut Vec<EventKind>,
    ) {
        out.clear();
        let before_extra = self.ground_distillers.extra_sights();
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
        let clock = self.handle_clock;
        let Some(last) = self.last_raw.as_ref() else {
            let mut projected = match project_msg_for_team_with_view(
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
            self.handles.rename(clock, |visit| {
                for ev in &mut projected {
                    ev.visit_ids(visit);
                }
            });
            *out = projected;
            return;
        };
        let extra_sights = self.ground_distillers.extra_sights();
        if precomputed.is_none()
            && self.sight_map.is_some()
            && extra_sights.len() > before_extra.len()
        {
            self.sight
                .add_extra_sights(&extra_sights[before_extra.len()..]);
        }
        let local_sight =
            (precomputed.is_none() && self.sight_map.is_some()).then_some(&self.sight);
        let oracle = SightOracle::from_last(
            last,
            self.team,
            precomputed.or(local_sight),
            self.sight_ground.as_ref(),
            &extra_sights,
        );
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
        let (mut projected, runs) = project_events_inner(events, &ctx);
        self.handles.rename(clock, |visit| {
            for ev in &mut projected {
                ev.visit_ids(visit);
            }
        });
        sort_level_up_runs(&mut projected, &runs);
        *out = projected;
    }

    /// Project an order batch against the most recently projected team snapshot (falling back to
    /// the `MatchStart` roster for unit-less seat orders before the first snapshot arrives).
    #[must_use]
    pub fn project_orders(&self, orders: &[SlotOrder]) -> Vec<SlotOrder> {
        let mut out = Vec::new();
        self.project_orders_into(orders, &mut out);
        out
    }

    fn project_orders_into(&self, orders: &[SlotOrder], out: &mut Vec<SlotOrder>) {
        out.clear();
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
            return;
        };
        for &order in orders.iter().filter(|o| team_slots.contains(&o.slot)) {
            let mut remapped = order;
            let mut known = true;
            remapped.visit_ids(&mut |id| {
                if (self.curr_visible_units.contains(id) || self.curr_order_objects.contains(id))
                    && let Some(local) = self.remapped_id(*id)
                {
                    *id = local;
                } else {
                    known = false;
                }
            });
            if known {
                out.push(remapped);
            }
        }
    }

    /// Project a recorded order batch and its accompanying successor snapshot, with the side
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

    /// Project one record of a replay in file order into `out`, buffering same-tick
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

    /// Flush any buffered `Orders(T)` whose accompanying `Snapshot(T)` never arrived.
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

    /// Project one record of a replay in sequence.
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
            ReplayRecord::Leave { .. }
            | ReplayRecord::SeatName { .. }
            | ReplayRecord::Camera { .. }
            | ReplayRecord::Keyframe { .. } => None,
        }
    }

    /// Project a replay message, omitting chat the viewer is unable to hear or resolve.
    #[must_use]
    pub(crate) fn project_msg(&mut self, msg: &ServerMsg) -> Option<ServerMsg> {
        Some(match msg {
            ServerMsg::MatchStart { info } => {
                self.pending_orders = None;
                self.ground_distillers.clear();
                if !self.has_explicit_key && self.handles.counters().0 == 0 {
                    self.handles =
                        SideHandles::new(self.team, ProjectionKey::from_match_info(info), 0);
                }
                if let Ok(statics) = MatchGeometry::new(info) {
                    self.sight_map = SightMap::from_geometry(&statics).ok();
                    self.sight_ground = if self.sight_map.is_none() {
                        SightGround::lay(&statics, None)
                    } else {
                        None
                    };
                    self.statics = Some(statics);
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
            ServerMsg::Events { tick, events } => {
                let mut out = Vec::new();
                self.project_events_into(Tick::new(*tick), events, None, &mut out);
                ServerMsg::Events {
                    tick: *tick,
                    events: out,
                }
            }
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
