//! Map, structure, vision, glyph/scan, rune, Roshan, Tormentor, Lotus Pool, and neutral helpers
//! on [`TestServer`].
//!
//! Strictly protocol-only (`WorldView`, `EventKind`, `ClientSession`) and tick-rate-agnostic.

use std::time::Duration;

use bota_core::{CampDef, DOTA_ID, NeutralKind, map_of, rules};
use bota_proto::{
    AbilityId, EntityId, EventKind, Fixed, HeroId, ItemId, LairView, PoolView, RuneKind, RuneView,
    Target, Team, TimeOfDayOverride, UnitKind, UnitView, Vec2,
};

use crate::{
    ARENA_EAST, ARENA_WEST, IntoItem, SeatHandle, SeatSpec, TestServer, UnitHandle, UnitSnap,
    master_key_for_neutral, ms, secs, ticks_to_duration,
};

/// Duration-normalized view of a team's Glyph of Fortification from a seat's [`bota_proto::WorldView`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GlyphState {
    pub active: bool,
    pub active_for: Duration,
    pub ready_after: Option<Duration>,
    pub charges: Option<u8>,
}

/// Duration-normalized view of one active Scan radar pulse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScanRadar {
    pub at: Vec2,
    pub remaining: Duration,
    pub found: bool,
}

/// Duration-normalized view of a team's Scan charges and active radars.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScanState {
    pub charges: u8,
    pub next_charge_in: Option<Duration>,
    pub radars: Vec<ScanRadar>,
}

fn find_near(
    server: &TestServer,
    viewer: SeatHandle,
    team: Team,
    kind: UnitKind,
    pos: Vec2,
    radius: i32,
) -> Option<UnitHandle> {
    let r2 = i64::from(radius) * i64::from(radius);
    let view = server.raw_view(viewer.index());
    let id = view
        .units
        .iter()
        .filter(|u| u.team == team && u.kind == kind)
        .filter(|u| {
            let dx = i64::from((u.pos.x - pos.x).to_int());
            let dy = i64::from((u.pos.y - pos.y).to_int());
            dx * dx + dy * dy <= r2
        })
        .min_by_key(|u| {
            let dx = i64::from((u.pos.x - pos.x).to_int());
            let dy = i64::from((u.pos.y - pos.y).to_int());
            dx * dx + dy * dy
        })
        .map(|u| u.id)?;
    Some(UnitHandle {
        controller: viewer,
        id,
        spectator_view: false,
    })
}

fn is_lane_creep(kind: UnitKind) -> bool {
    matches!(
        kind,
        UnitKind::CreepMelee
            | UnitKind::CreepFlagbearer
            | UnitKind::CreepRanged
            | UnitKind::CreepSiege
    )
}

impl TestServer {
    // --- Map Statics, Time of Day & Visibility ---

    /// Static map tree positions received over the wire in `MatchStart`.
    #[must_use]
    pub fn map_trees(&self) -> &[Vec2] {
        self.sessions[0].statics().trees()
    }

    /// Static map fountain positions (`[Radiant, Dire]`) received over the wire in `MatchStart`.
    #[must_use]
    pub fn map_fountains(&self) -> [Vec2; 2] {
        self.sessions[0].statics().fountains()
    }

    /// Finds the static map tree index and position nearest to `near`.
    #[track_caller]
    #[must_use]
    pub fn nearest_tree(&self, near: Vec2) -> (u32, Vec2) {
        self.map_trees()
            .iter()
            .enumerate()
            .min_by_key(|&(_, &pos)| near.distance_squared(pos))
            .map(|(idx, &pos)| (u32::try_from(idx).expect("tree index fits u32"), pos))
            .expect("bota_testkit: map has at least one static tree")
    }

    /// Locates a static map tree with at least `min_trees` trees within `radius` game units.
    #[track_caller]
    #[must_use]
    pub fn find_forest_cluster(&self, min_trees: usize, radius: i32) -> Vec2 {
        let trees = self.map_trees();
        let rad = Fixed::from_int(radius);
        trees
            .iter()
            .copied()
            .find(|&t| trees.iter().filter(|&&o| o.within(t, rad)).count() >= min_trees)
            .expect("bota_testkit: map must contain a forest cluster meeting tree count")
    }

    /// Whether global Dota time of day is currently night (incorporating clock shift & overrides).
    #[must_use]
    pub fn is_night(&self) -> bool {
        let view = self.raw_view(0);
        if let Some(ov) = view.time_of_day_override {
            return ov == TimeOfDayOverride::Night;
        }
        let pregame = self.sessions[0].statics().metadata().pregame_ticks;
        bota_core::time_of_day(view.day_tick(), rules::Schedule::of(pregame)).night
    }

    /// Counts visible ground zones for `ability` in `viewer`'s view.
    #[must_use]
    pub fn ground_zone_count(&self, viewer: SeatHandle, ability: AbilityId) -> usize {
        self.view_of(viewer)
            .ground_zones
            .iter()
            .filter(|z| z.ability == ability)
            .count()
    }

    /// Whether `viewer` currently sees `target`'s primary hero in its protocol snapshot.
    #[must_use]
    pub fn can_see_seat(&self, viewer: SeatHandle, target: SeatHandle) -> bool {
        self.entity_of(viewer, target).is_some()
    }

    /// Whether `viewer` currently sees `unit` in its protocol snapshot.
    #[must_use]
    pub fn can_see_unit(&self, viewer: SeatHandle, unit: UnitHandle) -> bool {
        self.try_unit_view_for(viewer, unit).is_some()
    }

    /// `target`'s protocol [`UnitSnap`] as currently seen by `viewer`, if visible.
    #[must_use]
    pub fn try_seen_hero(&self, viewer: SeatHandle, target: SeatHandle) -> Option<UnitSnap<'_>> {
        let id = self.try_resolve_seat_entity(viewer.index(), target)?;
        self.view_of(viewer).unit(id)
    }

    /// `target`'s protocol [`UnitSnap`] as currently seen by `viewer` (panics if unseen).
    #[track_caller]
    #[must_use]
    pub fn seen_hero(&self, viewer: SeatHandle, target: SeatHandle) -> UnitSnap<'_> {
        let id = self.resolve_seat_entity(viewer.index(), target);
        self.view_of(viewer)
            .unit(id)
            .expect("bota_testkit: visible seat hero")
    }

    /// Finds the first visible unit in `viewer`'s snapshot matching `pred`.
    #[must_use]
    pub fn find_unit(
        &self,
        viewer: SeatHandle,
        pred: impl Fn(&UnitView) -> bool,
    ) -> Option<UnitHandle> {
        self.try_controlled_unit(viewer, pred)
    }

    /// Finds all visible units in `viewer`'s snapshot matching `pred`.
    #[must_use]
    pub fn find_units(
        &self,
        viewer: SeatHandle,
        pred: impl Fn(&UnitView) -> bool,
    ) -> Vec<UnitHandle> {
        self.controlled_units(viewer, pred)
    }

    /// Finds the first unit in the full-map spectator snapshot matching `pred` (requires
    /// `.with_spectator()`), bound to `controller` for inspection/targeting.
    #[track_caller]
    #[must_use]
    pub fn find_spectator_unit(
        &self,
        controller: SeatHandle,
        pred: impl Fn(&UnitView) -> bool,
    ) -> Option<UnitHandle> {
        let view = self
            .spectator()
            .current()
            .expect("bota_testkit: spectator session has no snapshot");
        view.units.iter().find(|u| pred(u)).map(|u| UnitHandle {
            controller,
            id: u.id,
            spectator_view: true,
        })
    }

    /// Finds the nearest living unit of `kind` on `team` from `viewer`'s protocol view.
    #[track_caller]
    #[must_use]
    pub fn nearest_unit_of_kind(
        &self,
        viewer: SeatHandle,
        team: Team,
        kind: UnitKind,
        near: Vec2,
    ) -> UnitHandle {
        let id = self
            .view_of(viewer)
            .units()
            .filter(|u| u.kind == kind && u.team == team)
            .min_by_key(|u| u.pos.distance_squared(near))
            .unwrap_or_else(|| panic!("bota_testkit: no living {team:?} {kind:?} visible"))
            .id;
        self.unit_handle(viewer, id)
    }

    // --- Structures, Lanes, Wards, Glyph & Scan ---

    /// Finds the nearest living tower of `team` from `viewer`'s protocol view.
    #[track_caller]
    #[must_use]
    pub fn nearest_tower(&self, viewer: SeatHandle, team: Team, near: Vec2) -> UnitHandle {
        self.nearest_unit_of_kind(viewer, team, UnitKind::Tower, near)
    }

    /// Finds a visible tower belonging to `team` (optionally restricted to Tier 1 `max_hp == 1800`).
    #[track_caller]
    #[must_use]
    pub fn find_tower(
        &self,
        viewer: SeatHandle,
        team: Team,
        tier1_only: bool,
    ) -> (UnitHandle, Vec2) {
        let found = self
            .view_of(viewer)
            .units()
            .find(|u| {
                u.team == team && u.kind == UnitKind::Tower && (!tier1_only || u.max_hp == 1800)
            })
            .expect("bota_testkit: matching tower visible");
        let (id, pos) = (found.id, found.pos);
        (self.unit_handle(viewer, id), pos)
    }

    /// Locates the standing tower of `team` on `lane` and `tier` via `viewer`'s protocol snapshot.
    #[must_use]
    pub fn try_tower(
        &self,
        viewer: SeatHandle,
        team: Team,
        lane: u8,
        tier: u8,
    ) -> Option<UnitHandle> {
        let map = map_of(self.sessions[viewer.index()].statics().metadata().map);
        let table = match team {
            Team::Radiant => map.radiant_towers,
            Team::Dire => map.dire_towers,
            _ => return None,
        };
        let (_, _, pos) = table
            .iter()
            .copied()
            .find(|&(l, t, _)| l == lane && t == tier)?;
        find_near(self, viewer, team, UnitKind::Tower, pos, 200)
    }

    /// Like [`Self::try_tower`], panicking if absent.
    #[track_caller]
    #[must_use]
    pub fn tower(&self, viewer: SeatHandle, team: Team, lane: u8, tier: u8) -> UnitHandle {
        self.try_tower(viewer, team, lane, tier)
            .unwrap_or_else(|| panic!("bota_testkit: {team:?} lane {lane} T{tier} tower not found"))
    }

    /// Locates both tier-4 towers of `team` via `viewer`'s protocol snapshot.
    #[must_use]
    pub fn tier4_towers(&self, viewer: SeatHandle, team: Team) -> Vec<UnitHandle> {
        let map = map_of(self.sessions[viewer.index()].statics().metadata().map);
        let table = match team {
            Team::Radiant => map.radiant_towers,
            Team::Dire => map.dire_towers,
            _ => return Vec::new(),
        };
        table
            .iter()
            .copied()
            .filter(|&(_, t, _)| t == 4)
            .filter_map(|(_, _, pos)| find_near(self, viewer, team, UnitKind::Tower, pos, 200))
            .collect()
    }

    /// Locates the standing barracks of `team` on `lane` (`ranged = true` for ranged rax).
    #[must_use]
    pub fn try_barracks(
        &self,
        viewer: SeatHandle,
        team: Team,
        lane: u8,
        ranged: bool,
    ) -> Option<UnitHandle> {
        let map = map_of(self.sessions[viewer.index()].statics().metadata().map);
        let table = match team {
            Team::Radiant => map.barracks[0],
            Team::Dire => map.barracks[1],
            _ => return None,
        };
        let (_, _, pos) = table
            .iter()
            .copied()
            .find(|&(l, r, _)| l == lane && r == ranged)?;
        find_near(self, viewer, team, UnitKind::Barracks, pos, 200)
    }

    /// Like [`Self::try_barracks`], panicking if absent.
    #[track_caller]
    #[must_use]
    pub fn barracks(&self, viewer: SeatHandle, team: Team, lane: u8, ranged: bool) -> UnitHandle {
        self.try_barracks(viewer, team, lane, ranged)
            .unwrap_or_else(|| {
                panic!("bota_testkit: {team:?} lane {lane} barracks (ranged={ranged}) not found")
            })
    }

    /// Locates `team`'s standing Ancient via `viewer`'s protocol snapshot.
    #[must_use]
    pub fn try_ancient(&self, viewer: SeatHandle, team: Team) -> Option<UnitHandle> {
        let map = map_of(self.sessions[viewer.index()].statics().metadata().map);
        let pos = match team {
            Team::Radiant => map.ancients[0]?,
            Team::Dire => map.ancients[1]?,
            _ => return None,
        };
        find_near(self, viewer, team, UnitKind::Ancient, pos, 300)
    }

    /// Like [`Self::try_ancient`], panicking if absent.
    #[track_caller]
    #[must_use]
    pub fn ancient(&self, viewer: SeatHandle, team: Team) -> UnitHandle {
        self.try_ancient(viewer, team)
            .unwrap_or_else(|| panic!("bota_testkit: {team:?} ancient not found"))
    }

    /// Locates `team`'s Fountain via `viewer`'s protocol snapshot.
    #[track_caller]
    #[must_use]
    pub fn fountain(&self, viewer: SeatHandle, team: Team) -> UnitHandle {
        self.find_unit(viewer, |u| u.kind == UnitKind::Fountain && u.team == team)
            .unwrap_or_else(|| panic!("bota_testkit: {team:?} fountain not found"))
    }

    /// Locates every standing filler building of `team` via `viewer`'s protocol snapshot.
    #[must_use]
    pub fn fillers(&self, viewer: SeatHandle, team: Team) -> Vec<UnitHandle> {
        self.controlled_units(viewer, |u| u.team == team && u.kind == UnitKind::Filler)
    }

    /// Locates every visible lane creep (melee, flagbearer, ranged, siege) of `team`.
    #[must_use]
    pub fn lane_creeps(&self, viewer: SeatHandle, team: Team) -> Vec<UnitHandle> {
        self.controlled_units(viewer, |u| u.team == team && is_lane_creep(u.kind))
    }

    /// Locates every visible Observer or Sentry ward of `team`.
    #[must_use]
    pub fn wards(&self, viewer: SeatHandle, team: Team) -> Vec<UnitHandle> {
        self.controlled_units(viewer, |u| {
            u.team == team && matches!(u.kind, UnitKind::Ward | UnitKind::WardSentry)
        })
    }

    /// Locates every visible Observer ward of `team`.
    #[must_use]
    pub fn observer_wards(&self, viewer: SeatHandle, team: Team) -> Vec<UnitHandle> {
        self.controlled_units(viewer, |u| u.team == team && u.kind == UnitKind::Ward)
    }

    /// Locates every visible Sentry ward of `team`.
    #[must_use]
    pub fn sentry_wards(&self, viewer: SeatHandle, team: Team) -> Vec<UnitHandle> {
        self.controlled_units(viewer, |u| u.team == team && u.kind == UnitKind::WardSentry)
    }

    /// Returns `team`'s [`GlyphState`] as reported in `viewer`'s current snapshot.
    #[must_use]
    pub fn glyph_state(&self, viewer: SeatHandle, team: Team) -> Option<GlyphState> {
        let rate = self.tick_rate();
        let g = self
            .raw_view(viewer.index())
            .glyphs
            .iter()
            .find(|g| g.team == team)?;
        Some(GlyphState {
            active: g.active_for > 0,
            active_for: ticks_to_duration(g.active_for, rate),
            ready_after: g.ready_after.map(|t| ticks_to_duration(t, rate)),
            charges: g.charges,
        })
    }

    /// Returns `team`'s latest [`ScanState`] as reported to `viewer`'s [`bota_client_core::ClientSession`].
    #[must_use]
    pub fn scan_state(&self, viewer: SeatHandle, team: Team) -> Option<ScanState> {
        let rate = self.tick_rate();
        let view = self.raw_view(viewer.index());
        let side = self.sessions[viewer.index()].scan(team)?;
        let game_tick = view.game_tick();
        let next_charge_in = side
            .ledger
            .next_charge
            .map(|at| ticks_to_duration(at.saturating_sub(game_tick), rate));
        let radars = side
            .radars
            .into_iter()
            .map(|r| ScanRadar {
                at: r.at,
                remaining: ticks_to_duration(r.ticks_left, rate),
                found: r.found,
            })
            .collect();
        Some(ScanState {
            charges: side.ledger.charges,
            next_charge_in,
            radars,
        })
    }

    /// Returns the protocol `EntityId` that `unit` currently aggros in `viewer`'s snapshot.
    #[must_use]
    pub fn aggro_target(&self, viewer: SeatHandle, unit: UnitHandle) -> Option<EntityId> {
        let id = self.try_resolve_unit_entity(viewer.index(), unit)?;
        self.raw_view(viewer.index())
            .aggro
            .iter()
            .find(|a| a.unit == id)
            .and_then(|a| a.target)
    }

    /// Waits up to `timeout` until at least one lane creep of `team` is visible to `viewer`.
    #[track_caller]
    pub fn wait_for_wave(&mut self, viewer: SeatHandle, team: Team, timeout: Duration) {
        self.wait_until(timeout, &format!("{team:?} lane wave spawns"), |s| {
            !s.lane_creeps(viewer, team).is_empty()
        });
    }

    /// Waits up to `timeout` until `structure` is destroyed (disappears from `viewer`'s view or
    /// emits `EventKind::StructureDestroyed`).
    #[track_caller]
    pub fn wait_for_structure_down(
        &mut self,
        viewer: SeatHandle,
        structure: UnitHandle,
        timeout: Duration,
    ) {
        let mark = self.checkpoint();
        let target_id = self.try_resolve_unit_entity(viewer.index(), structure);
        self.wait_until(
            timeout,
            &format!("structure {:?} is destroyed", structure.id()),
            |s| {
                s.try_unit_view_for(viewer, structure).is_none()
                    || target_id.is_some_and(|tid| {
                        s.events_for(viewer).since(mark).find(|ev| {
                            matches!(ev, EventKind::StructureDestroyed { unit, .. } if *unit == tid)
                        }).is_some()
                    })
            },
        );
    }

    /// Spawns a Hero Demo target dummy via `Cheat::DemoDummy` and returns its [`UnitHandle`].
    #[track_caller]
    pub fn spawn_demo_dummy(&mut self, seat: SeatHandle) -> UnitHandle {
        let idx = seat.index();
        let before: Vec<EntityId> = self
            .raw_view(idx)
            .units
            .iter()
            .filter(|u| u.kind == UnitKind::TargetDummy)
            .map(|u| u.id)
            .collect();
        self.hero(seat).demo_dummy();
        let spawned = self
            .raw_view(idx)
            .units
            .iter()
            .find(|u| u.kind == UnitKind::TargetDummy && !before.contains(&u.id))
            .expect("bota_testkit: spawned TargetDummy not visible")
            .id;
        UnitHandle {
            controller: seat,
            id: spawned,
            spectator_view: false,
        }
    }

    /// Spawns a Hero Demo target dummy via `Cheat::DemoDummy` and teleports it to `at`.
    #[track_caller]
    pub fn spawn_demo_dummy_at(&mut self, controller: SeatHandle, at: Vec2) -> UnitHandle {
        let handle = self.spawn_demo_dummy(controller);
        self.unit(handle).at(at);
        handle
    }

    // --- Runes, Neutrals, Jungle, Roshan & Lotus Pools ---

    /// Spawns a rune via `Cheat::SpawnRune` near `near`, moves `seat` beside the rune spot if
    /// needed so it is visible, and waits causally for it to appear.
    #[track_caller]
    pub fn spawn_rune_visible(&mut self, seat: SeatHandle, kind: RuneKind, near: Vec2) -> RuneView {
        let spot = self
            .session(seat)
            .map()
            .rune_spots
            .iter()
            .min_by_key(|s| s.at.distance_squared(near))
            .expect("bota_testkit: map has rune spots")
            .at;
        if self
            .try_view(seat)
            .is_some_and(|v| !v.pos.within(spot, Fixed::from_int(500)))
        {
            self.hero(seat).at(spot + Vec2::from_ints(-80, 0));
        }
        self.spawn_rune(kind, spot);
        self.wait_until(
            secs(1.0),
            &format!("spawned rune {kind:?} becomes visible"),
            |s| s.view_of(seat).rune_of_kind(kind).is_some(),
        );
        *self
            .view_of(seat)
            .rune_of_kind(kind)
            .expect("bota_testkit: spawned rune visible")
    }

    /// Spawns a rune of `kind` at the rune spot nearest to `near`, restores `viewer`'s prior
    /// position, and returns `(rune_id, pos)`.
    #[track_caller]
    pub fn spawn_and_find_rune(
        &mut self,
        viewer: SeatHandle,
        kind: RuneKind,
        near: Vec2,
    ) -> (EntityId, Vec2) {
        let saved = self.try_view(viewer).map(|v| v.pos);
        let rune = self.spawn_rune_visible(viewer, kind, near);
        if let Some(pos) = saved {
            self.hero(viewer).at(pos);
        }
        (rune.id, rune.pos)
    }

    /// Wire handle of Roshan in `viewer`'s current snapshot, if visible.
    #[must_use]
    pub fn roshan_id(&self, viewer: SeatHandle) -> Option<EntityId> {
        self.view_of(viewer)
            .units()
            .find(|u| u.kind == UnitKind::Roshan)
            .map(|u| u.id)
    }

    /// Finds Roshan in `viewer`'s current protocol view, if spawned and visible.
    #[must_use]
    pub fn find_roshan(&self, viewer: SeatHandle) -> Option<(UnitHandle, Vec2)> {
        let found = self
            .view_of(viewer)
            .units()
            .find(|u| u.kind == UnitKind::Roshan)?;
        let (id, pos) = (found.id, found.pos);
        Some((self.unit_handle(viewer, id), pos))
    }

    /// Moves `viewer` inside the daytime Roshan pit (pit walls block external vision even under
    /// `all_vision`), advances briefly if needed for visibility, and returns `(roshan, pos)`.
    #[track_caller]
    pub fn find_roshan_in_pit(&mut self, viewer: SeatHandle) -> (UnitHandle, Vec2) {
        self.hero(viewer)
            .at(bota_core::ROSHAN_LAIR.day + Vec2::from_ints(-80, 0))
            .hold();
        if let Some(found) = self.find_roshan(viewer) {
            return found;
        }
        self.wait_until(secs(1.0), "Roshan visible inside day pit", |s| {
            s.find_roshan(viewer).is_some()
        });
        self.find_roshan(viewer)
            .expect("bota_testkit: Roshan standing inside day pit")
    }

    /// Wire handle of the closest visible unit of `kind` to `near` in `viewer`'s snapshot.
    #[must_use]
    pub fn unit_of_kind_near(
        &self,
        viewer: SeatHandle,
        kind: UnitKind,
        near: Vec2,
    ) -> Option<EntityId> {
        self.view_of(viewer)
            .units()
            .filter(|u| u.kind == kind)
            .min_by_key(|u| u.pos.distance_squared(near))
            .map(|u| u.id)
    }

    /// Every visible neutral creep standing inside `camp.spawn_box` in `viewer`'s snapshot.
    #[must_use]
    pub fn camp_neutrals(&self, viewer: SeatHandle, camp: &CampDef) -> Vec<EntityId> {
        self.view_of(viewer)
            .units()
            .filter(|u| u.kind == UnitKind::CreepNeutral && camp.spawn_box.contains(u.pos))
            .map(|u| u.id)
            .collect()
    }

    /// First Roshan [`LairView`] in `viewer`'s current snapshot, if present.
    #[must_use]
    pub fn lair(&self, viewer: SeatHandle) -> Option<LairView> {
        self.view_of(viewer).lairs.first().copied()
    }

    /// [`PoolView`] matching the Lotus Pool closest to `near` in `viewer`'s current snapshot.
    #[must_use]
    pub fn pool_near(&self, viewer: SeatHandle, near: Vec2) -> Option<PoolView> {
        let id = self.unit_of_kind_near(viewer, UnitKind::LotusPool, near)?;
        self.view_of(viewer)
            .pools
            .iter()
            .find(|p| p.id == id)
            .copied()
    }

    /// Spawns camp neutrals, moves `seat` beside a spawned `kind` creep, and returns its handle + pos.
    #[track_caller]
    pub fn find_camp_neutral(&mut self, seat: SeatHandle, kind: NeutralKind) -> (UnitHandle, Vec2) {
        let (_, pos) = self.spawn_camp_neutral(seat, kind);
        self.hero(seat).at(pos).hold();
        let id = self
            .view_of(seat)
            .units()
            .filter(|u| u.neutral_creep == Some(kind.id()))
            .min_by_key(|u| u.pos.distance_squared(pos))
            .expect("bota_testkit: camp neutral visible after moving beside it")
            .id;
        (self.unit_handle(seat, id), pos)
    }

    /// Spawns a neutral of `kind` at `at` via demo spawn and captures it under `seat`'s ownership
    /// using Helm of the Overlord (for ancients) or Helm of the Dominator (for non-ancients).
    #[track_caller]
    pub fn dominate_neutral(
        &mut self,
        seat: SeatHandle,
        kind: NeutralKind,
        at: Vec2,
    ) -> UnitHandle {
        let near = self.view(seat).pos + Vec2::from_ints(120, 0);
        let creep = self.spawn_demo_neutral_at(seat, kind, near);
        let helm = if kind.def().ancient {
            ItemId::HELM_OF_THE_OVERLORD
        } else {
            ItemId::HELM_OF_THE_DOMINATOR
        };
        if !self.view(seat).has_item(helm) {
            self.hero(seat).item(helm);
        } else {
            self.hero(seat).refresh_hero(true, true);
        }
        self.hero(seat)
            .use_item_on(helm, creep)
            .until_cast_within(secs(2.0));
        let want_team = seat.team();
        self.wait_until(
            secs(2.0),
            &format!("dominated {kind:?} joins {want_team:?}"),
            |s| s.try_unit_view(creep).is_some_and(|u| u.team == want_team),
        );
        self.unit(creep).at(at).stop();
        creep
    }

    /// Spawns a neutral of `kind` at `at` and converts it using Chen's `Holy Persuasion`.
    #[track_caller]
    pub fn persuade_neutral(
        &mut self,
        seat: SeatHandle,
        kind: NeutralKind,
        at: Vec2,
    ) -> UnitHandle {
        let near = self.view(seat).pos + Vec2::from_ints(120, 0);
        let creep = self.spawn_demo_neutral_at(seat, kind, near);
        let need_level = if kind.def().ancient { 18 } else { 7 };
        self.hero(seat)
            .level(need_level)
            .max_abilities()
            .refresh_hero(true, true);
        if kind.def().ancient && !self.player(seat).has_shard() {
            self.hero(seat).shard();
        }
        self.hero(seat)
            .cast_on(AbilityId::HOLY_PERSUASION, creep)
            .until_cast_within(secs(2.0));
        let want_team = seat.team();
        self.wait_until(
            secs(2.0),
            &format!("persuaded {kind:?} joins {want_team:?}"),
            |s| s.try_unit_view(creep).is_some_and(|u| u.team == want_team),
        );
        self.unit(creep).at(at).stop();
        creep
    }

    /// Spawns a neutral of `kind` at `at` and converts it using Enchantress's `Enchant`.
    #[track_caller]
    pub fn enchant_neutral(&mut self, seat: SeatHandle, kind: NeutralKind, at: Vec2) -> UnitHandle {
        let near = self.view(seat).pos + Vec2::from_ints(120, 0);
        let creep = self.spawn_demo_neutral_at(seat, kind, near);
        self.hero(seat)
            .level(7)
            .max_abilities()
            .refresh_hero(true, true);
        self.hero(seat)
            .cast_on(AbilityId::ENCHANT, creep)
            .until_cast_within(secs(2.0));
        let want_team = seat.team();
        self.wait_until(
            secs(2.0),
            &format!("enchanted {kind:?} joins {want_team:?}"),
            |s| s.try_unit_view(creep).is_some_and(|u| u.team == want_team),
        );
        self.unit(creep).at(at).stop();
        creep
    }

    /// Spawns real `Team::Neutral` jungle camps until `kind` appears and destroys all other
    /// camp-mates in its camp box so the wild neutral stands alone with real camp AI.
    #[track_caller]
    pub fn spawn_isolated_camp_neutral(
        &mut self,
        seat: SeatHandle,
        kind: NeutralKind,
    ) -> (UnitHandle, Vec2) {
        let (creep, pos) = self.spawn_camp_neutral(seat, kind);
        let prev = self.view(seat).pos;
        let target_id = kind.id();
        let mut keep_id = None;
        for (dx, dy) in [
            (0, -450),
            (0, 450),
            (-450, 0),
            (450, 0),
            (0, -180),
            (0, 180),
        ] {
            self.hero(seat).at(pos + Vec2::from_ints(dx, dy)).stop();
            if let Some(u) = self
                .view_of(seat)
                .units()
                .filter(|u| u.neutral_creep == Some(target_id))
                .min_by_key(|u| u.pos.distance_squared(pos))
                && u.pos.within(pos, Fixed::from_int(350))
            {
                keep_id = Some(u.id);
                break;
            }
        }
        let keep_id = keep_id.expect("camp neutral visible to seat after moving near camp");
        let camp = map_of(DOTA_ID)
            .camps
            .iter()
            .find(|c| c.spawn_box.contains(pos));
        let mates: Vec<EntityId> = self
            .view_of(seat)
            .units()
            .filter(|u| {
                u.kind == UnitKind::CreepNeutral
                    && u.id != keep_id
                    && camp.map_or_else(
                        || u.pos.within(pos, Fixed::from_int(600)),
                        |c| c.spawn_box.contains(u.pos),
                    )
            })
            .map(|u| u.id)
            .collect();
        for mate in mates {
            self.hero(seat).destroy(Target::Unit(mate));
        }
        self.hero(seat).at(prev).stop();
        self.advance(ms(50));
        (creep, pos)
    }
}

/// Starts an arena duel with Radiant wearing `artifact` (+ optional `enchantment`) crafted
/// strictly over the wire at `tier` (`1..=4`), optionally through `Dormant Curio`.
#[track_caller]
pub fn neutral_duel(
    radiant_hero: HeroId,
    dire_hero: HeroId,
    tier: u8,
    artifact: impl IntoItem,
    enchantment: Option<ItemId>,
    with_dormant_curio: bool,
) -> (TestServer, [SeatHandle; 2]) {
    let seed = 7;
    let key = master_key_for_neutral(
        0,
        radiant_hero,
        seed,
        tier,
        artifact,
        enchantment,
        with_dormant_curio,
    );
    let (mut s, [rad, dire]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .neutral_items(true)
        .seed(seed)
        .master_key(key)
        .seats([
            SeatSpec::radiant(radiant_hero).at(ARENA_WEST),
            SeatSpec::dire(dire_hero).at(ARENA_EAST),
        ])
        .build();
    s.hero(rad)
        .craft_neutral_item(tier, artifact, enchantment, with_dormant_curio);
    (s, [rad, dire])
}
