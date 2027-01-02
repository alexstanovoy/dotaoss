//! Shared per-side observation memory folded once per tick and shared across a team's seats.

use std::collections::VecDeque;
use std::sync::Arc;

use dotaoss_client_sdk::{
    ClientSession, MAX_RECENT_EVENTS, MatchStatic, ObservedEvent, SessionError, SharedTeamView,
    validate_position_deltas,
};
use dotaoss_core::map_of;
use dotaoss_proto::{
    EntityId, EventKind, Heard, SideRecord, SlotId, Talents, Team, Tick, UnitKind, UnitView, Vec2,
    WorkshopCastability, WorldView, limits::MAX_SEATS,
};

use super::memory::BodyMemory;
use super::missiles::{LootTrack, MissileTrack, Missiles};
use super::tracks::{EntityTrack, Tracks, is_illusion};

/// Latest observation of a seat's hero tracked by `owner` (`SlotId`),
/// surviving enemy handle rotation across fog while refusing to let an
/// unidentified body (such as a camouflaged enemy illusion) overwrite an
/// already-identified primary hero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SeatHeroTrack {
    pub slot: SlotId,
    /// Handle of the remembered hero body owned by `slot` (the identified
    /// primary hero once seen with `PlayerView.unit == Some(id)`, or the
    /// latest unidentified candidate if never yet identified).
    pub last_id: EntityId,
    /// Tick when `last_id` was last seen in view.
    pub last_seen_tick: u32,
    /// Position of `last_id` when last seen.
    pub last_pos: Vec2,
    /// Whether `last_id` was positively identified as the seat's primary hero
    /// (`PlayerView.unit == Some(id)`). When `false`, identity is ambiguous or
    /// undisclosed (for example, a camouflaged enemy image seen while
    /// `PlayerView.unit` was `None`).
    pub identified: bool,
    /// Whether `last_id` itself is visible in the current view.
    ///
    /// When an identified hero is in fog and only an unidentified candidate
    /// (such as a camouflaged enemy illusion) is visible, `visible` is `false`
    /// while `visible_count > 0`, exposing the ambiguity without overwriting
    /// `last_id` or `last_pos`.
    pub visible: bool,
    /// Number of visible non-marked-illusion hero bodies owned by `slot` in
    /// the current view (including any camouflaged enemy illusions).
    pub visible_count: u8,
}

/// Shared observation memory for one side (or a spectator): the latest validated
/// side record behind an [`Arc`], entity tracks, remembered bodies, missile and
/// loot tracks, recent events, and per-owner hero observations.
#[derive(Clone, Debug, PartialEq)]
pub struct TeamMemory {
    statics: Arc<MatchStatic>,
    viewer: Option<Team>,
    forget_after_ticks: u32,
    record: Option<Arc<SideRecord>>,
    tracks: Tracks,
    bodies: BodyMemory,
    missiles: Missiles,
    recent_events: VecDeque<ObservedEvent>,
    workshop_castability: Vec<(EntityId, WorkshopCastability)>,
    recent_team_lines: VecDeque<Heard>,
    seat_heroes: [Option<SeatHeroTrack>; MAX_SEATS],
    seat_talents: [Talents; MAX_SEATS],
}

impl TeamMemory {
    /// Creates an empty shared observation memory for one match and viewer (`Some(team)` or `None`
    /// for a spectator).
    pub fn new(statics: Arc<MatchStatic>, viewer: Option<Team>, forget_after_ticks: u32) -> Self {
        Self {
            statics,
            viewer,
            forget_after_ticks,
            record: None,
            tracks: Tracks::default(),
            bodies: BodyMemory::default(),
            missiles: Missiles::default(),
            recent_events: VecDeque::with_capacity(MAX_RECENT_EVENTS),
            workshop_castability: Vec::new(),
            recent_team_lines: VecDeque::new(),
            seat_heroes: [None; MAX_SEATS],
            seat_talents: [Talents::default(); MAX_SEATS],
        }
    }

    /// Validates position deltas of `view` against the currently tracked entities.
    pub fn validate_position_deltas(&self, view: &WorldView) -> Result<(), SessionError> {
        validate_position_deltas(self.tracks.all().iter().map(|t| (t.id, t.unit.pos)), view)
    }

    /// Folds one validated [`SharedTeamView`] once for the entire side, validating position deltas
    /// before mutating any state. Returns `true` when the viewer changed.
    pub fn fold_shared_team_view(&mut self, shared: &SharedTeamView) -> Result<bool, SessionError> {
        let record = shared.record();
        let viewer_changed = self
            .record
            .as_ref()
            .is_some_and(|prev| prev.view.viewer != record.view.viewer);
        if !viewer_changed {
            self.validate_position_deltas(&record.view)?;
        }
        let paused = self.record.as_ref().is_some_and(|prev| {
            prev.tick == record.tick
                && record.view.skipped_ticks.is_empty()
                && record.events.is_empty()
                && (record.view.pause.is_some() || prev.view.pause.is_some())
        });
        self.fold_record(Arc::clone(record), viewer_changed, paused);
        Ok(viewer_changed)
    }

    /// Folds one already-validated [`Arc<SideRecord>`] into this memory.
    pub(crate) fn fold_record(
        &mut self,
        record: Arc<SideRecord>,
        viewer_changed: bool,
        paused: bool,
    ) {
        if paused {
            if viewer_changed {
                self.reset_for_viewer(record.view.viewer);
                self.fold_view(&record.view);
                self.tracks.refresh_activities(
                    map_of(self.statics.metadata().map),
                    self.statics.metadata().tick_rate,
                );
            }
            self.record = Some(record);
            return;
        }
        if viewer_changed {
            self.reset_for_viewer(record.view.viewer);
        }
        let map = map_of(self.statics.metadata().map);
        let rate = self.statics.metadata().tick_rate;
        for skipped in &record.view.skipped_ticks {
            self.tracks
                .fold_events(skipped.tick.index(), &skipped.events);
            self.tracks.refresh_activities(map, rate);
            self.push_recent_events(skipped.tick, &skipped.events);
        }
        self.fold_view(&record.view);
        self.tracks.fold_events(record.tick.index(), &record.events);
        self.tracks.refresh_activities(map, rate);
        self.push_recent_events(record.tick, &record.events);
        self.record = Some(record);
    }

    /// Seeds tracking from an already-populated [`ClientSession`], preserving retained `previous`
    /// and `current` snapshots and events in causal order.
    pub(crate) fn from_client_session(session: &ClientSession) -> Self {
        let viewer = session
            .slot()
            .map(|_| session.team())
            .or_else(|| session.current().and_then(|view| view.viewer));
        let mut memory = Self::new(
            Arc::clone(session.statics()),
            viewer,
            session.options().forget_after_ticks,
        );
        let mut folded_events = false;
        if let Some(prev) = session.previous_arc().cloned() {
            memory.seed_record(prev, false, &mut folded_events);
        }
        if let Some(current) = session.current_arc().cloned() {
            let viewer_changed = session
                .previous()
                .is_some_and(|prev| prev.viewer != current.view.viewer);
            memory.seed_record(current, viewer_changed, &mut folded_events);
        }
        if folded_events {
            memory.tracks.refresh_activities(
                map_of(memory.statics.metadata().map),
                memory.statics.metadata().tick_rate,
            );
        }
        memory.recent_events.clear();
        memory
            .recent_events
            .extend(session.recent_events().iter().cloned());
        memory.sync_from_session(session);
        memory
    }

    fn seed_record(
        &mut self,
        record: Arc<SideRecord>,
        viewer_changed: bool,
        folded_events: &mut bool,
    ) {
        if viewer_changed {
            self.reset_for_viewer(record.view.viewer);
        }
        let map = map_of(self.statics.metadata().map);
        let rate = self.statics.metadata().tick_rate;
        for skipped in &record.view.skipped_ticks {
            self.tracks
                .fold_events(skipped.tick.index(), &skipped.events);
            self.tracks.refresh_activities(map, rate);
        }
        self.fold_view(&record.view);
        if !record.events.is_empty() {
            self.tracks.fold_events(record.tick.index(), &record.events);
            *folded_events = true;
        }
        self.record = Some(record);
    }

    /// Syncs per-side auxiliary caches (`workshop_castability` and `recent_team_lines`) from one
    /// seat's [`ClientSession`].
    pub(crate) fn sync_from_session(&mut self, session: &ClientSession) {
        let castability = session.workshop_castability();
        if self.workshop_castability != castability {
            self.workshop_castability.clear();
            self.workshop_castability.extend_from_slice(castability);
        }
        if !self
            .recent_team_lines
            .iter()
            .eq(session.recent_team_lines())
        {
            self.recent_team_lines.clear();
            self.recent_team_lines
                .extend(session.recent_team_lines().cloned());
        }
    }

    fn reset_for_viewer(&mut self, viewer: Option<Team>) {
        self.viewer = viewer;
        self.tracks = Tracks::default();
        self.bodies = BodyMemory::default();
        self.missiles = Missiles::default();
        self.recent_events.clear();
        self.workshop_castability.clear();
        self.recent_team_lines.clear();
        self.seat_heroes = [None; MAX_SEATS];
        self.seat_talents = [Talents::default(); MAX_SEATS];
    }

    fn fold_view(&mut self, view: &WorldView) {
        let map = map_of(self.statics.metadata().map);
        let rate = self.statics.metadata().tick_rate;
        let viewer = view.viewer.or(self.viewer);
        self.tracks
            .fold_snapshot(view, viewer, self.forget_after_ticks);
        self.tracks.refresh_activities(map, rate);
        self.bodies.fold(view);
        self.missiles
            .fold(view.tick.index(), &view.projectiles, &view.loot);
        self.fold_seat_heroes(view);
    }

    fn fold_seat_heroes(&mut self, view: &WorldView) {
        let tick = view.tick.index();
        for entry in self.seat_heroes.iter_mut().flatten() {
            entry.visible = false;
            entry.visible_count = 0;
        }
        let mut visible_counts = [0u8; MAX_SEATS];
        for unit in &view.units {
            if unit.kind != UnitKind::Hero || is_illusion(unit) {
                continue;
            }
            let Some(slot) = unit.owner else {
                continue;
            };
            let idx = usize::from(slot.index());
            let Some(entry) = self.seat_heroes.get_mut(idx) else {
                continue;
            };
            visible_counts[idx] = visible_counts[idx].saturating_add(1);
            let player_unit = view.player(slot).and_then(|player| player.unit);
            let is_primary = player_unit == Some(unit.id);
            let known_other_primary = player_unit.is_some_and(|primary| primary != unit.id);
            match entry {
                Some(existing) => {
                    if is_primary {
                        existing.last_id = unit.id;
                        existing.last_seen_tick = tick;
                        existing.last_pos = unit.pos;
                        existing.identified = true;
                        existing.visible = true;
                    } else if existing.identified {
                        if !known_other_primary && unit.id == existing.last_id {
                            existing.last_seen_tick = tick;
                            existing.last_pos = unit.pos;
                            existing.visible = true;
                        }
                    } else if !known_other_primary && !existing.visible {
                        existing.last_id = unit.id;
                        existing.last_seen_tick = tick;
                        existing.last_pos = unit.pos;
                        existing.visible = true;
                    }
                }
                None if !known_other_primary => {
                    *entry = Some(SeatHeroTrack {
                        slot,
                        last_id: unit.id,
                        last_seen_tick: tick,
                        last_pos: unit.pos,
                        identified: is_primary,
                        visible: true,
                        visible_count: 0,
                    });
                }
                None => {}
            }
        }
        for (entry, count) in self.seat_heroes.iter_mut().zip(visible_counts) {
            if let Some(track) = entry {
                track.visible_count = count;
            }
        }
        for told in &view.talents {
            if let Some(entry) = self.seat_talents.get_mut(usize::from(told.slot.index())) {
                *entry = told.learned;
            }
        }
    }

    fn push_recent_events(&mut self, tick: Tick, events: &[EventKind]) {
        for event in events {
            if matches!(event, EventKind::AttackLaunched { .. }) {
                continue;
            }
            if self.recent_events.len() == MAX_RECENT_EVENTS {
                self.recent_events.pop_front();
            }
            self.recent_events.push_back(ObservedEvent {
                tick,
                kind: event.clone(),
            });
        }
    }

    /// The match's immutable static data.
    #[inline]
    pub fn statics(&self) -> &Arc<MatchStatic> {
        &self.statics
    }

    /// The static map definition for this match.
    #[inline]
    pub fn map(&self) -> &'static dotaoss_core::MapDef {
        map_of(self.statics.metadata().map)
    }

    /// Which side this memory represents, or `None` for a whole-map spectator.
    #[inline]
    pub const fn viewer(&self) -> Option<Team> {
        self.viewer
    }

    /// The latest folded side record behind its shared [`Arc`].
    #[inline]
    pub const fn record(&self) -> Option<&Arc<SideRecord>> {
        self.record.as_ref()
    }

    /// The latest folded world view.
    #[inline]
    pub fn view(&self) -> Option<&WorldView> {
        self.record.as_deref().map(|record| &record.view)
    }

    /// The tick of the latest folded view.
    #[inline]
    pub fn tick(&self) -> Option<Tick> {
        self.record.as_deref().map(|record| record.tick)
    }

    /// The learned talents last told of a tracked hero; empty for an untracked entity.
    #[inline]
    pub fn talents_of(&self, id: EntityId) -> Talents {
        self.tracks
            .get(id)
            .map_or(Talents::default(), |track| track.talents)
    }

    /// The learned talents last told for `slot`, keyed by seat so enemy handle rotation preserves
    /// them even when `PlayerView.unit` is absent.
    #[inline]
    pub fn talents_of_seat(&self, slot: SlotId) -> Talents {
        self.seat_talents
            .get(usize::from(slot.index()))
            .copied()
            .unwrap_or_default()
    }

    /// One remembered entity by its full opaque handle.
    #[inline]
    pub fn entity(&self, id: EntityId) -> Option<&EntityTrack> {
        self.tracks.get(id)
    }

    /// All remembered entities, sorted by full opaque handle.
    #[inline]
    pub fn entities(&self) -> &[EntityTrack] {
        self.tracks.all()
    }

    /// Latest hero observation for `slot`, tracked by `owner` (`SlotId`) across fog and handle
    /// rotation while preserving an identified primary hero against ambiguous/undisclosed bodies.
    #[inline]
    pub fn hero_by_owner(&self, slot: SlotId) -> Option<&SeatHeroTrack> {
        self.seat_heroes
            .get(usize::from(slot.index()))
            .and_then(Option::as_ref)
    }

    /// All visible non-illusion hero bodies owned by `slot` in the current view.
    pub fn visible_heroes_by_owner(&self, slot: SlotId) -> impl Iterator<Item = &UnitView> {
        self.view()
            .into_iter()
            .flat_map(|view| view.units.iter())
            .filter(move |unit| {
                unit.kind == UnitKind::Hero && unit.owner == Some(slot) && !is_illusion(unit)
            })
    }

    /// All tracked non-illusion hero records owned by `slot`, including unseen tracks still within
    /// the retention window.
    pub fn tracked_heroes_by_owner(&self, slot: SlotId) -> impl Iterator<Item = &EntityTrack> {
        self.tracks.all().iter().filter(move |track| {
            track.unit.kind == UnitKind::Hero
                && track.unit.owner == Some(slot)
                && !is_illusion(&track.unit)
        })
    }

    /// All remembered enemy hero observations, keyed by `owner`.
    pub fn enemy_heroes(&self) -> impl Iterator<Item = &SeatHeroTrack> {
        let viewer = self.viewer;
        self.seat_heroes.iter().flatten().filter(move |entry| {
            self.statics
                .pick(entry.slot)
                .is_some_and(|pick| viewer.is_none_or(|team| pick.team != team))
        })
    }

    /// What is known of a unit and how many ticks ago that was true: it in
    /// view, else the entity's track, else the body its seat last had.
    #[inline]
    pub fn known(&self, id: EntityId) -> Option<(&UnitView, u32)> {
        let view = self.view()?;
        if let Some(unit) = view.unit(id) {
            return Some((unit, 0));
        }
        if let Some(track) = self.tracks.get(id) {
            return Some((
                &track.unit,
                view.tick.index().saturating_sub(track.last_seen_tick),
            ));
        }
        let held = self.bodies.get(id)?;
        Some((&held.unit, view.tick.index().saturating_sub(held.tick)))
    }

    /// The body a seat last stood in, whether or not it still stands.
    pub fn body_of(&self, slot: SlotId) -> Option<EntityId> {
        let view = self.view()?;
        view.player(slot)
            .and_then(|player| player.unit)
            .or_else(|| self.bodies.hero_of(slot))
    }

    /// The courier a seat last had, whether or not it stands.
    pub fn courier_of(&self, slot: SlotId) -> Option<EntityId> {
        let view = self.view()?;
        view.units
            .iter()
            .find(|unit| unit.kind == UnitKind::Courier && unit.owner == Some(slot))
            .map(|unit| unit.id)
            .or_else(|| self.bodies.courier_of(slot))
    }

    /// Live projectiles, sorted by handle.
    #[inline]
    pub fn missiles(&self) -> &[MissileTrack] {
        self.missiles.missiles()
    }

    /// Items on the ground, sorted by handle.
    #[inline]
    pub fn loot(&self) -> &[LootTrack] {
        self.missiles.loot()
    }

    /// Recent non-attack-launch events observed by this side.
    #[inline]
    pub fn recent_events(&self) -> &VecDeque<ObservedEvent> {
        &self.recent_events
    }

    /// Workshop castability rows for the current tick, in entity-handle order.
    #[inline]
    pub fn workshop_castability(&self) -> &[(EntityId, WorkshopCastability)] {
        &self.workshop_castability
    }

    /// Up to 32 recent team pings and calls heard by this side, oldest first.
    #[inline]
    pub fn recent_team_lines(&self) -> impl DoubleEndedIterator<Item = &Heard> {
        self.recent_team_lines.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::tests::{side_record, test_match_info, unit_row, view_at};
    use dotaoss_proto::{HeroId, PlayerView, TalentView, Ticks};

    fn enemy_hero(id: u32, slot: SlotId, pos: Vec2, hp: i32) -> UnitView {
        let mut unit = unit_row(id, UnitKind::Hero, hp);
        unit.team = Team::Dire;
        unit.owner = Some(slot);
        unit.hero = Some(HeroId::LINA);
        unit.pos = pos;
        unit.own = None;
        unit
    }

    #[test]
    fn enemy_heroes_are_tracked_by_owner_across_handle_rotation_and_absent_player_unit() {
        let mut info = test_match_info();
        let enemy_slot = SlotId::of::<1>();
        info.picks.push(dotaoss_proto::Pick {
            slot: enemy_slot,
            team: Team::Dire,
            hero: HeroId::LINA,
        });
        let statics = MatchStatic::new(&info).unwrap();
        let mut memory = TeamMemory::new(
            Arc::clone(&statics),
            Some(Team::Radiant),
            dotaoss_client_sdk::DEFAULT_FORGET_AFTER_TICKS,
        );

        let enemy_player = PlayerView {
            slot: enemy_slot,
            team: Team::Dire,
            hero: HeroId::LINA,
            unit: None, // PlayerView.unit is None when enemy identity is ambiguous/undisclosed
            level: 10,
            kills: 0,
            deaths: 0,
            assists: 0,
            respawn_left: Ticks::ZERO,
            seen_at: Some(Tick::new(10)),
            bought_back_at: None,
            abandoned: false,
            connected: true,
            own: None,
        };
        // Tick 10: enemy enters sight under handle 20 with PlayerView.unit = None.
        let mut v10 = view_at(
            10,
            vec![
                unit_row(1, UnitKind::Hero, 600),
                enemy_hero(20, enemy_slot, Vec2::from_ints(500, 500), 600),
            ],
        );
        v10.players.push(enemy_player.clone());
        let shared10 = SharedTeamView::new(&statics, Arc::new(side_record(v10))).unwrap();
        memory.fold_shared_team_view(&shared10).unwrap();

        let h10 = memory
            .hero_by_owner(enemy_slot)
            .expect("enemy tracked by owner");
        assert_eq!(h10.last_id, EntityId::new(20, 1));
        assert_eq!(h10.last_seen_tick, 10);
        assert_eq!(h10.last_pos, Vec2::from_ints(500, 500));
        assert!(!h10.identified);
        assert!(h10.visible);
        assert_eq!(h10.visible_count, 1);
        assert_eq!(memory.enemy_heroes().count(), 1);

        // Tick 11: enemy steps into fog.
        let mut v11 = view_at(11, vec![unit_row(1, UnitKind::Hero, 600)]);
        v11.players.push(enemy_player.clone());
        let shared11 = SharedTeamView::new(&statics, Arc::new(side_record(v11))).unwrap();
        memory.fold_shared_team_view(&shared11).unwrap();

        let h11 = memory
            .hero_by_owner(enemy_slot)
            .expect("still remembered in fog");
        assert_eq!(h11.last_id, EntityId::new(20, 1));
        assert_eq!(h11.last_seen_tick, 10);
        assert_eq!(h11.last_pos, Vec2::from_ints(500, 500));
        assert!(!h11.identified);
        assert!(!h11.visible);
        assert_eq!(h11.visible_count, 0);

        // Tick 25: enemy re-enters sight with rotated handle 35 and talents delivered without PlayerView.unit.
        let talents_t25 = Talents { bits: 0b0000_0101 };
        let mut v25 = view_at(
            25,
            vec![
                unit_row(1, UnitKind::Hero, 600),
                enemy_hero(35, enemy_slot, Vec2::from_ints(900, 700), 540),
            ],
        );
        v25.players.push(enemy_player);
        v25.talents.push(TalentView {
            slot: enemy_slot,
            learned: talents_t25,
            attribute_bonus: 0,
            may_learn: None,
            may_learn_attribute_bonus: None,
        });
        memory.fold_record(Arc::new(side_record(v25)), false, false);

        let h25 = memory
            .hero_by_owner(enemy_slot)
            .expect("updated to rotated handle");
        assert_eq!(h25.last_id, EntityId::new(35, 1));
        assert_eq!(h25.last_seen_tick, 25);
        assert_eq!(h25.last_pos, Vec2::from_ints(900, 700));
        assert!(!h25.identified);
        assert!(h25.visible);
        assert_eq!(h25.visible_count, 1);
        assert_eq!(memory.talents_of_seat(enemy_slot), talents_t25);
        assert_eq!(memory.talents_of(EntityId::new(35, 1)), talents_t25);
        assert_eq!(memory.visible_heroes_by_owner(enemy_slot).count(), 1);
        assert_eq!(memory.tracked_heroes_by_owner(enemy_slot).count(), 2);
    }

    #[test]
    fn team_wide_replacement_evicts_replaced_bodies_for_all_allied_seats() {
        let mut info = test_match_info();
        let ally_slot = SlotId::of::<2>();
        info.picks.push(dotaoss_proto::Pick {
            slot: ally_slot,
            team: Team::Radiant,
            hero: HeroId::AXE,
        });
        let statics = MatchStatic::new(&info).unwrap();
        let mut memory = TeamMemory::new(
            Arc::clone(&statics),
            Some(Team::Radiant),
            dotaoss_client_sdk::DEFAULT_FORGET_AFTER_TICKS,
        );

        let ally_hero = |id: u32, pos: Vec2, illusion: bool| {
            let mut u = unit_row(id, UnitKind::Hero, 600);
            u.team = Team::Radiant;
            u.owner = Some(ally_slot);
            u.hero = Some(HeroId::AXE);
            u.pos = pos;
            u.is_illusion = illusion;
            u
        };
        let ally_courier = |id: u32, pos: Vec2| {
            let mut u = unit_row(id, UnitKind::Courier, 150);
            u.team = Team::Radiant;
            u.owner = Some(ally_slot);
            u.hero = None;
            u.pos = pos;
            u
        };
        let ally_player = |unit: Option<EntityId>| PlayerView {
            slot: ally_slot,
            team: Team::Radiant,
            hero: HeroId::AXE,
            unit,
            level: 1,
            kills: 0,
            deaths: 0,
            assists: 0,
            respawn_left: Ticks::ZERO,
            seen_at: Some(Tick::new(10)),
            bought_back_at: None,
            abandoned: false,
            connected: true,
            own: Some(dotaoss_proto::OwnPlayerView {
                gold: 600,
                stash: Some(vec![None; 6]),
                ..Default::default()
            }),
        };

        let old_hero = EntityId::new(10, 1);
        let ally_illusion = EntityId::new(11, 1);
        let old_courier = EntityId::new(12, 1);
        let mut v10 = view_at(
            10,
            vec![
                unit_row(1, UnitKind::Hero, 600),
                ally_hero(10, Vec2::from_ints(200, 200), false),
                ally_hero(11, Vec2::from_ints(240, 200), true),
                ally_courier(12, Vec2::from_ints(150, 150)),
            ],
        );
        v10.players.push(ally_player(Some(old_hero)));
        let shared10 = SharedTeamView::new(&statics, Arc::new(side_record(v10))).unwrap();
        memory.fold_shared_team_view(&shared10).unwrap();
        assert!(memory.entity(old_hero).is_some());
        assert!(memory.entity(ally_illusion).is_some());
        assert!(memory.entity(old_courier).is_some());

        // Tick 11: ally slot 2 gets a replacement hero (13) and replacement courier (14).
        let new_hero = EntityId::new(13, 1);
        let new_courier = EntityId::new(14, 1);
        let mut v11 = view_at(
            11,
            vec![
                unit_row(1, UnitKind::Hero, 600),
                ally_hero(11, Vec2::from_ints(245, 200), true),
                ally_hero(13, Vec2::from_ints(300, 200), false),
                ally_courier(14, Vec2::from_ints(160, 150)),
            ],
        );
        v11.players.push(ally_player(Some(new_hero)));
        let shared11 = SharedTeamView::new(&statics, Arc::new(side_record(v11))).unwrap();
        memory.fold_shared_team_view(&shared11).unwrap();

        assert!(memory.entity(old_hero).is_none(), "old ally hero evicted");
        assert!(
            memory.entity(old_courier).is_none(),
            "old ally courier evicted"
        );
        assert!(
            memory.entity(ally_illusion).is_some(),
            "ally illusion retained"
        );
        assert!(
            memory.entity(new_hero).is_some(),
            "replacement hero tracked"
        );
        assert!(
            memory.entity(new_courier).is_some(),
            "replacement courier tracked"
        );
    }

    #[test]
    fn camouflaged_enemy_illusion_does_not_overwrite_identified_hero() {
        let mut info = test_match_info();
        let enemy_slot = SlotId::of::<1>();
        info.picks.push(dotaoss_proto::Pick {
            slot: enemy_slot,
            team: Team::Dire,
            hero: HeroId::LINA,
        });
        let statics = MatchStatic::new(&info).unwrap();
        let mut memory = TeamMemory::new(
            Arc::clone(&statics),
            Some(Team::Radiant),
            dotaoss_client_sdk::DEFAULT_FORGET_AFTER_TICKS,
        );

        let enemy_player = |unit: Option<EntityId>| PlayerView {
            slot: enemy_slot,
            team: Team::Dire,
            hero: HeroId::LINA,
            unit,
            level: 10,
            kills: 0,
            deaths: 0,
            assists: 0,
            respawn_left: Ticks::ZERO,
            seen_at: Some(Tick::new(10)),
            bought_back_at: None,
            abandoned: false,
            connected: true,
            own: None,
        };

        let real_id = EntityId::new(20, 1);
        let real_pos = Vec2::from_ints(500, 500);
        let image_pos = Vec2::from_ints(900, 900);

        // Tick 10: enemy hero 20 is visible and identified (`PlayerView.unit == Some(20)`).
        let mut v10 = view_at(
            10,
            vec![
                unit_row(1, UnitKind::Hero, 600),
                enemy_hero(20, enemy_slot, real_pos, 600),
            ],
        );
        v10.players.push(enemy_player(Some(real_id)));
        let shared10 = SharedTeamView::new(&statics, Arc::new(side_record(v10))).unwrap();
        memory.fold_shared_team_view(&shared10).unwrap();

        let h10 = memory
            .hero_by_owner(enemy_slot)
            .expect("enemy hero tracked");
        assert_eq!(h10.last_id, real_id);
        assert_eq!(h10.last_seen_tick, 10);
        assert_eq!(h10.last_pos, real_pos);
        assert!(h10.identified);
        assert!(h10.visible);
        assert_eq!(h10.visible_count, 1);

        // Tick 11: real hero steps into fog; only camouflaged illusion 25 (`is_illusion == false`)
        // is visible with `PlayerView.unit == None`.
        let mut v11 = view_at(
            11,
            vec![
                unit_row(1, UnitKind::Hero, 600),
                enemy_hero(25, enemy_slot, image_pos, 600),
            ],
        );
        v11.players.push(enemy_player(None));
        let shared11 = SharedTeamView::new(&statics, Arc::new(side_record(v11))).unwrap();
        memory.fold_shared_team_view(&shared11).unwrap();

        let h11 = memory
            .hero_by_owner(enemy_slot)
            .expect("identified hero preserved");
        assert_eq!(
            h11.last_id, real_id,
            "camouflaged image 25 must not overwrite identified hero 20"
        );
        assert_eq!(
            h11.last_seen_tick, 10,
            "camouflaged image must not overwrite identified last_seen_tick"
        );
        assert_eq!(
            h11.last_pos, real_pos,
            "camouflaged image must not overwrite identified last_pos"
        );
        assert!(h11.identified);
        assert!(
            !h11.visible,
            "identified hero 20 is in fog even though an ambiguous image is visible"
        );
        assert_eq!(
            h11.visible_count, 1,
            "visible_count still reports the ambiguous visible body"
        );

        // Tick 12: previously identified handle 20 and camouflaged image 25 are both visible while
        // `PlayerView.unit` is `None` -> handle 20 refreshes, image 25 still does not overwrite it.
        let moved_pos = Vec2::from_ints(530, 510);
        let mut v12 = view_at(
            12,
            vec![
                unit_row(1, UnitKind::Hero, 600),
                enemy_hero(20, enemy_slot, moved_pos, 580),
                enemy_hero(25, enemy_slot, Vec2::from_ints(920, 900), 600),
            ],
        );
        v12.players.push(enemy_player(None));
        let shared12 = SharedTeamView::new(&statics, Arc::new(side_record(v12))).unwrap();
        memory.fold_shared_team_view(&shared12).unwrap();

        let h12 = memory
            .hero_by_owner(enemy_slot)
            .expect("still tracking identified hero");
        assert_eq!(h12.last_id, real_id);
        assert_eq!(h12.last_seen_tick, 12);
        assert_eq!(h12.last_pos, moved_pos);
        assert!(h12.identified);
        assert!(h12.visible);
        assert_eq!(h12.visible_count, 2);

        // Tick 25: hero re-enters sight with rotated handle 35 and positive identification.
        let rotated_id = EntityId::new(35, 1);
        let rotated_pos = Vec2::from_ints(700, 800);
        let mut v25 = view_at(
            25,
            vec![
                unit_row(1, UnitKind::Hero, 600),
                enemy_hero(35, enemy_slot, rotated_pos, 540),
            ],
        );
        v25.players.push(enemy_player(Some(rotated_id)));
        let shared25 = SharedTeamView::new(&statics, Arc::new(side_record(v25))).unwrap();
        memory.fold_shared_team_view(&shared25).unwrap();

        let h25 = memory
            .hero_by_owner(enemy_slot)
            .expect("updated to positively identified rotated handle");
        assert_eq!(h25.last_id, rotated_id);
        assert_eq!(h25.last_seen_tick, 25);
        assert_eq!(h25.last_pos, rotated_pos);
        assert!(h25.identified);
        assert!(h25.visible);
        assert_eq!(h25.visible_count, 1);
    }
}
