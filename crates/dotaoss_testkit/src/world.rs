//! Map, structure, vision, glyph/scan, rune, Roshan, Tormentor, Lotus Pool, and neutral helpers
//! on [`TestServer`].

use std::time::Duration;

use dotaoss_core::{CampDef, DOTA_ID, NeutralKind, map_of};
use dotaoss_proto::{
    AbilityId, DemoUnit, EntityId, EventKind, Fixed, ItemId, LairView, PoolView, RuneKind,
    RuneView, Target, Team, Tick, Ticks, TimeOfDayOverride, UnitKind, UnitView, Vec2,
};

use crate::{
    ActorRef, DurationExt, IntoActor, SeatHandle, TestServer, UnitHandle, UnitSnap,
    ticks_to_duration,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GlyphState {
    pub active: bool,
    pub active_for: Duration,
    pub ready_after: Option<Duration>,
    pub charges: Option<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScanRadar {
    pub at: Vec2,
    pub remaining: Duration,
    pub found: bool,
}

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
    let r = Fixed::from_int(radius);
    let id = server
        .raw_view(viewer.index())
        .units
        .iter()
        .filter(|u| u.team == team && u.kind == kind && u.pos.within(pos, r))
        .min_by_key(|u| u.pos.distance_squared(pos))?
        .id;
    Some(UnitHandle::new(viewer, id, false))
}

fn team_idx(team: Team) -> Option<usize> {
    match team {
        Team::Radiant => Some(0),
        Team::Dire => Some(1),
        _ => None,
    }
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

    #[must_use]
    pub fn map_trees(&self) -> &[Vec2] {
        self.sessions[0].statics().trees()
    }

    #[must_use]
    pub fn map_fountains(&self) -> [Vec2; 2] {
        self.sessions[0].statics().fountains()
    }

    #[track_caller]
    #[must_use]
    pub fn nearest_tree(&self, near: Vec2) -> (u32, Vec2) {
        self.map_trees()
            .iter()
            .enumerate()
            .min_by_key(|&(_, &pos)| near.distance_squared(pos))
            .map(|(idx, &pos)| (u32::try_from(idx).expect("tree index fits u32"), pos))
            .expect("dotaoss_testkit: map has at least one static tree")
    }

    #[track_caller]
    #[must_use]
    pub fn find_forest_cluster(&self, min_trees: usize, radius: i32) -> Vec2 {
        let trees = self.map_trees();
        let rad = Fixed::from_int(radius);
        trees
            .iter()
            .copied()
            .find(|&t| trees.iter().filter(|&&o| o.within(t, rad)).count() >= min_trees)
            .expect("dotaoss_testkit: map must contain a forest cluster meeting tree count")
    }

    #[must_use]
    #[track_caller]
    pub fn is_night(&self) -> bool {
        self.note_raw_read(|| "is_night".into());
        let view = self.raw_view(0);
        if let Some(ov) = view.time_of_day_override {
            return ov == TimeOfDayOverride::Night;
        }
        let schedule = self.sessions[0].statics().geometry().schedule();
        dotaoss_core::time_of_day(view.day_tick(), schedule).night
    }

    #[must_use]
    #[track_caller]
    pub fn ground_zone_count(&self, viewer: SeatHandle, ability: AbilityId) -> usize {
        self.view_of(viewer)
            .ground_zones
            .iter()
            .filter(|z| z.ability == ability)
            .count()
    }

    #[must_use]
    #[track_caller]
    pub fn can_see(&self, viewer: SeatHandle, target: impl IntoActor) -> bool {
        match target.into_actor() {
            ActorRef::Seat(s) => self.entity_of(viewer, s).is_some(),
            ActorRef::Unit(u) => self.try_unit_view_for(viewer, u).is_some(),
        }
    }

    #[must_use]
    #[track_caller]
    pub fn can_see_seat(&self, viewer: SeatHandle, target: SeatHandle) -> bool {
        self.can_see(viewer, target)
    }

    #[must_use]
    #[track_caller]
    pub fn can_see_unit(&self, viewer: SeatHandle, unit: UnitHandle) -> bool {
        self.can_see(viewer, unit)
    }

    #[must_use]
    #[track_caller]
    pub fn try_seen_hero(&self, viewer: SeatHandle, target: SeatHandle) -> Option<UnitSnap<'_>> {
        self.note_raw_read(|| "try_seen_hero".into());
        let id = self.try_resolve_seat_entity(viewer.index(), target)?;
        self.view_of(viewer).unit(id)
    }

    #[track_caller]
    #[must_use]
    pub fn seen_hero(&self, viewer: SeatHandle, target: SeatHandle) -> UnitSnap<'_> {
        let id = self.resolve_seat_entity(viewer.index(), target);
        self.view_of(viewer)
            .unit(id)
            .expect("dotaoss_testkit: visible seat hero")
    }

    #[track_caller]
    #[must_use]
    pub fn find_spectator_unit(
        &self,
        controller: SeatHandle,
        pred: impl Fn(&UnitView) -> bool,
    ) -> Option<UnitHandle> {
        self.full_unit(controller, pred)
    }

    #[track_caller]
    #[must_use]
    pub fn full_unit(
        &self,
        controller: SeatHandle,
        pred: impl Fn(&UnitView) -> bool,
    ) -> Option<UnitHandle> {
        self.spectator()
            .current()
            .expect("dotaoss_testkit: spectator session has no snapshot")
            .units
            .iter()
            .find(|u| pred(u))
            .map(|u| UnitHandle::new(controller, u.id, true))
    }

    // --- Structures, Lanes, Wards, Glyph & Scan ---

    fn team_map(&self, viewer: SeatHandle) -> &'static dotaoss_core::MapDef {
        map_of(self.sessions[viewer.index()].statics().metadata().map)
    }

    fn tower_table(&self, viewer: SeatHandle, team: Team) -> Option<&'static [(u8, u8, Vec2)]> {
        let map = self.team_map(viewer);
        [map.radiant_towers, map.dire_towers]
            .get(team_idx(team)?)
            .copied()
    }

    #[track_caller]
    #[must_use]
    pub fn nearest_tower(&self, viewer: SeatHandle, team: Team, near: Vec2) -> UnitHandle {
        let id = self
            .view_of(viewer)
            .units()
            .filter(|u| u.kind == UnitKind::Tower && u.team == team)
            .min_by_key(|u| u.pos.distance_squared(near))
            .unwrap_or_else(|| panic!("dotaoss_testkit: no living {team:?} tower visible"))
            .id;
        self.unit_handle(viewer, id)
    }

    #[must_use]
    pub fn try_tower(
        &self,
        viewer: SeatHandle,
        team: Team,
        lane: u8,
        tier: u8,
    ) -> Option<UnitHandle> {
        let (_, _, pos) = self
            .tower_table(viewer, team)?
            .iter()
            .copied()
            .find(|&(l, t, _)| l == lane && t == tier)?;
        find_near(self, viewer, team, UnitKind::Tower, pos, 200)
    }

    #[track_caller]
    #[must_use]
    pub fn tower(&self, viewer: SeatHandle, team: Team, lane: u8, tier: u8) -> UnitHandle {
        self.try_tower(viewer, team, lane, tier).unwrap_or_else(|| {
            panic!("dotaoss_testkit: {team:?} lane {lane} T{tier} tower not found")
        })
    }

    #[must_use]
    pub fn tier4_towers(&self, viewer: SeatHandle, team: Team) -> Vec<UnitHandle> {
        self.tower_table(viewer, team)
            .into_iter()
            .flatten()
            .copied()
            .filter(|&(_, t, _)| t == 4)
            .filter_map(|(_, _, pos)| find_near(self, viewer, team, UnitKind::Tower, pos, 200))
            .collect()
    }

    #[must_use]
    pub fn try_barracks(
        &self,
        viewer: SeatHandle,
        team: Team,
        lane: u8,
        ranged: bool,
    ) -> Option<UnitHandle> {
        let (_, _, pos) = self.team_map(viewer).barracks[team_idx(team)?]
            .iter()
            .copied()
            .find(|&(l, r, _)| l == lane && r == ranged)?;
        find_near(self, viewer, team, UnitKind::Barracks, pos, 200)
    }

    #[track_caller]
    #[must_use]
    pub fn barracks(&self, viewer: SeatHandle, team: Team, lane: u8, ranged: bool) -> UnitHandle {
        self.try_barracks(viewer, team, lane, ranged)
            .unwrap_or_else(|| {
                panic!("dotaoss_testkit: {team:?} lane {lane} barracks (ranged={ranged}) not found")
            })
    }

    #[track_caller]
    #[must_use]
    pub fn ancient(&self, viewer: SeatHandle, team: Team) -> UnitHandle {
        team_idx(team)
            .and_then(|i| self.team_map(viewer).ancients[i])
            .and_then(|pos| find_near(self, viewer, team, UnitKind::Ancient, pos, 300))
            .unwrap_or_else(|| panic!("dotaoss_testkit: {team:?} ancient not found"))
    }

    #[track_caller]
    #[must_use]
    pub fn fountain(&self, viewer: SeatHandle, team: Team) -> UnitHandle {
        self.find_unit(viewer, |u| u.kind == UnitKind::Fountain && u.team == team)
            .unwrap_or_else(|| panic!("dotaoss_testkit: {team:?} fountain not found"))
    }

    #[must_use]
    #[track_caller]
    pub fn lane_creeps(&self, viewer: SeatHandle, team: Team) -> Vec<UnitHandle> {
        self.find_units(viewer, |u| u.team == team && is_lane_creep(u.kind))
    }

    #[must_use]
    #[track_caller]
    pub fn observer_wards(&self, viewer: SeatHandle, team: Team) -> Vec<UnitHandle> {
        self.find_units(viewer, |u| u.team == team && u.kind == UnitKind::Ward)
    }

    #[must_use]
    #[track_caller]
    pub fn sentry_wards(&self, viewer: SeatHandle, team: Team) -> Vec<UnitHandle> {
        self.find_units(viewer, |u| u.team == team && u.kind == UnitKind::WardSentry)
    }

    #[must_use]
    #[track_caller]
    pub fn glyph_state(&self, viewer: SeatHandle, team: Team) -> Option<GlyphState> {
        self.note_raw_read(|| "glyph_state".into());
        let rate = self.tick_rate();
        let g = self
            .raw_view(viewer.index())
            .glyphs
            .iter()
            .find(|g| g.team == team)?;
        Some(GlyphState {
            active: g.active_for > 0,
            active_for: ticks_to_duration(Ticks::new(g.active_for), rate),
            ready_after: g
                .ready_after
                .map(|t| ticks_to_duration(Ticks::new(t), rate)),
            charges: g.charges,
        })
    }

    #[must_use]
    #[track_caller]
    pub fn scan_state(&self, viewer: SeatHandle, team: Team) -> Option<ScanState> {
        self.note_raw_read(|| "scan_state".into());
        let rate = self.tick_rate();
        let side = self.sessions[viewer.index()].scan(team)?;
        let game_tick = self.raw_view(viewer.index()).game_tick();
        Some(ScanState {
            charges: side.ledger.charges,
            next_charge_in: side.ledger.next_charge.map(|at| {
                ticks_to_duration(
                    Tick::new(at)
                        .since(Tick::new(game_tick))
                        .unwrap_or(Ticks::ZERO),
                    rate,
                )
            }),
            radars: side
                .radars
                .into_iter()
                .map(|r| ScanRadar {
                    at: r.at,
                    remaining: ticks_to_duration(r.ticks_left(), rate),
                    found: r.found,
                })
                .collect(),
        })
    }

    #[must_use]
    #[track_caller]
    pub fn aggro_target(&self, viewer: SeatHandle, unit: UnitHandle) -> Option<EntityId> {
        self.note_raw_read(|| "aggro_target".into());
        let id = self.try_resolve_unit_entity(viewer.index(), unit)?;
        self.raw_view(viewer.index())
            .aggro
            .iter()
            .find(|a| a.unit == id)
            .and_then(|a| a.target)
    }

    #[track_caller]
    pub fn wait_for_wave(&mut self, viewer: SeatHandle, team: Team, timeout: Duration) {
        self.wait_until(timeout, &format!("{team:?} lane wave spawns"), |s| {
            !s.lane_creeps(viewer, team).is_empty()
        });
    }

    #[track_caller]
    pub fn wait_for_structure_down(
        &mut self,
        viewer: SeatHandle,
        structure: UnitHandle,
        timeout: Duration,
    ) {
        let mark = self.checkpoint();
        let tid = self.try_resolve_unit_entity(viewer.index(), structure);
        self.wait_until(timeout, &format!("structure {:?} is destroyed", structure.id()), |s| {
            s.try_unit_view_for(viewer, structure).is_none()
                || tid.is_some_and(|tid| {
                    s.events_for(viewer)
                        .since(mark)
                        .find(|ev| matches!(ev, EventKind::StructureDestroyed { unit, .. } if *unit == tid))
                        .is_some()
                })
        });
    }

    #[track_caller]
    pub fn spawn_demo_dummy(&mut self, seat: SeatHandle) -> UnitHandle {
        let before: Vec<EntityId> = self
            .find_units(seat, |u| u.kind == UnitKind::TargetDummy)
            .into_iter()
            .map(UnitHandle::id)
            .collect();
        self.hero(seat).demo_dummy();
        self.find_unit(seat, |u| {
            u.kind == UnitKind::TargetDummy && !before.contains(&u.id)
        })
        .expect("dotaoss_testkit: spawned TargetDummy not visible")
    }

    #[track_caller]
    pub fn spawn_demo_dummy_at(&mut self, controller: SeatHandle, at: Vec2) -> UnitHandle {
        let handle = self.spawn_demo_dummy(controller);
        self.unit(handle).at(at);
        handle
    }

    // --- Runes, Neutrals, Jungle, Roshan & Lotus Pools ---

    /// Spawns `kind` beside `seat`, picks it up causally over the wire, and restores position.
    #[track_caller]
    pub fn grant_rune(&mut self, seat: SeatHandle, kind: RuneKind) {
        let saved = self.view(seat).pos;
        self.hero(seat).demo_rune(kind);
        let rune_id = self
            .view_of(seat)
            .rune_of_kind(kind)
            .unwrap_or_else(|| {
                panic!("dotaoss_testkit: DemoRune({kind:?}) spawned no visible rune")
            })
            .id;
        self.hero(seat).take(Target::Unit(rune_id));
        self.wait_until(3.s(), &format!("seat picks up {kind:?} rune"), |s| {
            s.view_of(seat).runes.iter().all(|r| r.id != rune_id)
        });
        if self.try_view(seat).is_some_and(|v| v.pos != saved) {
            self.hero(seat).at(saved).hold();
        }
    }

    #[track_caller]
    pub fn spawn_rune_visible(&mut self, seat: SeatHandle, kind: RuneKind, near: Vec2) -> RuneView {
        let spot = self
            .session(seat)
            .map()
            .rune_spots
            .iter()
            .min_by_key(|s| s.at.distance_squared(near))
            .expect("dotaoss_testkit: map has rune spots")
            .at;
        if self
            .try_view(seat)
            .is_some_and(|v| !v.pos.within(spot, Fixed::from_int(500)))
        {
            self.hero(seat).at(spot + Vec2::from_ints(-80, 0));
        }
        self.spawn_rune(kind, spot);
        self.wait_until(
            1.s(),
            &format!("spawned rune {kind:?} becomes visible"),
            |s| s.view_of(seat).rune_of_kind(kind).is_some(),
        );
        *self
            .view_of(seat)
            .rune_of_kind(kind)
            .expect("dotaoss_testkit: spawned rune visible")
    }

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

    #[must_use]
    #[track_caller]
    pub fn roshan_id(&self, viewer: SeatHandle) -> Option<EntityId> {
        self.view_of(viewer)
            .units()
            .find(|u| u.kind == UnitKind::Roshan)
            .map(|u| u.id)
    }

    #[must_use]
    #[track_caller]
    pub fn roshan(&self, viewer: SeatHandle) -> Option<UnitHandle> {
        self.roshan_id(viewer)
            .map(|id| self.unit_handle(viewer, id))
    }

    #[must_use]
    pub fn find_roshan(&self, viewer: SeatHandle) -> Option<(UnitHandle, Vec2)> {
        let h = self.roshan(viewer)?;
        Some((h, self.unit_view(h).pos))
    }

    #[track_caller]
    pub fn find_roshan_in_pit(&mut self, viewer: SeatHandle) -> (UnitHandle, Vec2) {
        self.hero(viewer)
            .at(dotaoss_core::ROSHAN_LAIR.day + Vec2::from_ints(-80, 0))
            .hold();
        self.wait_until(1.s(), "Roshan visible inside day pit", |s| {
            s.find_roshan(viewer).is_some()
        });
        self.find_roshan(viewer)
            .expect("dotaoss_testkit: Roshan standing inside day pit")
    }

    #[must_use]
    #[track_caller]
    pub fn camp_neutrals(&self, viewer: SeatHandle, camp: &CampDef) -> Vec<EntityId> {
        self.view_of(viewer)
            .units()
            .filter(|u| u.kind == UnitKind::CreepNeutral && camp.spawn_box.contains(u.pos))
            .map(|u| u.id)
            .collect()
    }

    #[must_use]
    #[track_caller]
    pub fn lair(&self, viewer: SeatHandle) -> Option<LairView> {
        self.view_of(viewer).lairs.first().copied()
    }

    #[must_use]
    #[track_caller]
    pub fn pool_near(&self, viewer: SeatHandle, near: Vec2) -> Option<PoolView> {
        let id = self
            .view_of(viewer)
            .units()
            .filter(|u| u.kind == UnitKind::LotusPool)
            .min_by_key(|u| u.pos.distance_squared(near))?
            .id;
        self.view_of(viewer)
            .pools
            .iter()
            .find(|p| p.id == id)
            .copied()
    }

    #[track_caller]
    pub fn find_camp_neutral(&mut self, seat: SeatHandle, kind: NeutralKind) -> (UnitHandle, Vec2) {
        let (_, pos) = self.spawn_camp_neutral(seat, kind);
        self.hero(seat).at(pos).hold();
        let id = self
            .view_of(seat)
            .units()
            .filter(|u| u.neutral_creep == Some(kind.id()))
            .min_by_key(|u| u.pos.distance_squared(pos))
            .expect("dotaoss_testkit: camp neutral visible after moving beside it")
            .id;
        (self.unit_handle(seat, id), pos)
    }

    #[track_caller]
    fn convert_neutral(
        &mut self,
        seat: SeatHandle,
        kind: NeutralKind,
        at: Vec2,
        verb: &str,
        convert: impl FnOnce(&mut Self, UnitHandle),
    ) -> UnitHandle {
        let near = self.view(seat).pos + Vec2::from_ints(120, 0);
        let creep = self.spawn_demo_neutral_at(seat, kind, near);
        convert(self, creep);
        let want_team = seat.team();
        self.wait_until(
            2.s(),
            &format!("{verb} {kind:?} joins {want_team:?}"),
            |s| s.try_unit_view(creep).is_some_and(|u| u.team == want_team),
        );
        self.unit(creep).at(at).stop();
        creep
    }

    #[track_caller]
    pub fn dominate_neutral(
        &mut self,
        seat: SeatHandle,
        kind: NeutralKind,
        at: Vec2,
    ) -> UnitHandle {
        let helm = if kind.def().ancient {
            ItemId::HELM_OF_THE_OVERLORD
        } else {
            ItemId::HELM_OF_THE_DOMINATOR
        };
        self.convert_neutral(seat, kind, at, "dominated", |s, creep| {
            s.ensure_ready_item(seat, helm);
            s.hero(seat)
                .use_item_on(helm, creep)
                .until_cast_within(2.s());
        })
    }

    #[track_caller]
    pub fn persuade_neutral(
        &mut self,
        seat: SeatHandle,
        kind: NeutralKind,
        at: Vec2,
    ) -> UnitHandle {
        self.convert_neutral(seat, kind, at, "persuaded", |s, creep| {
            let need_level = if kind.def().ancient { 18 } else { 7 };
            s.hero(seat)
                .level(need_level)
                .max_abilities()
                .refresh_hero(true, true);
            if kind.def().ancient && !s.player(seat).has_shard() {
                s.hero(seat).shard();
            }
            s.hero(seat)
                .cast_on(AbilityId::HOLY_PERSUASION, creep)
                .until_cast_within(2.s());
        })
    }

    #[track_caller]
    pub fn enchant_neutral(&mut self, seat: SeatHandle, kind: NeutralKind, at: Vec2) -> UnitHandle {
        self.convert_neutral(seat, kind, at, "enchanted", |s, creep| {
            s.hero(seat)
                .level(7)
                .max_abilities()
                .refresh_hero(true, true);
            s.hero(seat)
                .cast_on(AbilityId::ENCHANT, creep)
                .until_cast_within(2.s());
        })
    }

    #[track_caller]
    pub fn spawn_demo_neutral_at(
        &mut self,
        controller: SeatHandle,
        kind: NeutralKind,
        at: Vec2,
    ) -> UnitHandle {
        self.spawn_unit(
            controller,
            Team::Demo,
            DemoUnit::Neutral { id: kind.id() },
            at,
        )
    }

    #[track_caller]
    pub fn spawn_isolated_camp_neutral(
        &mut self,
        seat: SeatHandle,
        kind: NeutralKind,
    ) -> (UnitHandle, Vec2) {
        let (creep, pos) = self.spawn_camp_neutral(seat, kind);
        let (prev, target_id) = (self.view(seat).pos, kind.id());
        let keep_id = [
            (0, -450),
            (0, 450),
            (-450, 0),
            (450, 0),
            (0, -180),
            (0, 180),
        ]
        .into_iter()
        .find_map(|(dx, dy)| {
            self.hero(seat).at(pos + Vec2::from_ints(dx, dy)).stop();
            self.view_of(seat)
                .units()
                .filter(|u| u.neutral_creep == Some(target_id))
                .min_by_key(|u| u.pos.distance_squared(pos))
                .filter(|u| u.pos.within(pos, Fixed::from_int(350)))
                .map(|u| u.id)
        })
        .expect("camp neutral visible to seat after moving near camp");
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
        (creep, pos)
    }
}
