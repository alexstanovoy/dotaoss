//! Core [`TestServer`] driving [`LocalMatch`] + [`ClientSession`]s strictly over the public wire
//! match/session interface, synchronized causally via events and [`Duration`].

use std::time::Duration;

use bota_client_core::order_legality::Verdict;
use bota_client_core::{AckPolicy, ClientSession, IssuedOrder, MatchStatic, SessionOptions};
use bota_core::NeutralKind;
use bota_proto::{
    AbilityId, Cheat, CreepSide, DemoUnit, DraftedKit, EffectId, EntityId, EventKind, Heard,
    HeroId, Inflictor, Line, MatchStats, Order, OutgoingOrder, PlayerView, RejectReason,
    ReplayRecord, RuneKind, ServerMsg, SlotId, Team, UnitKind, UnitView, Vec2, WorldView,
};
use bota_server::game::{MatchConfig, OrderDelay};
use bota_server::local::LocalMatch;

use crate::actor::{ActorCmd, SeatHandle, UnitHandle};
use crate::diag::format_duration;
use crate::view::{DeliveredEvent, EventLog, HeroSnap, PlayerSnap, TeamView, UnitSnap};
use crate::{
    Checkpoint, EventSeq, duration_to_ticks_ceil, duration_to_ticks_min1, secs, ticks_to_duration,
};

/// Deterministic black-box test server combining [`LocalMatch`], per-seat [`ClientSession`]
/// validation, optional full-map spectator validation, causal event & rejection logs,
/// wire order-legality parity, and optional replay recording.
pub struct TestServer {
    pub(crate) local: LocalMatch,
    pub(crate) sessions: Vec<ClientSession>,
    pub(crate) spectator: Option<ClientSession>,
    pub(crate) seats: Vec<SeatHandle>,
    pub(crate) events: Vec<Vec<DeliveredEvent>>,
    pub(crate) next_event_seq: usize,
    pub(crate) rejections: Vec<Vec<(Duration, RejectReason)>>,
    /// Per `(viewer_seat, target_seat)` historical protocol entity IDs observed during the match.
    pub(crate) known_seat_entities: Vec<Vec<Vec<EntityId>>>,
    pub(crate) match_start: Option<ServerMsg>,
    pub(crate) history: Vec<Vec<WorldView>>,
    pub(crate) recorded_tape: Vec<ReplayRecord>,
}

impl TestServer {
    pub(crate) fn start_internal(
        cfg: &MatchConfig,
        ability_draft: Option<&[DraftedKit]>,
        delays: &[OrderDelay],
        recorded: bool,
        with_spectator: bool,
    ) -> (Self, Vec<SeatHandle>) {
        let statics = MatchStatic::new(&cfg.info()).expect("valid match statics");
        let opts = SessionOptions {
            ack: AckPolicy::Never,
            ..SessionOptions::default()
        };
        let seats: Vec<SeatHandle> = cfg
            .picks
            .iter()
            .enumerate()
            .map(|(i, pick)| SeatHandle {
                seat: u8::try_from(i).expect("seat index fits u8"),
                team: pick.team,
                hero: pick.hero,
            })
            .collect();
        let sessions = cfg
            .picks
            .iter()
            .map(|pick| {
                ClientSession::seat(statics.clone(), pick.slot, Some(pick.hero), opts)
                    .expect("seat client session")
            })
            .collect();
        let spectator = with_spectator.then(|| ClientSession::spectator(statics, opts));

        // Record tape whenever replay parity OR spectator session needs full-map wire records.
        let capture_records = recorded || with_spectator;
        let (local, opening) = match (ability_draft, capture_records) {
            (Some(kits), true) => LocalMatch::new_ability_draft_recorded(cfg, kits, delays),
            (Some(kits), false) => LocalMatch::new_ability_draft(cfg, kits, delays),
            (None, true) => LocalMatch::new_recorded(cfg, delays),
            (None, false) => LocalMatch::new(cfg, delays),
        }
        .expect("bota_testkit: LocalMatch failed to start");

        let match_start = recorded.then(|| {
            opening[0]
                .iter()
                .find(|msg| matches!(msg, ServerMsg::MatchStart { .. }))
                .expect("opening stream starts with MatchStart")
                .clone()
        });
        let n = seats.len();
        let mut server = Self {
            local,
            sessions,
            spectator,
            seats: seats.clone(),
            events: vec![Vec::new(); n],
            next_event_seq: 0,
            rejections: vec![Vec::new(); n],
            known_seat_entities: vec![vec![Vec::new(); n]; n],
            match_start,
            history: vec![Vec::new(); n],
            recorded_tape: Vec::new(),
        };
        let _ = server.ingest_streams(opening);
        (server, seats)
    }

    #[must_use]
    pub fn seat_count(&self) -> usize {
        self.seats.len()
    }

    /// Elapsed simulation [`Duration`] since match start.
    #[must_use]
    pub fn game_time(&self) -> Duration {
        ticks_to_duration(self.current_tick(), self.tick_rate())
    }

    /// Signed Dota match clock in whole seconds relative to the pregame horn (`< 0` before horn,
    /// `0` at horn, `> 0` after horn).
    #[must_use]
    pub fn clock_secs(&self) -> i32 {
        let game_tick = i64::from(self.raw_view(0).game_tick());
        let horn = i64::from(self.sessions[0].statics().metadata().pregame_ticks);
        let rate = i64::from(self.tick_rate().max(1));
        i32::try_from((game_tick - horn).div_euclid(rate)).expect("clock seconds fit i32")
    }

    /// Read-only access to a seat's [`ClientSession`].
    #[must_use]
    pub fn session(&self, seat: SeatHandle) -> &ClientSession {
        &self.sessions[seat.index()]
    }

    /// Read-only access to the full-map spectator [`ClientSession`] (requires `.with_spectator()`).
    #[track_caller]
    #[must_use]
    pub fn spectator(&self) -> &ClientSession {
        self.spectator.as_ref().expect(
            "bota_testkit: spectator session requires `.with_spectator()` on ScenarioBuilder",
        )
    }

    /// Full fogless [`TeamView`] from the validated spectator session (requires `.with_spectator()`).
    #[track_caller]
    #[must_use]
    pub fn full_view(&self) -> TeamView<'_> {
        TeamView::with_rate(
            self.spectator()
                .current()
                .expect("bota_testkit: spectator session has no snapshot"),
            self.tick_rate(),
        )
    }

    /// Read-only slice of every live [`WorldView`] recorded for `seat` (requires `.with_replay_parity()`).
    #[must_use]
    pub fn history(&self, seat: SeatHandle) -> &[WorldView] {
        &self.history[seat.index()]
    }

    /// Captures the current causal timeline position (monotonic event sequence, simulation time,
    /// and replay history boundary).
    #[must_use]
    pub fn checkpoint(&self) -> Checkpoint {
        Checkpoint {
            seq: self.current_seq(),
            time: self.game_time(),
            tick: self.current_tick(),
            history_len: self.history.first().map_or(0, Vec::len),
        }
    }

    /// Clears stored per-seat event logs while preserving the monotonic [`EventSeq`] counter.
    pub fn clear_events(&mut self) {
        for log in &mut self.events {
            log.clear();
        }
    }

    /// Resumes `seat`'s real [`ClientSession`] (as on reconnect) and returns the re-issued orders.
    #[track_caller]
    pub fn resume_seat(&mut self, seat: SeatHandle) -> Vec<OutgoingOrder> {
        self.sessions[seat.index()]
            .resume()
            .expect("bota_testkit: ClientSession::resume failed")
    }

    /// Allocates and tracks one wire [`OutgoingOrder`] through `seat`'s real [`ClientSession`].
    #[track_caller]
    pub fn issue(&mut self, seat: SeatHandle, order: IssuedOrder) -> OutgoingOrder {
        self.sessions[seat.index()]
            .issue(order)
            .expect("bota_testkit: ClientSession::issue failed")
    }

    /// Advances simulation time by `duration`, asserting zero deferred rejections.
    ///
    /// Use for genuine timed mechanics (cooldowns, DoTs, aura lingers, timers); prefer causal
    /// waits (`until_cast`, `until_hit`, `wait_for_effect`, `wait_until`, etc.) for synchronization.
    #[track_caller]
    pub fn advance(&mut self, duration: Duration) {
        let ticks = self.duration_to_ticks_ceil(duration);
        self.step_ticks(ticks);
    }

    /// Advances one simulation step with explicit per-seat orders, asserting zero rejections.
    #[track_caller]
    pub fn step_orders(&mut self, orders: &[&[OutgoingOrder]]) {
        let before_seq = self.current_seq();
        let before_time = self.game_time();
        let rejected = self.step_orders_raw(orders);
        for (seat, reasons) in rejected.iter().enumerate() {
            assert!(
                reasons.is_empty(),
                "{}",
                self.format_diagnostic(
                    &format!("unexpected order rejection for seat {seat}: {reasons:?}"),
                    Some(seat),
                    None,
                    before_seq,
                    before_time,
                )
            );
        }
    }

    /// Advances one simulation step with explicit per-seat orders and returns per-seat rejections.
    #[track_caller]
    pub fn step_orders_raw(&mut self, orders: &[&[OutgoingOrder]]) -> Vec<Vec<RejectReason>> {
        let streams = self
            .local
            .step(orders)
            .expect("bota_testkit: LocalMatch::step failed");
        self.ingest_streams(streams)
    }

    /// Issues a batch of [`IssuedOrder`]s for `seat` in a single frame and asserts all are accepted.
    #[track_caller]
    pub fn step_issued(&mut self, seat: SeatHandle, orders: &[IssuedOrder]) {
        let idx = seat.index();
        let outgoing: Vec<OutgoingOrder> = orders
            .iter()
            .map(|&order| self.issue(seat, order))
            .collect();
        let mut batches: Vec<&[OutgoingOrder]> = vec![&[]; self.seat_count()];
        batches[idx] = &outgoing;
        self.step_orders(&batches);
    }

    /// Issues `(seat, order)` pairs through each seat's real [`ClientSession`] simultaneously in
    /// one simulation frame, preserving order within each seat, and asserts zero rejections.
    #[track_caller]
    pub fn step_seat_orders(&mut self, orders: &[(SeatHandle, IssuedOrder)]) {
        let before_seq = self.current_seq();
        let before_time = self.game_time();
        let rejected = self.step_seat_orders_raw(orders);
        for (seat, reasons) in rejected.iter().enumerate() {
            assert!(
                reasons.is_empty(),
                "{}",
                self.format_diagnostic(
                    &format!("unexpected order rejection for seat {seat}: {reasons:?}"),
                    Some(seat),
                    None,
                    before_seq,
                    before_time,
                )
            );
        }
    }

    /// Like [`Self::step_seat_orders`], returning per-seat rejections instead of panicking.
    #[track_caller]
    pub fn step_seat_orders_raw(
        &mut self,
        orders: &[(SeatHandle, IssuedOrder)],
    ) -> Vec<Vec<RejectReason>> {
        let mut per_seat: Vec<Vec<OutgoingOrder>> = vec![Vec::new(); self.seat_count()];
        for &(seat, order) in orders {
            let outgoing = self.issue(seat, order);
            per_seat[seat.index()].push(outgoing);
        }
        let slices: Vec<&[OutgoingOrder]> = per_seat.iter().map(Vec::as_slice).collect();
        self.step_orders_raw(&slices)
    }

    // --- Causal Waits ---

    /// Advances simulation time up to `timeout` until `pred(self)` holds; returns whether it held.
    pub fn wait_until_opt(
        &mut self,
        timeout: Duration,
        pred: impl Fn(&TestServer) -> bool,
    ) -> bool {
        let max_steps = self.duration_to_ticks_ceil(timeout);
        for step in 0..=max_steps {
            if pred(self) {
                return true;
            }
            if step < max_steps {
                self.step_ticks(1);
            }
        }
        false
    }

    /// Advances simulation time up to `timeout` until `pred(self)` holds; panics with a rich
    /// diagnostic dump on timeout.
    #[track_caller]
    pub fn wait_until(
        &mut self,
        timeout: Duration,
        description: &str,
        pred: impl Fn(&TestServer) -> bool,
    ) {
        let start_seq = self.current_seq();
        let start_time = self.game_time();
        if !self.wait_until_opt(timeout, pred) {
            panic!(
                "{}",
                self.format_diagnostic(
                    &format!(
                        "timed out after {} waiting for: {description}",
                        format_duration(timeout)
                    ),
                    None,
                    None,
                    start_seq,
                    start_time,
                )
            );
        }
    }

    /// Waits up to `timeout` for `seat`'s hero to hold `effect`.
    #[track_caller]
    pub fn wait_for_effect(&mut self, seat: SeatHandle, effect: EffectId, timeout: Duration) {
        self.wait_until(
            timeout,
            &format!(
                "seat {} ({:?}) gains effect {effect:?}",
                seat.seat, seat.hero
            ),
            |s| s.try_view(seat).is_some_and(|u| u.has_effect(effect)),
        );
    }

    /// Waits up to `timeout` for `seat`'s hero to no longer hold `effect`.
    #[track_caller]
    pub fn wait_for_effect_end(&mut self, seat: SeatHandle, effect: EffectId, timeout: Duration) {
        self.wait_until(
            timeout,
            &format!(
                "seat {} ({:?}) loses effect {effect:?}",
                seat.seat, seat.hero
            ),
            |s| s.try_view(seat).is_none_or(|u| !u.has_effect(effect)),
        );
    }

    /// Waits up to `timeout` for `seat`'s hero to have status flag `flag` set.
    #[track_caller]
    pub fn wait_for_status(&mut self, seat: SeatHandle, flag: u32, timeout: Duration) {
        self.wait_until(
            timeout,
            &format!(
                "seat {} ({:?}) gains status 0x{flag:x}",
                seat.seat, seat.hero
            ),
            |s| s.try_view(seat).is_some_and(|u| u.has_status(flag)),
        );
    }

    /// Waits up to `timeout` for `seat`'s hero to no longer have status flag `flag` set.
    #[track_caller]
    pub fn wait_for_status_end(&mut self, seat: SeatHandle, flag: u32, timeout: Duration) {
        self.wait_until(
            timeout,
            &format!(
                "seat {} ({:?}) loses status 0x{flag:x}",
                seat.seat, seat.hero
            ),
            |s| s.try_view(seat).is_none_or(|u| !u.has_status(flag)),
        );
    }

    /// Waits up to `timeout` for `seat`'s hero to die.
    #[track_caller]
    pub fn wait_for_death(&mut self, seat: SeatHandle, timeout: Duration) {
        let mark = self.checkpoint();
        self.wait_until(
            timeout,
            &format!("seat {} ({:?}) dies", seat.seat, seat.hero),
            |s| {
                !s.is_alive(seat)
                    || (!s.known_entities_of_seat(seat.index(), seat).is_empty()
                        && s.events_for(seat).since(mark).deaths().of_seat(seat).any())
            },
        );
    }

    /// Waits up to `timeout` for `seat`'s hero to stand alive on the map.
    #[track_caller]
    pub fn wait_for_respawn(&mut self, seat: SeatHandle, timeout: Duration) {
        self.wait_until(
            timeout,
            &format!("seat {} ({:?}) respawns", seat.seat, seat.hero),
            |s| s.is_alive(seat),
        );
    }

    /// Waits up to `timeout` for `viewer` to observe any new damage event on `victim`.
    #[track_caller]
    pub fn wait_for_damage_on(
        &mut self,
        viewer: SeatHandle,
        victim: SeatHandle,
        timeout: Duration,
    ) {
        let mark = self.checkpoint();
        self.wait_until(
            timeout,
            &format!(
                "seat {} observes damage on seat {} ({:?})",
                viewer.seat, victim.seat, victim.hero
            ),
            |s| {
                !s.known_entities_of_seat(viewer.index(), victim).is_empty()
                    && s.events_for(viewer).since(mark).damaged(victim).any()
            },
        );
    }

    /// Waits up to `timeout` for the signed Dota match clock (`clock_secs()`) to reach `target_secs`.
    #[track_caller]
    pub fn wait_for_game_clock(&mut self, target_secs: i32, timeout: Duration) {
        self.wait_until(
            timeout,
            &format!("game clock reaches {target_secs}s"),
            |s| s.clock_secs() >= target_secs,
        );
    }

    // --- Match-Global Cheats ---

    /// Sends a match-global [`Cheat`] via seat 0.
    #[track_caller]
    pub fn world_cheat(&mut self, cheat: Cheat) {
        self.cheat_raw(0, None, cheat);
    }

    /// Advances game clock past pregame horn (`Cheat::StartGame`).
    #[track_caller]
    pub fn start_game(&mut self) {
        self.world_cheat(Cheat::StartGame);
    }

    /// Advances game clock to `seconds` post-horn (`Cheat::SetGameTime`).
    #[track_caller]
    pub fn set_game_time(&mut self, seconds: u32) {
        self.world_cheat(Cheat::SetGameTime { seconds });
    }

    /// Switches global day/night state (`Cheat::TimeOfDay`).
    #[track_caller]
    pub fn time_of_day(&mut self, night: bool) {
        self.world_cheat(Cheat::TimeOfDay { night });
    }

    /// Toggles shared Radiant+Dire vision (`Cheat::AllVision`).
    #[track_caller]
    pub fn all_vision(&mut self, on: bool) {
        self.world_cheat(Cheat::AllVision { on });
    }

    /// Triggers jungle neutral camp spawning (`Cheat::SpawnNeutrals`).
    #[track_caller]
    pub fn spawn_neutrals(&mut self) {
        self.world_cheat(Cheat::SpawnNeutrals);
    }

    /// Spawns a wave on every lane for both sides (`Cheat::SpawnCreeps`).
    #[track_caller]
    pub fn spawn_creeps(&mut self) {
        self.world_cheat(Cheat::SpawnCreeps);
    }

    /// Spawns a wave of creeps relative to `seat`'s team (`enemy = false` for allied, `true` for
    /// opposing) at `at`.
    #[track_caller]
    pub fn create_creeps(&mut self, seat: SeatHandle, enemy: bool, at: Vec2) {
        self.cheat_raw(seat.index(), None, Cheat::CreateCreeps { enemy, at });
    }

    /// Kills creeps on `which` side (`Cheat::KillCreeps`).
    #[track_caller]
    pub fn kill_creeps(&mut self, which: CreepSide) {
        self.world_cheat(Cheat::KillCreeps { which });
    }

    /// Spawns a rune of `kind` at `at` (`Cheat::SpawnRune`).
    #[track_caller]
    pub fn spawn_rune(&mut self, kind: RuneKind, at: Vec2) {
        self.world_cheat(Cheat::SpawnRune { kind, at });
    }

    /// Toggles global WTF mode (`Cheat::Wtf`).
    #[track_caller]
    pub fn wtf(&mut self, on: bool) {
        self.world_cheat(Cheat::Wtf { on });
    }

    /// Levels all cheat-created bot heroes by `count` (`Cheat::LevelBots`).
    #[track_caller]
    pub fn level_bots(&mut self, count: u8) {
        self.world_cheat(Cheat::LevelBots { count });
    }

    /// Toggles Hero Demo mid tier-one towers (`Cheat::DemoTowers`).
    #[track_caller]
    pub fn demo_towers(&mut self, on: bool) {
        self.world_cheat(Cheat::DemoTowers { on });
    }

    /// Toggles Hero Demo creep waves (`Cheat::DemoCreeps`).
    #[track_caller]
    pub fn demo_creeps(&mut self, on: bool) {
        self.world_cheat(Cheat::DemoCreeps { on });
    }

    // --- Actor & View Accessors ---

    pub fn hero(&mut self, seat: SeatHandle) -> ActorCmd<'_> {
        ActorCmd::for_seat(self, seat)
    }

    pub fn unit(&mut self, unit: UnitHandle) -> ActorCmd<'_> {
        ActorCmd::for_unit(self, unit)
    }

    #[must_use]
    pub fn try_view(&self, seat: SeatHandle) -> Option<HeroSnap<'_>> {
        let world = self.raw_view(seat.index());
        let unit = self.own_hero_view(seat.index())?;
        Some(HeroSnap::new(unit, world, seat))
    }

    #[must_use]
    pub fn is_alive(&self, seat: SeatHandle) -> bool {
        self.own_hero_view(seat.index()).is_some()
    }

    /// Returns `target`'s protocol [`EntityId`] inside `viewer`'s current [`WorldView`], if visible.
    #[must_use]
    pub fn entity_of(&self, viewer: SeatHandle, target: SeatHandle) -> Option<EntityId> {
        self.try_resolve_seat_entity(viewer.index(), target)
    }

    /// Returns a [`UnitHandle`] for `seat`'s live courier, if standing and visible.
    #[must_use]
    pub fn courier(&self, seat: SeatHandle) -> Option<UnitHandle> {
        let id = self.sessions[seat.index()].own_courier()?.id;
        Some(UnitHandle {
            controller: seat,
            id,
            spectator_view: false,
        })
    }

    /// Wraps a visible protocol [`EntityId`] from `controller`'s current view into a [`UnitHandle`].
    #[track_caller]
    #[must_use]
    pub fn unit_handle(&self, controller: SeatHandle, id: EntityId) -> UnitHandle {
        assert!(
            self.raw_view(controller.index()).unit(id).is_some(),
            "bota_testkit: entity {id:?} not visible to seat {} at t={}",
            controller.seat,
            format_duration(self.game_time())
        );
        UnitHandle {
            controller,
            id,
            spectator_view: false,
        }
    }

    /// Finds the first unit matching `pred` in `controller`'s current view.
    #[must_use]
    pub fn try_controlled_unit(
        &self,
        controller: SeatHandle,
        pred: impl Fn(&UnitView) -> bool,
    ) -> Option<UnitHandle> {
        let id = self
            .raw_view(controller.index())
            .units
            .iter()
            .find(|u| pred(u))
            .map(|u| u.id)?;
        Some(UnitHandle {
            controller,
            id,
            spectator_view: false,
        })
    }

    /// Finds a unit matching `pred` in `controller`'s current view, panicking with diagnostics if absent.
    #[track_caller]
    #[must_use]
    pub fn controlled_unit(
        &self,
        controller: SeatHandle,
        pred: impl Fn(&UnitView) -> bool,
    ) -> UnitHandle {
        self.try_controlled_unit(controller, pred)
            .unwrap_or_else(|| {
                panic!(
                    "bota_testkit: no unit matched predicate for seat {} at t={}",
                    controller.seat,
                    format_duration(self.game_time())
                )
            })
    }

    /// Finds every unit matching `pred` in `controller`'s current view.
    #[must_use]
    pub fn controlled_units(
        &self,
        controller: SeatHandle,
        pred: impl Fn(&UnitView) -> bool,
    ) -> Vec<UnitHandle> {
        self.raw_view(controller.index())
            .units
            .iter()
            .filter(|u| pred(u))
            .map(|u| UnitHandle {
                controller,
                id: u.id,
                spectator_view: false,
            })
            .collect()
    }

    /// Finds the controlled unit owned by `controller` that carries `ability`.
    #[track_caller]
    #[must_use]
    pub fn controlled_with_ability(
        &self,
        controller: SeatHandle,
        ability: AbilityId,
    ) -> UnitHandle {
        let owner = SlotId(controller.seat);
        self.controlled_unit(controller, |u| {
            u.owner == Some(owner) && u.abilities.iter().any(|row| row.id == ability)
        })
    }

    #[track_caller]
    #[must_use]
    pub fn view(&self, seat: SeatHandle) -> HeroSnap<'_> {
        self.try_view(seat).unwrap_or_else(|| {
            panic!(
                "bota_testkit: seat {} ({:?}) has no standing hero at t={}",
                seat.seat,
                seat.hero,
                format_duration(self.game_time())
            )
        })
    }

    #[must_use]
    pub fn try_unit_view(&self, unit: UnitHandle) -> Option<UnitSnap<'_>> {
        self.try_unit_view_for(unit.controller, unit)
    }

    #[must_use]
    pub fn try_unit_view_for(&self, viewer: SeatHandle, unit: UnitHandle) -> Option<UnitSnap<'_>> {
        let idx = viewer.index();
        let id = self.try_resolve_unit_entity(idx, unit)?;
        self.raw_view(idx).unit(id).map(UnitSnap::new)
    }

    #[track_caller]
    #[must_use]
    pub fn unit_view(&self, unit: UnitHandle) -> UnitSnap<'_> {
        let viewer = unit.controller.index();
        let id = self.resolve_unit_entity(viewer, unit);
        let view = self.raw_view(viewer).unit(id).unwrap_or_else(|| {
            panic!(
                "bota_testkit: unit {id:?} not visible to seat {viewer} at t={}",
                format_duration(self.game_time())
            )
        });
        UnitSnap::new(view)
    }

    #[must_use]
    pub fn view_of(&self, seat: SeatHandle) -> TeamView<'_> {
        TeamView::with_rate(self.raw_view(seat.index()), self.tick_rate())
    }

    #[track_caller]
    #[must_use]
    pub fn player(&self, seat: SeatHandle) -> PlayerSnap<'_> {
        let view = self.raw_view(seat.index());
        PlayerSnap::new(
            self.own_player_view(seat.index()).expect("own PlayerView"),
            view.tick,
            self.tick_rate(),
        )
    }

    #[must_use]
    pub fn events_for(&self, seat: SeatHandle) -> EventLog<'_> {
        EventLog::new(self, seat)
    }

    // --- Neutral, Created-Hero & Tree Staging ---

    /// Spawns real `Team::Neutral` jungle camps via `Cheat::SpawnNeutrals` (retrying up to 8 draws
    /// with `Cheat::KillCreeps { which: CreepSide::Neutral }` if needed) and locates a neutral
    /// creep of `kind` strictly through protocol `WorldView`s (`controller`'s view under
    /// `all_vision` or the spectator view under `.with_spectator()`).
    ///
    /// Returns `(UnitHandle, pos)`. When fog of war is active (`.with_spectator()` without
    /// `all_vision`), move a hero near `pos` before issuing orders targeting the neutral so it
    /// enters team vision.
    #[track_caller]
    pub fn spawn_camp_neutral(
        &mut self,
        controller: SeatHandle,
        kind: NeutralKind,
    ) -> (UnitHandle, Vec2) {
        let target_id = kind.id();
        let idx = controller.index();
        for _ in 0..8 {
            self.spawn_neutrals();
            if let Some(u) = self
                .raw_view(idx)
                .units
                .iter()
                .find(|u| u.neutral_creep == Some(target_id))
            {
                return (
                    UnitHandle {
                        controller,
                        id: u.id,
                        spectator_view: false,
                    },
                    u.pos,
                );
            }
            if let Some(spec) = &self.spectator
                && let Some(view) = spec.current()
                && let Some(u) = view
                    .units
                    .iter()
                    .find(|u| u.neutral_creep == Some(target_id))
            {
                return (
                    UnitHandle {
                        controller,
                        id: u.id,
                        spectator_view: true,
                    },
                    u.pos,
                );
            }
            self.kill_creeps(CreepSide::Neutral);
        }
        panic!(
            "bota_testkit: no visible neutral camp spawned {kind:?} within 8 draws at t={} \
             (enable `.all_vision(true)` or `.with_spectator()`)",
            format_duration(self.game_time())
        );
    }

    /// Spawns a neutral creep of `kind` via `Cheat::DemoSpawnUnit` and teleports it to `at`.
    ///
    /// **Important (`Team::Demo` semantics):** `Cheat::DemoSpawnUnit` spawns the unit on
    /// [`Team::Demo`] (hostile to Radiant and Dire), marks it shared-controllable in cheat
    /// matches, and strips neutral camp leash AI. Use [`Self::spawn_camp_neutral`] when real
    /// `Team::Neutral` camp semantics are under test.
    #[track_caller]
    pub fn spawn_demo_neutral_at(
        &mut self,
        controller: SeatHandle,
        kind: NeutralKind,
        at: Vec2,
    ) -> UnitHandle {
        let id = kind.id();
        let idx = controller.index();
        let before: Vec<EntityId> = self
            .raw_view(idx)
            .units
            .iter()
            .filter(|u| u.neutral_creep == Some(id))
            .map(|u| u.id)
            .collect();
        self.cheat_raw(
            idx,
            None,
            Cheat::DemoSpawnUnit {
                unit: DemoUnit::Neutral { id },
            },
        );
        let spawned = self
            .raw_view(idx)
            .units
            .iter()
            .find(|u| u.neutral_creep == Some(id) && !before.contains(&u.id))
            .unwrap_or_else(|| {
                panic!(
                    "bota_testkit: spawned demo neutral {kind:?} not visible to seat {idx} at t={}",
                    format_duration(self.game_time())
                )
            })
            .id;
        let unit = UnitHandle {
            controller,
            id: spawned,
            spectator_view: false,
        };
        self.unit(unit).at(at);
        unit
    }

    /// Creates a cheat-controlled hero via [`Cheat::CreateHero`] and returns its [`UnitHandle`]
    /// from `controller`'s protocol view.
    #[track_caller]
    pub fn spawn_created_hero(
        &mut self,
        controller: SeatHandle,
        hero: HeroId,
        enemy: bool,
        at: Vec2,
    ) -> UnitHandle {
        let idx = controller.index();
        let before: Vec<EntityId> = self
            .raw_view(idx)
            .units
            .iter()
            .filter(|u| u.hero == Some(hero))
            .map(|u| u.id)
            .collect();
        self.cheat_raw(idx, None, Cheat::CreateHero { hero, enemy, at });
        let spawned = self
            .raw_view(idx)
            .units
            .iter()
            .find(|u| u.hero == Some(hero) && !before.contains(&u.id))
            .unwrap_or_else(|| {
                panic!(
                    "bota_testkit: created hero {hero:?} not visible to seat {idx} at t={}",
                    format_duration(self.game_time())
                )
            })
            .id;
        UnitHandle {
            controller,
            id: spawned,
            spectator_view: false,
        }
    }

    /// Plants an Iron Branch tree at `at` strictly through wire orders (teleports `seat` nearby,
    /// plants with `ItemId::IRON_BRANCH`, waits for the tree to appear, and restores `seat`'s pos).
    #[track_caller]
    pub fn plant_tree(&mut self, seat: SeatHandle, at: Vec2) {
        let saved = self.view(seat).pos;
        let before = self.view_of(seat).planted_trees.len();
        self.hero(seat)
            .at(at + Vec2::from_ints(-85, 0))
            .item(bota_proto::ItemId::IRON_BRANCH)
            .use_item_on(bota_proto::ItemId::IRON_BRANCH, at);
        self.wait_until(secs(1.0), "Iron Branch plants tree", |s| {
            s.view_of(seat).planted_trees.len() > before
        });
        self.hero(seat).at(saved);
    }

    // --- Wire Order-Legality Parity ---

    /// Authoritative wire admission check for `seat`'s order named in `seat`'s protocol handles,
    /// executed through a cloned [`ClientSession::issue`] + [`LocalMatch::step`] probe and
    /// inspecting [`ServerMsg::OrderRejected`] (zero simulation state mutation).
    #[track_caller]
    pub fn server_admission(
        &self,
        seat: SeatHandle,
        unit: Option<EntityId>,
        order: Order,
        queue: bool,
    ) -> Result<(), RejectReason> {
        let idx = seat.index();
        let mut probe_session = self.sessions[idx].clone();
        let outgoing = probe_session
            .issue(IssuedOrder { unit, order, queue })
            .expect("bota_testkit: ClientSession::issue failed during parity probe");
        let seq = outgoing.seq;
        let single = [outgoing];
        let mut batches: Vec<&[OutgoingOrder]> = vec![&[]; self.seat_count()];
        batches[idx] = &single;
        let mut probe_local = self.local.clone();
        let streams = probe_local
            .step(&batches)
            .expect("bota_testkit: LocalMatch::step failed during parity probe");
        match streams[idx].iter().find_map(|msg| match *msg {
            ServerMsg::OrderRejected { seq: got, reason } if got == seq => Some(reason),
            _ => None,
        }) {
            Some(reason) => Err(reason),
            None => Ok(()),
        }
    }

    /// Evaluates client [`ClientSession::order_context`] (including neutral crafting state) against
    /// real wire admission. Returns `(Ok(verdict) | Err(contradiction), wire_result)`.
    #[track_caller]
    pub fn order_parity(
        &self,
        seat: SeatHandle,
        unit: Option<EntityId>,
        order: Order,
        queue: bool,
    ) -> (Result<Verdict, String>, Result<(), RejectReason>) {
        let idx = seat.index();
        let ctx = self.sessions[idx]
            .order_context()
            .expect("bota_testkit: seat ClientSession has no OrderContext");
        let verdict = ctx.check(unit, order, queue);
        let admitted = self.server_admission(seat, unit, order, queue);
        let contradiction = match verdict {
            Verdict::Legal if admitted.is_err() => Some("Verdict::Legal but wire rejected"),
            Verdict::Illegal(_) if admitted.is_ok() => Some("Verdict::Illegal but wire accepted"),
            _ => None,
        };
        let checked = contradiction.map_or(Ok(verdict), |said| {
            Err(format!(
                "seat {idx} unit {unit:?} order {order:?} queue={queue}: client {verdict:?}, {said}: {admitted:?}"
            ))
        });
        (checked, admitted)
    }

    /// Asserts client [`ClientSession::order_context`] does not contradict wire admission
    /// (`queue = false`) and returns [`Verdict`].
    #[track_caller]
    pub fn assert_order_parity(
        &self,
        seat: SeatHandle,
        unit: Option<EntityId>,
        order: Order,
    ) -> Verdict {
        self.assert_order_parity_queued(seat, unit, order, false)
    }

    /// Asserts client [`ClientSession::order_context`] does not contradict wire admission
    /// (with explicit `queue` flag) and returns [`Verdict`].
    #[track_caller]
    pub fn assert_order_parity_queued(
        &self,
        seat: SeatHandle,
        unit: Option<EntityId>,
        order: Order,
        queue: bool,
    ) -> Verdict {
        self.order_parity(seat, unit, order, queue)
            .0
            .unwrap_or_else(|contradiction| panic!("{contradiction}"))
    }

    /// Asserts exact parity between client [`ClientSession::order_context`] and wire admission:
    /// never `Unknown`, and `Illegal(reason)` matches the exact wire [`RejectReason`].
    #[track_caller]
    pub fn assert_exact_parity(
        &self,
        seat: SeatHandle,
        unit: Option<EntityId>,
        order: Order,
        queue: bool,
    ) -> Verdict {
        let (checked, admitted) = self.order_parity(seat, unit, order, queue);
        let verdict = checked.unwrap_or_else(|contradiction| panic!("{contradiction}"));
        assert_eq!(
            verdict,
            Verdict::from(admitted),
            "seat {} unit {unit:?} order {order:?} queue={queue}: client {verdict:?}, wire {admitted:?}",
            seat.seat
        );
        verdict
    }

    // --- crate-internal plumbing (never exposed in public API) ---

    pub(crate) fn tick_rate(&self) -> u16 {
        self.sessions[0].statics().metadata().tick_rate.max(1)
    }

    pub(crate) fn current_tick(&self) -> u32 {
        self.raw_view(0).tick
    }

    pub(crate) fn current_seq(&self) -> EventSeq {
        EventSeq(self.next_event_seq)
    }

    pub(crate) fn duration_to_ticks_ceil(&self, duration: Duration) -> u32 {
        duration_to_ticks_ceil(duration, self.tick_rate())
    }

    #[track_caller]
    pub(crate) fn duration_to_ticks_min1(&self, duration: Duration) -> u32 {
        duration_to_ticks_min1(duration, self.tick_rate())
    }

    #[track_caller]
    pub(crate) fn step_ticks(&mut self, ticks: u32) {
        let empty: Vec<&[OutgoingOrder]> = vec![&[]; self.seat_count()];
        for _ in 0..ticks {
            self.step_orders(&empty);
        }
    }

    pub(crate) fn team_of_seat(&self, seat: usize) -> Team {
        self.seats[seat].team
    }

    pub(crate) fn hero_id_of_seat(&self, seat: usize) -> HeroId {
        self.seats[seat].hero
    }

    pub(crate) fn first_seat_on(&self, team: Team) -> Option<usize> {
        self.seats.iter().position(|s| s.team == team)
    }

    pub(crate) fn raw_view(&self, seat: usize) -> &WorldView {
        self.sessions[seat]
            .current()
            .expect("bota_testkit: seat session has no snapshot")
    }

    pub(crate) fn own_player_view(&self, seat: usize) -> Option<&PlayerView> {
        self.sessions[seat].own_player()
    }

    pub(crate) fn own_hero_view(&self, seat: usize) -> Option<&UnitView> {
        self.sessions[seat].own_hero()
    }

    pub(crate) fn known_entities_of_seat(&self, viewer: usize, target: SeatHandle) -> &[EntityId] {
        &self.known_seat_entities[viewer][target.index()]
    }

    pub(crate) fn try_resolve_seat_entity(
        &self,
        viewer: usize,
        target: SeatHandle,
    ) -> Option<EntityId> {
        let view = self.raw_view(viewer);
        let id = view.player(SlotId(target.seat))?.unit?;
        view.unit(id).map(|u| u.id)
    }

    #[track_caller]
    pub(crate) fn resolve_seat_entity(&self, viewer: usize, target: SeatHandle) -> EntityId {
        self.try_resolve_seat_entity(viewer, target)
            .unwrap_or_else(|| {
                let alive = self.is_alive(target);
                let msg = if alive {
                    format!(
                        "seat {viewer} cannot see seat {} ({:?}) in fog of war or disguise",
                        target.seat, target.hero
                    )
                } else {
                    format!(
                        "seat {} ({:?}) has no standing hero",
                        target.seat, target.hero
                    )
                };
                panic!(
                    "{}",
                    self.format_diagnostic(
                        &msg,
                        Some(viewer),
                        None,
                        self.current_seq(),
                        self.game_time(),
                    )
                )
            })
    }

    pub(crate) fn try_resolve_unit_entity(
        &self,
        viewer: usize,
        unit: UnitHandle,
    ) -> Option<EntityId> {
        if !unit.spectator_view && self.seats[viewer].team == unit.controller.team {
            return self.raw_view(viewer).unit(unit.id).map(|u| u.id);
        }
        let src = if unit.spectator_view {
            self.spectator.as_ref()?.current()?.unit(unit.id)?
        } else {
            self.raw_view(unit.controller.index()).unit(unit.id)?
        };
        let viewer_view = self.raw_view(viewer);
        if src.kind == UnitKind::Hero
            && !src.is_illusion
            && let Some(owner) = src.owner
            && let Some(id) = viewer_view.player(owner).and_then(|p| p.unit)
            && viewer_view.unit(id).is_some_and(|u| u.pos == src.pos)
        {
            return Some(id);
        }
        // Strict match across protocol-visible unit identity fields first, then relaxed fallback.
        viewer_view
            .units
            .iter()
            .find(|u| {
                u.pos == src.pos
                    && u.kind == src.kind
                    && u.team == src.team
                    && u.neutral_creep == src.neutral_creep
                    && u.hero == src.hero
                    && u.is_illusion == src.is_illusion
                    && u.max_hp == src.max_hp
                    && u.hp == src.hp
                    && u.facing == src.facing
                    && u.level == src.level
                    && u.summoned_by == src.summoned_by
            })
            .or_else(|| {
                viewer_view.units.iter().find(|u| {
                    u.pos == src.pos
                        && u.kind == src.kind
                        && u.team == src.team
                        && u.neutral_creep == src.neutral_creep
                        && u.max_hp == src.max_hp
                        && u.hp == src.hp
                })
            })
            .map(|u| u.id)
    }

    #[track_caller]
    pub(crate) fn resolve_unit_entity(&self, viewer: usize, unit: UnitHandle) -> EntityId {
        self.try_resolve_unit_entity(viewer, unit)
            .unwrap_or_else(|| {
                panic!(
                    "{}",
                    self.format_diagnostic(
                        &format!(
                            "seat {viewer} cannot see unit {:?} (controller seat {}) in fog of war",
                            unit.id, unit.controller.seat
                        ),
                        Some(viewer),
                        None,
                        self.current_seq(),
                        self.game_time(),
                    )
                )
            })
    }

    pub(crate) fn issue_raw(
        &mut self,
        seat: usize,
        unit: Option<EntityId>,
        order: Order,
        queue: bool,
    ) -> Vec<RejectReason> {
        let outgoing = self.sessions[seat]
            .issue(IssuedOrder { unit, order, queue })
            .expect("bota_testkit: ClientSession::issue failed");
        let single = [outgoing];
        let mut batches: Vec<&[OutgoingOrder]> = vec![&[]; self.seat_count()];
        batches[seat] = &single;
        self.step_orders_raw(&batches).swap_remove(seat)
    }

    #[track_caller]
    pub(crate) fn order_raw(
        &mut self,
        seat: usize,
        unit: Option<EntityId>,
        order: Order,
        queue: bool,
    ) {
        let before_seq = self.current_seq();
        let before_time = self.game_time();
        let rejected = self.issue_raw(seat, unit, order, queue);
        assert!(
            rejected.is_empty(),
            "{}",
            self.format_diagnostic(
                &format!("order {order:?} (queue={queue}) for seat {seat} rejected: {rejected:?}"),
                Some(seat),
                unit,
                before_seq,
                before_time,
            )
        );
    }

    #[track_caller]
    pub(crate) fn cheat_raw(&mut self, seat: usize, unit: Option<EntityId>, cheat: Cheat) {
        self.order_raw(seat, unit, Order::Cheat { cheat }, false);
    }

    pub(crate) fn ingest_streams(
        &mut self,
        streams: Vec<Vec<ServerMsg>>,
    ) -> Vec<Vec<RejectReason>> {
        let mut rejected = vec![Vec::new(); self.seat_count()];
        let record_history = self.match_start.is_some();
        let rate = self.tick_rate();
        for (seat, stream) in streams.into_iter().enumerate() {
            for msg in stream {
                if matches!(msg, ServerMsg::MatchStart { .. }) {
                    continue;
                }
                match &msg {
                    ServerMsg::Snapshot { view } if record_history => {
                        self.history[seat].push(view.clone());
                    }
                    ServerMsg::Events { tick, events } => {
                        let time = ticks_to_duration(*tick, rate);
                        for ev in events {
                            let seq = EventSeq(self.next_event_seq);
                            self.next_event_seq += 1;
                            self.events[seat].push(DeliveredEvent {
                                seq,
                                time,
                                kind: ev.clone(),
                            });
                        }
                    }
                    ServerMsg::OrderRejected { reason, .. } => {
                        let time = self.sessions[seat]
                            .current()
                            .map_or(Duration::ZERO, |v| ticks_to_duration(v.tick, rate));
                        self.rejections[seat].push((time, *reason));
                        rejected[seat].push(*reason);
                    }
                    _ => {}
                }
                self.sessions[seat]
                    .ingest(msg, &mut ())
                    .unwrap_or_else(|e| {
                        panic!("bota_testkit: ClientSession[{seat}] rejected stream: {e}")
                    });
            }
        }
        if record_history || self.spectator.is_some() {
            let records = self.local.take_records();
            if let Some(spectator) = &mut self.spectator {
                for record in &records {
                    if let ReplayRecord::Msg(msg) = record {
                        spectator.ingest(msg.clone(), &mut ()).unwrap_or_else(|e| {
                            panic!(
                                "bota_testkit: spectator ClientSession rejected recorded msg: {e}"
                            )
                        });
                    }
                }
            }
            if record_history {
                self.recorded_tape.extend(records);
            }
        }
        // Record every seat protocol entity ID observed in each viewer's WorldView so EventLog
        // queries survive hero deaths and handle remaps strictly from protocol state.
        let seat_count = self.seats.len();
        for viewer in 0..seat_count {
            let view = self.raw_view(viewer);
            let observed: Vec<(usize, EntityId)> = (0..seat_count)
                .filter_map(|target_idx| {
                    let slot = SlotId(self.seats[target_idx].seat);
                    let id = view.player(slot)?.unit?;
                    Some((target_idx, id))
                })
                .collect();
            for (target_idx, id) in observed {
                let known = &mut self.known_seat_entities[viewer][target_idx];
                if !known.contains(&id) {
                    known.push(id);
                }
            }
        }
        rejected
    }

    /// Converts a wire tick count (`cooldown_left`, `ticks_total`, `ticks_left`) into a
    /// [`Duration`] using this match's negotiated tick rate.
    #[must_use]
    pub fn ticks_to_dur(&self, ticks: u32) -> Duration {
        ticks_to_duration(ticks, self.tick_rate())
    }

    /// Clones the opening `ServerMsg::MatchStart` (requires `.with_replay_parity()`).
    #[track_caller]
    #[must_use]
    pub fn match_start_msg(&self) -> ServerMsg {
        self.match_start.clone().expect(
            "bota_testkit: match_start_msg requires `.with_replay_parity()` on ScenarioBuilder",
        )
    }

    /// Returns the wire `MatchOver` `(winner, stats)` from the recorded tape (requires
    /// `.with_replay_parity()`).
    #[must_use]
    pub fn match_over(&self) -> Option<(Team, &MatchStats)> {
        self.recorded_tape.iter().rev().find_map(|rec| match rec {
            ReplayRecord::Msg(ServerMsg::MatchOver { winner, stats }) => Some((*winner, stats)),
            _ => None,
        })
    }

    /// Whether any seat session has received a terminal match-end message (`MatchOver`/`MatchAborted`).
    #[must_use]
    pub fn is_match_over(&self) -> bool {
        self.sessions.iter().any(|s| s.ended().is_some())
    }

    /// Advances simulation time up to `timeout` until the match ends and returns `(winner, stats)`
    /// (requires `.with_replay_parity()`).
    #[track_caller]
    pub fn wait_for_match_over(&mut self, timeout: Duration) -> (Team, MatchStats) {
        self.wait_until(timeout, "match ends with MatchOver", Self::is_match_over);
        let (winner, stats) = self.match_over().expect(
            "bota_testkit: wait_for_match_over requires `.with_replay_parity()` on ScenarioBuilder",
        );
        (winner, stats.clone())
    }

    /// Read-only access to the raw recorded wire [`ReplayRecord`] tape (requires
    /// `.with_replay_parity()`).
    #[must_use]
    pub fn recorded_tape(&self) -> &[ReplayRecord] {
        &self.recorded_tape
    }

    /// Sends one team/all chat or ping [`Line`] from `seat` through the real wire stream and
    /// returns every [`Heard`] line delivered to `seat` on that step.
    #[track_caller]
    pub fn send_line(&mut self, seat: SeatHandle, line: Line) -> Vec<Heard> {
        let seat_count = self.seat_count();
        let empty_orders: Vec<&[OutgoingOrder]> = vec![&[]; seat_count];
        let single = [line];
        let mut lines: Vec<&[Line]> = vec![&[]; seat_count];
        lines[seat.index()] = &single;
        let step = self
            .local
            .step_with_lines(&empty_orders, &lines)
            .expect("bota_testkit: step_with_lines failed");
        let heard_out: Vec<Heard> = step.streams[seat.index()]
            .iter()
            .filter_map(|msg| match msg {
                ServerMsg::Heard(heard) => Some(heard.clone()),
                _ => None,
            })
            .collect();
        let _ = self.ingest_streams(step.streams);
        heard_out
    }

    /// Sums `EventKind::Healed` HP on `target` observed by `viewer` since `mark`.
    #[must_use]
    pub fn healed_on(&self, viewer: SeatHandle, target: SeatHandle, mark: Checkpoint) -> i32 {
        let ids = self.known_entities_of_seat(viewer.index(), target);
        self.events_for(viewer)
            .since(mark)
            .all()
            .filter_map(|ev| match ev.kind {
                EventKind::Healed {
                    target: t, amount, ..
                } if ids.contains(&t) => Some(amount),
                _ => None,
            })
            .sum()
    }

    /// Sums `EventKind::Healed` HP from `inflictor` on `target` observed by `viewer` since `mark`.
    #[must_use]
    pub fn healed_on_by(
        &self,
        viewer: SeatHandle,
        target: SeatHandle,
        inflictor: Inflictor,
        mark: Checkpoint,
    ) -> i32 {
        let ids = self.known_entities_of_seat(viewer.index(), target);
        self.events_for(viewer)
            .since(mark)
            .all()
            .filter_map(|ev| match ev.kind {
                EventKind::Healed {
                    target: t,
                    amount,
                    inflictor: Some(inf),
                    ..
                } if ids.contains(&t) && inf == inflictor => Some(amount),
                _ => None,
            })
            .sum()
    }

    /// Total damage dealt by `ability` to `victim` observed by `viewer` since `mark`.
    #[must_use]
    pub fn ability_damage_since(
        &self,
        viewer: SeatHandle,
        mark: Checkpoint,
        ability: AbilityId,
        victim: SeatHandle,
    ) -> i32 {
        self.events_for(viewer)
            .since(mark)
            .damaged(victim)
            .by_ability(ability)
            .total()
    }

    /// Total auto-attack damage dealt to `victim` observed by `viewer` since `mark`.
    #[must_use]
    pub fn attack_damage_since(
        &self,
        viewer: SeatHandle,
        mark: Checkpoint,
        victim: SeatHandle,
    ) -> i32 {
        self.events_for(viewer)
            .since(mark)
            .damaged(victim)
            .by_attack()
            .total()
    }

    /// Waits for `seat` to gain any effect inflicted by `inflictor`.
    #[track_caller]
    pub fn wait_for_effect_from(
        &mut self,
        seat: SeatHandle,
        inflictor: Inflictor,
        timeout: Duration,
    ) {
        self.wait_until(
            timeout,
            &format!("seat {:?} gains effect from {inflictor:?}", seat.hero()),
            |s| {
                s.try_view(seat)
                    .is_some_and(|u| u.has_effect_from(inflictor))
            },
        );
    }

    /// Waits until `unit` gains `effect`.
    #[track_caller]
    pub fn wait_for_unit_effect(&mut self, unit: UnitHandle, effect: EffectId, timeout: Duration) {
        self.wait_until(
            timeout,
            &format!("unit {:?} gains {effect:?}", unit.id()),
            |s| s.try_unit_view(unit).is_some_and(|u| u.has_effect(effect)),
        );
    }

    /// Waits until `unit` loses `effect` (or disappears).
    #[track_caller]
    pub fn wait_for_unit_effect_end(
        &mut self,
        unit: UnitHandle,
        effect: EffectId,
        timeout: Duration,
    ) {
        self.wait_until(
            timeout,
            &format!("unit {:?} loses {effect:?}", unit.id()),
            |s| s.try_unit_view(unit).is_none_or(|u| !u.has_effect(effect)),
        );
    }

    /// Waits until `unit` dies or disappears from its controller's view.
    #[track_caller]
    pub fn wait_for_unit_gone(&mut self, unit: UnitHandle, timeout: Duration) {
        self.wait_until(timeout, &format!("unit {:?} disappears", unit.id()), |s| {
            s.try_unit_view(unit).is_none()
        });
    }

    /// Waits until `seat` stops channeling.
    #[track_caller]
    pub fn wait_for_channel_end(&mut self, seat: SeatHandle, timeout: Duration) {
        self.wait_until(
            timeout,
            &format!("seat {:?} finishes channeling", seat.hero()),
            |s| s.try_view(seat).is_none_or(|u| !u.is_channeling()),
        );
    }

    /// Waits until all projectiles visible to `viewer` have resolved.
    #[track_caller]
    pub fn wait_for_no_projectiles(&mut self, viewer: SeatHandle, timeout: Duration) {
        self.wait_until(timeout, "all visible projectiles resolve", |s| {
            s.view_of(viewer).projectiles.is_empty()
        });
    }

    /// Advances `duration` while asserting `pred` remains true on every simulated step.
    #[track_caller]
    pub fn assert_stays(
        &mut self,
        duration: Duration,
        desc: &str,
        mut pred: impl FnMut(&TestServer) -> bool,
    ) {
        assert!(
            pred(self),
            "bota_testkit: assert_stays failed immediately: {desc}"
        );
        let ticks = self.duration_to_ticks_min1(duration);
        for _ in 0..ticks {
            self.step_ticks(1);
            assert!(
                pred(self),
                "bota_testkit: assert_stays failed during window: {desc}"
            );
        }
    }
}
