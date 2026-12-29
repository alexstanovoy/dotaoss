//! Core [`TestServer`] driving [`LocalMatch`] strictly over the public wire
//! match/session interface, synchronized causally via events and [`Duration`].

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

#[cfg(feature = "parity")]
use dotaoss_client_sdk::{AckPolicy, ClientSession, IssuedOrder, MatchStatic, SessionOptions};
use dotaoss_core::NeutralKind;
#[cfg(feature = "parity")]
use dotaoss_core::admission::Verdict;
use dotaoss_core::rules::MatchSchedule;
use dotaoss_proto::{
    AbilityId, AttackTarget, Cheat, CreepSide, DraftedKit, EffectId, EntityId, EventKind, Fixed,
    Heard, HeroId, Inflictor, ItemId, Line, MatchInfo, MatchStats, NavTarget, Order, OutgoingOrder,
    PlayerView, PutTarget, QueueMode, RecordedOrder, RejectReason, ReplayRecord, RuneKind,
    SeatOrder, ServerMsg, SlotId, StatusFlags, Target, Team, Tick, TickRate, Ticks, UnitKind,
    UnitView, Vec2, WorldView,
};
use dotaoss_sim::local::LocalMatch;
use dotaoss_sim::{MatchConfig, OrderDelay};

use crate::actor::{ActorCmd, SeatHandle, UnitHandle};
use crate::diag::{format_duration, format_unit_summary, status_names};
use crate::observe::{
    Observed, ObservedActor, ObservedDamage, ObservedMeta, OwnedRecCtx, PropKind,
};
use crate::view::{DeliveredEvent, EventLog, HeroSnap, PlayerSnap, TeamView, UnitRecCtx, UnitSnap};
use crate::vscript::catalog::{ability_key, item_key, status_flag_from_bit};
use crate::vscript::ir::{DotaBugRef, UnsupportedReason, WaitEventIr};
use crate::vscript::recorder::{ActorRecId, ScenarioRecorder, SuppressGuard};
use crate::{
    ActorRef, Checkpoint, DEFAULT_WAIT, EventSeq, IntoActor, IntoInflictor, IntoItem,
    duration_to_ticks_ceil, duration_to_ticks_min1, instant_to_duration, ticks_to_duration,
};

/// Target whose cooldown readiness can be observed with [`TestServer::cooldown_ready_at`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CooldownTarget {
    Ability(AbilityId),
    Item(ItemId),
}

/// Converts an [`AbilityId`], [`ItemId`], or item key string (`"item_..."`) into a
/// [`CooldownTarget`] for [`TestServer::cooldown_ready_at`].
pub trait IntoCooldownTarget {
    fn resolve_cooldown_target(self) -> CooldownTarget;
}

impl IntoCooldownTarget for CooldownTarget {
    fn resolve_cooldown_target(self) -> CooldownTarget {
        self
    }
}

impl IntoCooldownTarget for AbilityId {
    fn resolve_cooldown_target(self) -> CooldownTarget {
        CooldownTarget::Ability(self)
    }
}

impl IntoCooldownTarget for ItemId {
    fn resolve_cooldown_target(self) -> CooldownTarget {
        CooldownTarget::Item(self)
    }
}

impl IntoCooldownTarget for &str {
    #[track_caller]
    fn resolve_cooldown_target(self) -> CooldownTarget {
        CooldownTarget::Item(self.resolve_item())
    }
}

#[cfg(feature = "parity")]
#[derive(Clone)]
pub(crate) struct SeatFeed(ClientSession);

#[cfg(feature = "parity")]
impl SeatFeed {
    fn seat(statics: std::sync::Arc<MatchStatic>, slot: SlotId, hero: Option<HeroId>) -> Self {
        let opts = SessionOptions {
            ack: AckPolicy::Never,
            ..SessionOptions::default()
        };
        Self(ClientSession::seat(statics, slot, hero, opts).expect("seat session"))
    }

    fn spectator(statics: std::sync::Arc<MatchStatic>) -> Self {
        let opts = SessionOptions {
            ack: AckPolicy::Never,
            ..SessionOptions::default()
        };
        Self(ClientSession::spectator(statics, opts))
    }

    pub(crate) fn session(&self) -> &ClientSession {
        &self.0
    }

    pub(crate) fn session_mut(&mut self) -> &mut ClientSession {
        &mut self.0
    }

    pub(crate) fn current(&self) -> Option<&WorldView> {
        self.0.current()
    }

    fn own_player(&self) -> Option<&PlayerView> {
        self.0.own_player()
    }

    fn own_hero(&self) -> Option<&UnitView> {
        self.0.own_hero()
    }

    fn own_courier(&self) -> Option<&UnitView> {
        self.0.own_courier()
    }

    fn ended(&self) -> bool {
        self.0.ended().is_some()
    }

    fn ingest(&mut self, msg: ServerMsg, label: &str) {
        self.0
            .ingest(msg, &mut ())
            .unwrap_or_else(|e| panic!("dotaoss_testkit: {label} rejected stream: {e}"));
    }

    #[track_caller]
    fn issue_recorded(&mut self, order: RecordedOrder) -> OutgoingOrder {
        issue_session_order(&mut self.0, IssuedOrder::from(order))
    }
}

#[cfg(not(feature = "parity"))]
#[derive(Clone)]
pub(crate) struct SeatFeed {
    slot: Option<SlotId>,
    current: Option<WorldView>,
    next_seq: u32,
    ended: bool,
}

#[cfg(not(feature = "parity"))]
impl SeatFeed {
    fn seat(slot: SlotId) -> Self {
        Self {
            slot: Some(slot),
            current: None,
            next_seq: 1,
            ended: false,
        }
    }

    fn spectator() -> Self {
        Self {
            slot: None,
            current: None,
            next_seq: 1,
            ended: false,
        }
    }

    pub(crate) fn current(&self) -> Option<&WorldView> {
        self.current.as_ref()
    }

    fn own_player(&self) -> Option<&PlayerView> {
        let slot = self.slot?;
        self.current.as_ref()?.player(slot)
    }

    fn own_hero(&self) -> Option<&UnitView> {
        let id = self.own_player()?.unit?;
        self.current.as_ref()?.unit(id)
    }

    fn own_courier(&self) -> Option<&UnitView> {
        let slot = self.slot?;
        self.current
            .as_ref()?
            .units
            .iter()
            .find(|u| u.kind == UnitKind::Courier && u.owner == Some(slot))
    }

    fn ended(&self) -> bool {
        self.ended
    }

    fn ingest(&mut self, msg: ServerMsg, _label: &str) {
        match msg {
            ServerMsg::Tick(rec) => self.current = Some(rec.view),
            ServerMsg::Spectate(rec) => self.current = Some(rec.view),
            ServerMsg::MatchOver { .. } | ServerMsg::MatchAborted { .. } => self.ended = true,
            _ => {}
        }
    }

    fn issue_recorded(&mut self, order: RecordedOrder) -> OutgoingOrder {
        let seq = self.next_seq;
        self.next_seq = self.next_seq.wrapping_add(1).max(1);
        let seen = self.current.as_ref().map_or(Tick::ZERO, |v| v.tick);
        OutgoingOrder {
            seq,
            order,
            seen,
            layout: None,
        }
    }
}

pub struct TestServer {
    pub(crate) local: LocalMatch,
    pub(crate) info: MatchInfo,
    pub(crate) geometry: std::sync::Arc<dotaoss_core::match_info::MatchGeometry>,
    pub(crate) schedule: MatchSchedule,
    pub(crate) sessions: Vec<SeatFeed>,
    pub(crate) spectator: Option<SeatFeed>,
    pub(crate) seats: Vec<SeatHandle>,
    pub(crate) events: Vec<Vec<DeliveredEvent>>,
    pub(crate) next_event_seq: usize,
    pub(crate) rejections: Vec<Vec<(Duration, RejectReason)>>,
    pub(crate) known_seat_entities: Vec<Vec<Vec<EntityId>>>,
    pub(crate) recorded: bool,
    pub(crate) match_start: ServerMsg,
    pub(crate) match_over: Option<(Team, MatchStats)>,
    pub(crate) history: Vec<Vec<WorldView>>,
    pub(crate) recorded_tape: Vec<ReplayRecord>,
    #[cfg(feature = "parity")]
    pub(crate) replay_dumper: Option<crate::replay_dump::ReplayDumper>,
    pub(crate) recorder: Option<Rc<RefCell<ScenarioRecorder>>>,
    pub(crate) suppress_depth: Rc<Cell<u32>>,
    /// Whether each seat's player has Dota's "Teleports Require Hold/Stop to Cancel" on.
    pub(crate) teleport_requires_halt: Vec<bool>,
}

impl Drop for TestServer {
    fn drop(&mut self) {
        if let Some(rec) = self.recorder.take() {
            rec.borrow_mut().export_on_drop();
        }
        let failures = crate::observe::take_soft_failures();
        if let Some(first) = failures.first()
            && !std::thread::panicking()
        {
            #[cfg(feature = "parity")]
            {
                self.replay_dumper = None;
            }
            panic!(
                "dotaoss_testkit: {} soft assertion failures, the first at {first}",
                failures.len()
            );
        }
        #[cfg(feature = "parity")]
        if !std::thread::panicking()
            && let Err(err) = self.dump_replay()
        {
            panic!("dotaoss_testkit: failed to dump .drp replay: {err}");
        }
    }
}

macro_rules! world_cheats {
    ($( $name:ident ( $( $arg:ident : $ty:ty ),* ) => $expr:expr ),* $(,)?) => {
        $( #[track_caller] pub fn $name(&mut self, $( $arg : $ty ),*) { self.world_cheat($expr); } )*
    };
}

macro_rules! wait_pairs {
    ($( $short:ident / $with_t:ident ( $( $arg:ident : $ty:ty ),* ) => |$s:ident| $desc:expr => $pred:expr ),* $(,)?) => {
        $(
            #[track_caller]
            pub fn $short(&mut self, $( $arg : $ty ),*) { self.$with_t($( $arg ),*, DEFAULT_WAIT); }
            #[track_caller]
            pub fn $with_t(&mut self, $( $arg : $ty ),*, timeout: Duration) {
                let desc = $desc;
                self.wait_until(timeout, &desc, |$s| $pred);
            }
        )*
    };
}

macro_rules! wait_fns {
    ($( $name:ident ( $( $arg:ident : $ty:ty ),* ) => |$s:ident| $desc:expr => $pred:expr ),* $(,)?) => {
        $(
            #[track_caller]
            pub fn $name(&mut self, $( $arg : $ty ),*, timeout: Duration) {
                let desc = $desc;
                self.wait_until(timeout, &desc, |$s| $pred);
            }
        )*
    };
}

pub(crate) type OwnedRecHandle = (Rc<RefCell<ScenarioRecorder>>, Rc<Cell<u32>>, ActorRecId);

impl TestServer {
    pub(crate) fn start_internal(
        kit_calls: &'static dotaoss_sim::KitCalls,
        cfg: &MatchConfig,
        ability_draft: Option<&[DraftedKit]>,
        delays: &[OrderDelay],
        recorded: bool,
        with_spectator: bool,
        #[cfg(feature = "parity")] dump_replay_dir: Option<std::path::PathBuf>,
    ) -> (Self, Vec<SeatHandle>) {
        #[cfg(feature = "parity")]
        let effective_dump_dir = dump_replay_dir
            .or_else(|| crate::replay_dump::dump_replay_dir().map(std::path::Path::to_path_buf));
        #[cfg(feature = "parity")]
        let record_tape = recorded || with_spectator || effective_dump_dir.is_some();
        #[cfg(not(feature = "parity"))]
        let record_tape = recorded || with_spectator;

        let (local, opening) = match (ability_draft, record_tape) {
            (Some(kits), true) => {
                LocalMatch::new_ability_draft_recorded_with(kit_calls, cfg, kits, delays)
            }
            (Some(kits), false) => LocalMatch::new_ability_draft_with(kit_calls, cfg, kits, delays),
            (None, true) => LocalMatch::new_recorded_with(kit_calls, cfg, delays),
            (None, false) => LocalMatch::new_with(kit_calls, cfg, delays),
        }
        .expect("dotaoss_testkit: LocalMatch failed to start");

        let info = opening[0]
            .iter()
            .find_map(|message| match message {
                ServerMsg::MatchStart { info } => Some(info.clone()),
                _ => None,
            })
            .expect("opening stream starts with MatchStart");
        let rate = info.tick_rate().expect("valid tick rate in MatchStart");
        let schedule = MatchSchedule::new(&info.rules, rate).expect("valid match schedule");
        let match_start = ServerMsg::MatchStart { info: info.clone() };
        let seats: Vec<SeatHandle> = cfg
            .picks
            .iter()
            .enumerate()
            .map(|(i, p)| SeatHandle {
                seat: i as u8,
                team: p.team,
                hero: p.hero,
            })
            .collect();
        #[cfg(feature = "parity")]
        let (sessions, spectator) = {
            let statics = MatchStatic::new(&info).expect("valid match statics");
            let sessions = cfg
                .picks
                .iter()
                .map(|p| SeatFeed::seat(statics.clone(), p.slot, Some(p.hero)))
                .collect();
            let spectator = with_spectator.then(|| SeatFeed::spectator(statics));
            (sessions, spectator)
        };
        #[cfg(not(feature = "parity"))]
        let (sessions, spectator) = (
            cfg.picks.iter().map(|p| SeatFeed::seat(p.slot)).collect(),
            with_spectator.then(SeatFeed::spectator),
        );
        let n = seats.len();
        let geometry =
            dotaoss_core::match_info::MatchGeometry::new(&info).expect("valid match info geometry");
        #[cfg(feature = "parity")]
        let replay_dumper = effective_dump_dir.map(|dir| {
            crate::replay_dump::ReplayDumper::new(dir, &match_start)
                .expect("dotaoss_testkit: failed to initialize replay dumper")
        });
        let mut server = Self {
            local,
            info: *info,
            geometry,
            schedule,
            sessions,
            spectator,
            seats: seats.clone(),
            events: vec![Vec::new(); n],
            next_event_seq: 0,
            rejections: vec![Vec::new(); n],
            known_seat_entities: vec![vec![Vec::new(); n]; n],
            recorded,
            match_start,
            match_over: None,
            history: vec![Vec::new(); n],
            recorded_tape: Vec::new(),
            #[cfg(feature = "parity")]
            replay_dumper,
            recorder: None,
            suppress_depth: Rc::new(Cell::new(0)),
            teleport_requires_halt: vec![true; n],
        };
        let _ = server.ingest_streams(opening);
        (server, seats)
    }

    /// Suppresses or re-enables idle/hold auto-attack acquisition for `seat`'s hero without
    /// applying fake `StatusFlags::DISARMED`. Explicit `attack()` orders, taunts, and duels still
    /// attack normally.
    pub fn set_seat_no_auto_attack(&mut self, seat: SeatHandle, disabled: bool) {
        self.local.set_seat_no_auto_attack(seat.index(), disabled);
    }

    pub(crate) fn seat_count(&self) -> usize {
        self.seats.len()
    }

    pub(crate) fn attach_vscript_recorder(&mut self, rec: ScenarioRecorder) {
        self.recorder = Some(Rc::new(RefCell::new(rec)));
    }

    pub(crate) fn disable_vscript_recording(&mut self) {
        if let Some(rec) = &self.recorder {
            rec.borrow_mut().disable();
        }
        self.recorder = None;
    }

    pub(crate) fn is_recording_suppressed(&self) -> bool {
        self.suppress_depth.get() > 0
    }

    pub(crate) fn suppress_recording(&self) -> SuppressGuard<'_> {
        self.suppress_depth
            .set(self.suppress_depth.get().saturating_add(1));
        SuppressGuard::new(&self.suppress_depth)
    }

    pub(crate) fn suppress_vscript_recording(&self) -> SuppressGuard<'_> {
        self.suppress_recording()
    }

    /// Marks this scenario as asserting an intended rule where Valve's Dota 7.42a currently has a
    /// known bug (`PASS` in `DotaOSS`, `XFAIL`/`XPASS` in live Dota 7.42a VScript).
    pub fn expect_dota_bug(&mut self, id: impl Into<String>, reason: impl Into<String>) {
        if let Some(rec) = &self.recorder
            && let Ok(mut r) = rec.try_borrow_mut()
        {
            r.set_expected_dota_bug(DotaBugRef::new(id, reason));
        }
    }

    /// Returns a unified non-macro observation handle ([`ObservedActor`]) for `actor`.
    #[must_use]
    pub fn observe(&self, actor: impl IntoActor) -> ObservedActor<'_> {
        ObservedActor::capture(self, actor.into_actor())
    }

    /// Convenience alias for [`Self::observe`] accepting a [`UnitHandle`].
    #[must_use]
    pub fn observe_unit(&self, unit: UnitHandle) -> ObservedActor<'_> {
        ObservedActor::capture(self, ActorRef::Unit(unit))
    }

    /// Observes total cumulative damage taken by `victim` across the scenario.
    #[must_use]
    pub fn observe_damage(&self, victim: impl IntoActor) -> ObservedDamage<'_> {
        ObservedDamage::new(self, victim, None)
    }

    /// Observes damage taken by `victim` since `mark`.
    #[must_use]
    pub fn observe_damage_since(
        &self,
        mark: Checkpoint,
        victim: impl IntoActor,
    ) -> ObservedDamage<'_> {
        ObservedDamage::new(self, victim, Some(mark))
    }

    /// Minimum settle delay (4 ticks at 30 Hz) after creating a new charge pool (e.g. acquiring
    /// Aghanim's Scepter) so live Dota 7.42a's `GetCurrentAbilityCharges()` finishes its 3-tick
    /// initialization window (probe P-07: live transiently reads `1` for 3 ticks and settles to
    /// full charges on tick 4).
    pub const CHARGE_POOL_SETTLE_DELAY: Duration = Duration::from_millis(133);

    /// Advances 4 ticks past live Dota 7.42a's 3-tick charge-pool initialization window (P-07).
    pub fn settle_charge_pool(&mut self) {
        self.advance(Self::CHARGE_POOL_SETTLE_DELAY);
    }

    /// Observes whether `target` is currently visible to `viewer`'s team (outside fog of war and
    /// undetected invisibility), lowering to `IsLocationVisible` + `CanEntityBeSeenByMyTeam` in
    /// Dota 7.42a VScript.
    #[must_use]
    pub fn observe_visible(&self, viewer: SeatHandle, target: impl IntoActor) -> Observed<bool> {
        let tick = self.current_tick();
        let target_ref = target.into_actor();
        let visible = {
            let _guard = self.suppress_vscript_recording();
            match target_ref {
                ActorRef::Seat(seat) => {
                    self.try_resolve_seat_entity(viewer.index(), seat).is_some()
                }
                ActorRef::Unit(unit) => {
                    self.try_resolve_unit_entity(viewer.index(), unit).is_some()
                }
            }
        };
        let meta =
            self.vscript_owned_rec(target_ref)
                .and_then(|(recorder, suppress, rec_actor)| {
                    let viewer_name = recorder
                        .try_borrow()
                        .ok()
                        .and_then(|r| r.seat_name(viewer.index()).map(str::to_string));
                    let Some(viewer_name) = viewer_name else {
                        if let Ok(mut r) = recorder.try_borrow_mut() {
                            r.mark_unsupported(UnsupportedReason::DynamicUnitLookup(format!(
                                "observe_visible viewer seat {}",
                                viewer.index()
                            )));
                        }
                        return None;
                    };
                    Some(ObservedMeta {
                        actor: rec_actor,
                        prop: PropKind::VisibleTo(viewer_name),
                        tick,
                        rec: Some(OwnedRecCtx { recorder, suppress }),
                        dota_bug: None,
                    })
                });
        Observed::new(visible, meta)
    }

    /// Polls tick-by-tick up to `max_wait` until `target` (an ability or item on `actor`) is off
    /// cooldown (`Duration::ZERO` in `DotaOSS`, `IsCooldownReady()` in live Dota 7.42a), returning
    /// the elapsed wait duration as a VScript-exportable [`Observed<Duration>`] (probe P-06).
    #[track_caller]
    pub fn cooldown_ready_at(
        &mut self,
        actor: impl IntoActor,
        target: impl IntoCooldownTarget,
        max_wait: Duration,
    ) -> Observed<Duration> {
        let actor_ref = actor.into_actor();
        let target = target.resolve_cooldown_target();
        let max_ticks = duration_to_ticks_ceil(max_wait, self.tick_rate()).max(1);
        let tick_before = self.current_tick();
        let mut waited = 0u32;
        {
            let depth = Rc::clone(&self.suppress_depth);
            depth.set(depth.get().saturating_add(1));
            let _guard = SuppressGuard::new(&depth);
            loop {
                let ready = match target {
                    CooldownTarget::Ability(ab) => {
                        self.try_actor_view(actor_ref).is_some_and(|u| {
                            u.try_ability(ab).is_some()
                                && u.ability_cooldown_remaining(ab).is_zero()
                        })
                    }
                    CooldownTarget::Item(it) => self
                        .try_actor_view(actor_ref)
                        .is_some_and(|u| u.has_item(it) && u.item_cooldown(it).is_zero()),
                };
                if ready {
                    break;
                }
                assert!(
                    waited < max_ticks,
                    "dotaoss_testkit: cooldown_ready_at({target:?}) timed out after {max_wait:?}"
                );
                self.step_ticks(1);
                waited += 1;
            }
        }
        let tick_after = self.current_tick();
        let elapsed = ticks_to_duration(Ticks::new(waited), self.tick_rate());

        let actor_name = self
            .vscript_owned_rec(actor_ref)
            .and_then(|(rec, _, rec_id)| rec.try_borrow().ok()?.actor_name(rec_id));
        let (key_label, wait_event) = match target {
            CooldownTarget::Ability(ab) => {
                let ak = ability_key(ab).unwrap_or("unknown_ability").to_string();
                let ev = actor_name.map(|actor| WaitEventIr::AbilityCooldownReady {
                    actor,
                    ability_key: ak.clone(),
                });
                (ak, ev)
            }
            CooldownTarget::Item(it) => {
                let ik = item_key(it).unwrap_or("unknown_item").to_string();
                let ev = actor_name.map(|actor| WaitEventIr::ItemCooldownReady {
                    actor,
                    item_key: ik.clone(),
                });
                (ik, ev)
            }
        };
        if let Some(event) = wait_event
            && !self.is_recording_suppressed()
            && let Some(rec) = &self.recorder
            && let Ok(mut r) = rec.try_borrow_mut()
        {
            r.record_causal_wait(tick_before, tick_after, event, max_ticks);
        }

        let meta = self
            .vscript_owned_rec(actor_ref)
            .map(|(recorder, suppress, rec_actor)| ObservedMeta {
                actor: rec_actor,
                prop: PropKind::CooldownReadyElapsed(key_label),
                tick: tick_after,
                rec: Some(OwnedRecCtx { recorder, suppress }),
                dota_bug: None,
            });
        Observed::new(elapsed, meta)
    }

    /// Observes whether a spawned ground rune `rune` currently exists in `viewer`'s world view.
    #[must_use]
    pub fn observe_rune_exists(&self, viewer: SeatHandle, rune: EntityId) -> Observed<bool> {
        let tick = self.current_tick();
        let present = self
            .raw_view(viewer.index())
            .runes
            .iter()
            .any(|r| r.id == rune);
        let meta = self.recorder.as_ref().and_then(|rec| {
            let rec_actor = rec.try_borrow().ok()?.unit_rec_id(rune)?;
            Some(ObservedMeta {
                actor: rec_actor,
                prop: PropKind::RuneExists,
                tick,
                rec: Some(OwnedRecCtx {
                    recorder: Rc::clone(rec),
                    suppress: Rc::clone(&self.suppress_depth),
                }),
                dota_bug: None,
            })
        });
        Observed::new(present, meta)
    }

    /// Spawns a ground rune of `kind` at `at` and returns its [`EntityId`], recording a
    /// VScript-exportable `SpawnRune` step when exporting.
    #[track_caller]
    pub fn spawn_rune_at(&mut self, viewer: SeatHandle, kind: RuneKind, at: Vec2) -> EntityId {
        let before: Vec<EntityId> = self
            .raw_view(viewer.index())
            .runes
            .iter()
            .map(|r| r.id)
            .collect();
        {
            let depth = Rc::clone(&self.suppress_depth);
            depth.set(depth.get().saturating_add(1));
            let _guard = SuppressGuard::new(&depth);
            self.cheat_raw(0, None, Cheat::SpawnRune { kind, at });
            self.step_ticks(1);
        }
        let rune_id = self
            .raw_view(viewer.index())
            .runes
            .iter()
            .find(|r| r.kind == kind && !before.contains(&r.id))
            .or_else(|| {
                self.raw_view(viewer.index())
                    .runes
                    .iter()
                    .find(|r| r.kind == kind && r.pos.within(at, Fixed::from_int(32)))
            })
            .unwrap_or_else(|| {
                panic!("dotaoss_testkit: SpawnRune({kind:?}, {at:?}) produced no visible rune")
            })
            .id;
        if let Some(rec) = &self.recorder
            && let Ok(mut r) = rec.try_borrow_mut()
        {
            r.record_spawn_rune(self.current_tick(), rune_id, kind, at);
        }
        rune_id
    }

    /// Causally waits until a spawned ground rune disappears (denied, taken, or expired).
    #[track_caller]
    pub fn wait_rune_gone(&mut self, viewer: SeatHandle, rune: EntityId, max: Duration) {
        let tick_before = self.current_tick();
        let max_ticks = duration_to_ticks_min1(max, self.tick_rate());
        {
            let depth = Rc::clone(&self.suppress_depth);
            depth.set(depth.get().saturating_add(1));
            let _guard = SuppressGuard::new(&depth);
            let mut waited = 0u32;
            while self
                .raw_view(viewer.index())
                .runes
                .iter()
                .any(|r| r.id == rune)
            {
                assert!(
                    waited < max_ticks,
                    "dotaoss_testkit: timed out after {} waiting for rune {rune:?} to disappear",
                    format_duration(max)
                );
                self.step_ticks(1);
                waited += 1;
            }
        }
        let tick_after = self.current_tick();
        let rune_name = self
            .recorder
            .as_ref()
            .and_then(|rec| rec.try_borrow().ok()?.rune_name(rune).map(str::to_string));
        if let Some(rune_name) = rune_name {
            self.record_causal_wait(
                tick_before,
                tick_after,
                WaitEventIr::RuneGone { rune: rune_name },
                max_ticks,
            );
        }
    }

    /// Binds `seat`'s personal courier as a VScript-tracked [`UnitHandle`].
    #[track_caller]
    #[must_use]
    pub fn bind_courier(&mut self, seat: SeatHandle) -> UnitHandle {
        let id = self.sessions[seat.index()]
            .own_courier()
            .unwrap_or_else(|| panic!("dotaoss_testkit: seat {} has no courier", seat.seat))
            .id;
        let tick = self.current_tick();
        if let Some(rec) = &self.recorder
            && let Ok(mut r) = rec.try_borrow_mut()
        {
            r.record_bind_courier(tick, seat.index(), id);
        }
        UnitHandle::new(seat, id, false)
    }

    /// Notes a read made by the test itself (not by testkit's own helpers) outside the `observe`
    /// API; returns whether it was the test's.
    #[track_caller]
    pub(crate) fn note_raw_read(&self, what: impl FnOnce() -> String) -> bool {
        let by_test = !std::panic::Location::caller()
            .file()
            .contains("dotaoss_testkit/src/");
        if by_test
            && !self.is_recording_suppressed()
            && let Some(rec) = &self.recorder
            && let Ok(mut r) = rec.try_borrow_mut()
        {
            r.note_raw_read(what());
        }
        by_test
    }

    pub(crate) fn vscript_owned_rec(&self, actor: ActorRef) -> Option<OwnedRecHandle> {
        let rec = self.recorder.as_ref()?;
        let rec_actor = match actor {
            ActorRef::Seat(seat) => u8::try_from(seat.index()).ok().map(ActorRecId::Seat),
            ActorRef::Unit(unit) => self.unit_rec_id(unit.id()),
        };
        let Some(rec_actor) = rec_actor else {
            // An observation of a unit the export does not know cannot be checked on Dota.
            if !self.is_recording_suppressed()
                && let Ok(mut r) = rec.try_borrow_mut()
            {
                r.mark_unsupported(UnsupportedReason::Other(format!(
                    "observes {actor:?}, a unit the export does not track"
                )));
            }
            return None;
        };
        Some((Rc::clone(rec), Rc::clone(&self.suppress_depth), rec_actor))
    }

    pub(crate) fn resolve_actor_rec_name(&self, actor: ActorRef) -> Option<String> {
        let rec = self.recorder.as_ref()?.try_borrow().ok()?;
        match actor {
            ActorRef::Seat(seat) => rec.seat_name(seat.index()).map(str::to_string),
            ActorRef::Unit(unit) => rec.actor_name(rec.unit_rec_id(unit.id())?),
        }
    }

    pub(crate) fn resolve_entity_rec_name(
        &self,
        viewer: usize,
        entity: EntityId,
    ) -> Option<String> {
        self.resolve_actor_name_for_entity(viewer, entity)
    }

    pub(crate) fn record_causal_wait(
        &self,
        tick_before: u32,
        tick_after: u32,
        event: WaitEventIr,
        max_ticks: u32,
    ) {
        if let Some(rec) = &self.recorder
            && let Ok(mut r) = rec.try_borrow_mut()
        {
            r.record_causal_wait(tick_before, tick_after, event, max_ticks);
        }
    }

    pub(crate) fn unit_rec_id(&self, entity: EntityId) -> Option<ActorRecId> {
        self.recorder
            .as_ref()?
            .try_borrow()
            .ok()?
            .unit_rec_id(entity)
    }

    fn resolve_actor_name_for_entity(&self, viewer: usize, entity: EntityId) -> Option<String> {
        for (i, &seat) in self.seats.iter().enumerate() {
            if self.try_resolve_seat_entity(viewer, seat) == Some(entity) {
                return self
                    .recorder
                    .as_ref()?
                    .try_borrow()
                    .ok()?
                    .seat_name(i)
                    .map(str::to_string);
            }
        }
        let rec = self.recorder.as_ref()?.try_borrow().ok()?;
        let rec_id = rec.unit_rec_id(entity)?;
        rec.actor_name(rec_id)
    }

    #[must_use]
    pub fn game_time(&self) -> Duration {
        instant_to_duration(self.raw_view(0).tick, self.tick_rate())
    }

    #[must_use]
    pub fn clock_secs(&self) -> i32 {
        let game = self.raw_view(0).game_time();
        game.since_horn()
            .div_euclid(i32::from(self.schedule.tick_rate().per_second()))
    }

    #[cfg(feature = "parity")]
    #[must_use]
    #[track_caller]
    pub fn session(&self, seat: SeatHandle) -> &ClientSession {
        self.note_raw_read(|| format!("client session for seat {}", seat.seat));
        self.sessions[seat.index()].session()
    }

    #[cfg(feature = "parity")]
    #[track_caller]
    #[must_use]
    pub fn spectator(&self) -> &ClientSession {
        self.spectator
            .as_ref()
            .expect("dotaoss_testkit: spectator session requires `.with_spectator()`")
            .session()
    }

    #[track_caller]
    pub(crate) fn spectator_view(&self) -> &WorldView {
        self.spectator
            .as_ref()
            .expect("dotaoss_testkit: spectator session requires `.with_spectator()`")
            .current()
            .expect("dotaoss_testkit: spectator has no snapshot")
    }

    #[track_caller]
    #[must_use]
    pub fn full_view(&self) -> TeamView<'_> {
        self.note_raw_read(|| "spectator view".to_string());
        TeamView::new(self.spectator_view(), self.tick_rate())
    }

    #[track_caller]
    #[must_use]
    pub fn history(&self, seat: SeatHandle) -> &[WorldView] {
        self.note_raw_read(|| format!("view history of seat {}", seat.seat));
        &self.history[seat.index()]
    }

    #[must_use]
    pub fn checkpoint(&self) -> Checkpoint {
        let tick = self.current_tick();
        if !self.is_recording_suppressed()
            && let Some(rec) = &self.recorder
            && let Ok(mut r) = rec.try_borrow_mut()
        {
            r.record_damage_mark(tick);
        }
        Checkpoint {
            seq: self.current_seq(),
            time: self.game_time(),
            tick: Tick::new(tick),
            history_len: self.history.first().map_or(0, Vec::len),
        }
    }

    #[track_caller]
    pub fn measure(&mut self, viewer: SeatHandle, f: impl FnOnce(&mut Self)) -> EventLog<'_> {
        let mark = self.checkpoint();
        f(self);
        self.events_for(viewer).since(mark)
    }

    pub fn clear_events(&mut self) {
        self.events.iter_mut().for_each(Vec::clear);
    }

    #[cfg(feature = "parity")]
    #[track_caller]
    pub fn resume_seat(&mut self, seat: SeatHandle) -> Vec<OutgoingOrder> {
        self.sessions[seat.index()]
            .session_mut()
            .resume()
            .expect("dotaoss_testkit: ClientSession::resume failed")
    }

    #[cfg(feature = "parity")]
    #[track_caller]
    pub fn issue(&mut self, seat: SeatHandle, order: IssuedOrder) -> OutgoingOrder {
        issue_session_order(self.sessions[seat.index()].session_mut(), order)
    }

    #[track_caller]
    pub fn advance(&mut self, duration: Duration) {
        let ticks = self.duration_to_ticks_ceil(duration);
        self.step_ticks(ticks);
    }

    #[track_caller]
    pub(crate) fn fail_diag(
        &self,
        reason: &str,
        focus_seat: Option<usize>,
        focus_unit: Option<EntityId>,
        seq: EventSeq,
        time: Duration,
    ) -> ! {
        panic!(
            "{}",
            self.format_diagnostic(reason, focus_seat, focus_unit, seq, time)
        );
    }

    #[track_caller]
    fn assert_no_rejections(&self, rejected: &[Vec<RejectReason>], seq: EventSeq, time: Duration) {
        for (seat, reasons) in rejected.iter().enumerate() {
            if !reasons.is_empty() {
                self.fail_diag(
                    &format!("unexpected order rejection for seat {seat}: {reasons:?}"),
                    Some(seat),
                    None,
                    seq,
                    time,
                );
            }
        }
    }

    #[track_caller]
    pub(crate) fn step_orders(&mut self, orders: &[&[OutgoingOrder]]) {
        let (seq, time) = (self.current_seq(), self.game_time());
        let rejected = self.step_orders_raw(orders);
        self.assert_no_rejections(&rejected, seq, time);
    }

    #[track_caller]
    pub fn step_orders_raw(&mut self, orders: &[&[OutgoingOrder]]) -> Vec<Vec<RejectReason>> {
        if orders.iter().any(|batch| !batch.is_empty()) {
            self.note_raw_read(|| "raw order batch".into());
        }
        let streams = self
            .local
            .step(orders)
            .expect("dotaoss_testkit: LocalMatch::step failed");
        self.ingest_streams(streams)
    }

    #[cfg(feature = "parity")]
    #[track_caller]
    pub fn step_issued(&mut self, seat: SeatHandle, orders: &[IssuedOrder]) {
        let pairs: Vec<_> = orders.iter().map(|o| (seat, o.clone())).collect();
        self.step_seat_orders(&pairs);
    }

    #[cfg(feature = "parity")]
    #[track_caller]
    pub fn match_action(&mut self, seat: SeatHandle, action: dotaoss_proto::MatchAction) {
        let slot = SlotId::new(seat.seat).expect("seat slot");
        let streams = self.local.match_action(slot, action).unwrap_or_else(|err| {
            panic!("dotaoss_testkit: match_action({action:?}) for seat {seat:?} failed: {err:?}")
        });
        let _ = self.ingest_streams(streams);
    }

    #[cfg(feature = "parity")]
    #[track_caller]
    pub fn step_seat_orders(&mut self, orders: &[(SeatHandle, IssuedOrder)]) {
        let (seq, time) = (self.current_seq(), self.game_time());
        let rejected = self.step_seat_orders_raw(orders);
        self.assert_no_rejections(&rejected, seq, time);
    }

    #[cfg(feature = "parity")]
    #[track_caller]
    pub fn step_seat_orders_raw(
        &mut self,
        orders: &[(SeatHandle, IssuedOrder)],
    ) -> Vec<Vec<RejectReason>> {
        let mut per_seat: Vec<Vec<OutgoingOrder>> = vec![Vec::new(); self.seat_count()];
        for (seat, order) in orders {
            per_seat[seat.index()].push(self.issue(*seat, order.clone()));
        }
        let slices: Vec<&[OutgoingOrder]> = per_seat.iter().map(Vec::as_slice).collect();
        self.step_orders_raw(&slices)
    }

    // --- Causal Waits & Combinators ---

    #[track_caller]
    pub fn wait_until_opt(
        &mut self,
        timeout: Duration,
        pred: impl Fn(&TestServer) -> bool,
    ) -> bool {
        self.note_raw_read(|| "custom wait predicate".into());
        self.poll_condition(timeout, pred)
    }

    fn poll_condition(&mut self, timeout: Duration, pred: impl Fn(&TestServer) -> bool) -> bool {
        self.suppress_depth
            .set(self.suppress_depth.get().saturating_add(1));
        let max_steps = self.duration_to_ticks_ceil(timeout);
        let mut matched = false;
        for step in 0..=max_steps {
            if pred(self) {
                matched = true;
                break;
            }
            if step < max_steps {
                self.step_ticks(1);
            }
        }
        self.suppress_depth
            .set(self.suppress_depth.get().saturating_sub(1));
        matched
    }

    #[track_caller]
    pub fn wait_until(
        &mut self,
        timeout: Duration,
        desc: &str,
        pred: impl Fn(&TestServer) -> bool,
    ) {
        self.note_raw_read(|| "custom wait predicate".into());
        self.wait_for_condition(timeout, desc, pred);
    }

    // A built-in causal wait records its event separately. Caller tracking
    // would otherwise misclassify its inner predicate as a raw test read.
    #[track_caller]
    fn wait_for_condition(
        &mut self,
        timeout: Duration,
        desc: &str,
        pred: impl Fn(&TestServer) -> bool,
    ) {
        let (seq, time) = (self.current_seq(), self.game_time());
        if !self.poll_condition(timeout, pred) {
            self.fail_diag(
                &format!(
                    "timed out after {} waiting for: {desc}",
                    format_duration(timeout)
                ),
                None,
                None,
                seq,
                time,
            );
        }
    }

    #[track_caller]
    pub fn observe_until(
        &mut self,
        desc: &str,
        observe: impl Fn(&Self) -> bool,
        stop: impl Fn(&Self) -> bool,
    ) -> bool {
        self.observe_until_within(DEFAULT_WAIT, desc, observe, stop)
    }

    #[track_caller]
    pub fn observe_until_within(
        &mut self,
        timeout: Duration,
        desc: &str,
        observe: impl Fn(&Self) -> bool,
        stop: impl Fn(&Self) -> bool,
    ) -> bool {
        self.note_raw_read(|| "custom observation predicate".into());
        self.suppress_depth
            .set(self.suppress_depth.get().saturating_add(1));
        let (seq, time) = (self.current_seq(), self.game_time());
        let max_steps = self.duration_to_ticks_ceil(timeout);
        let mut seen = false;
        for step in 0..=max_steps {
            seen |= observe(self);
            if stop(self) {
                self.suppress_depth
                    .set(self.suppress_depth.get().saturating_sub(1));
                return seen;
            }
            if step < max_steps {
                self.step_ticks(1);
            }
        }
        self.suppress_depth
            .set(self.suppress_depth.get().saturating_sub(1));
        self.fail_diag(
            &format!(
                "observe_until timed out after {} waiting for: {desc} (observed={seen})",
                format_duration(timeout)
            ),
            None,
            None,
            seq,
            time,
        )
    }

    wait_pairs!(
        wait_respawn / wait_for_respawn (seat: SeatHandle) => |s| format!("seat {} ({:?}) respawns", seat.seat, seat.hero)
            => s.is_alive(seat),
        wait_gone / wait_gone_within (a: impl IntoActor) => |s| format!("{:?} disappears", a.into_actor())
            => s.try_actor_view(a).is_none(),
        wait_stacks / wait_stacks_within (a: impl IntoActor, eff: EffectId, min: u32) => |s| format!("{:?} >= {min} stacks of {eff:?}", a.into_actor())
            => s.try_actor_view(a).is_some_and(|u| u.effect_stack_count(eff) >= min),
        wait_ready / wait_ready_within (a: impl IntoActor, ab: AbilityId) => |s| format!("{:?} {ab:?} ready", a.into_actor())
            => s.try_actor_view(a).is_some_and(|u| u.ability_ready(ab)),
        wait_charges / wait_charges_within (a: impl IntoActor, ab: AbilityId, min: u8) => |s| format!("{:?} {ab:?} >= {min} charges", a.into_actor())
            => s.try_actor_view(a).is_some_and(|u| u.ability_charges(ab) >= min),
        wait_ground_zone_formed / wait_ground_zone_formed_within (v: SeatHandle, ab: AbilityId) => |s| format!("ground zone {ab:?} formed")
            => s.view_of(v).ground_zones.iter().any(|z| z.inflictor == dotaoss_proto::Inflictor::Ability(ab) && z.formation == Ticks::ZERO),
        wait_forced_move / wait_forced_move_within (a: impl IntoActor) => |s| format!("{:?} starts forced move", a.into_actor())
            => s.try_actor_view(a).is_some_and(|u| u.is_forced_moving()),
        wait_forced_move_end / wait_forced_move_end_within (a: impl IntoActor) => |s| format!("{:?} ends forced move", a.into_actor())
            => s.try_actor_view(a).is_none_or(|u| !u.is_forced_moving()),
        wait_within / wait_within_timeout (a: impl IntoActor, pos: Vec2, r: i32) => |s| format!("{:?} within {r}u of {pos:?}", a.into_actor())
            => s.try_actor_view(a).is_some_and(|u| u.pos.within(pos, Fixed::from_int(r))),
    );

    wait_fns!(
        wait_for_game_clock(target_secs: i32) => |s| format!("game clock reaches {target_secs}s") => s.clock_secs() >= target_secs,
        wait_for_effect_from(seat: SeatHandle, inf: Inflictor) => |s| format!("seat {:?} effect from {inf:?}", seat.hero())
            => s.try_view(seat).is_some_and(|u| u.has_effect_from(inf)),
        wait_for_channel_end(seat: SeatHandle) => |s| format!("seat {:?} stops channeling", seat.hero())
            => s.try_view(seat).is_none_or(|u| !u.is_channeling()),
        wait_for_no_projectiles(viewer: SeatHandle) => |s| "all visible projectiles resolve".to_string()
            => s.view_of(viewer).projectiles.is_empty(),
    );

    #[track_caller]
    pub fn wait_for_unit_effect(&mut self, unit: UnitHandle, effect: EffectId, timeout: Duration) {
        self.wait_for_effect(unit, effect, timeout);
    }
    #[track_caller]
    pub fn wait_for_unit_effect_end(
        &mut self,
        unit: UnitHandle,
        effect: EffectId,
        timeout: Duration,
    ) {
        self.wait_for_effect_end(unit, effect, timeout);
    }
    #[track_caller]
    pub fn wait_for_unit_gone(&mut self, unit: UnitHandle, timeout: Duration) {
        self.wait_gone_within(unit, timeout);
    }

    #[track_caller]
    pub fn wait_death(&mut self, actor: impl IntoActor) {
        self.wait_for_death(actor, DEFAULT_WAIT);
    }
    #[track_caller]
    pub fn wait_for_death(&mut self, actor: impl IntoActor, timeout: Duration) {
        let tick_before = self.current_tick();
        let (a, mark) = (actor.into_actor(), self.checkpoint());
        let max_ticks = self.duration_to_ticks_min1(timeout);
        self.wait_for_condition(timeout, &format!("{a:?} dies"), |s| match a {
            ActorRef::Seat(seat) => {
                !s.is_alive(seat)
                    || (!s.known_entities_of_seat(seat.index(), seat).is_empty()
                        && s.events_for(seat).since(mark).deaths().of_seat(seat).any())
            }
            ActorRef::Unit(u) => {
                s.try_unit_view(u).is_none_or(|v| v.hp <= 0)
                    || s.events_for(u.controller())
                        .since(mark)
                        .deaths()
                        .of_unit(u.id())
                        .any()
            }
        });
        if let Some(name) = self.resolve_actor_rec_name(a) {
            self.record_causal_wait(
                tick_before,
                self.current_tick(),
                WaitEventIr::Death { actor: name },
                max_ticks,
            );
        } else {
            self.note_raw_read(|| "unmapped causal wait".into());
        }
    }

    #[track_caller]
    pub fn wait_status(&mut self, actor: impl IntoActor, flag: u32) {
        self.wait_for_status(actor, flag, DEFAULT_WAIT);
    }

    #[track_caller]
    pub fn wait_for_status(&mut self, actor: impl IntoActor, flag: u32, timeout: Duration) {
        self.wait_status_inner(actor, flag, true, timeout);
    }

    #[track_caller]
    pub fn wait_status_end(&mut self, actor: impl IntoActor, flag: u32) {
        self.wait_for_status_end(actor, flag, DEFAULT_WAIT);
    }

    #[track_caller]
    pub fn wait_for_status_end(&mut self, actor: impl IntoActor, flag: u32, timeout: Duration) {
        self.wait_status_inner(actor, flag, false, timeout);
    }

    #[track_caller]
    fn wait_status_inner(
        &mut self,
        actor: impl IntoActor,
        flag: u32,
        expected: bool,
        timeout: Duration,
    ) {
        let tick_before = self.current_tick();
        let a = actor.into_actor();
        let max_ticks = self.duration_to_ticks_min1(timeout);
        let verb = if expected { "gains" } else { "loses" };
        let desc = format!(
            "{a:?} {verb} {:?}",
            status_names(StatusFlags { bits: flag })
        );
        self.wait_for_condition(timeout, &desc, |s| {
            let has = s.try_actor_view(a).is_some_and(|u| u.has_status(flag));
            has == expected
        });
        if let (Some(name), Some(ir_flag)) =
            (self.resolve_actor_rec_name(a), status_flag_from_bit(flag))
        {
            self.record_causal_wait(
                tick_before,
                self.current_tick(),
                WaitEventIr::Status {
                    actor: name,
                    flag: ir_flag,
                    expected,
                },
                max_ticks,
            );
        } else {
            self.note_raw_read(|| "unmapped causal wait".into());
        }
    }

    #[track_caller]
    pub fn wait_effect(&mut self, actor: impl IntoActor, eff: EffectId) {
        self.wait_for_effect(actor, eff, DEFAULT_WAIT);
    }

    #[track_caller]
    pub fn wait_for_effect(&mut self, actor: impl IntoActor, eff: EffectId, timeout: Duration) {
        self.wait_effect_inner(actor, eff, true, timeout);
    }

    #[track_caller]
    pub fn wait_effect_end(&mut self, actor: impl IntoActor, eff: EffectId) {
        self.wait_for_effect_end(actor, eff, DEFAULT_WAIT);
    }

    #[track_caller]
    pub fn wait_for_effect_end(&mut self, actor: impl IntoActor, eff: EffectId, timeout: Duration) {
        self.wait_effect_inner(actor, eff, false, timeout);
    }

    #[track_caller]
    fn wait_effect_inner(
        &mut self,
        actor: impl IntoActor,
        eff: EffectId,
        expected: bool,
        timeout: Duration,
    ) {
        let tick_before = self.current_tick();
        let a = actor.into_actor();
        let max_ticks = self.duration_to_ticks_min1(timeout);
        let verb = if expected { "gains" } else { "loses" };
        let desc = format!("{a:?} {verb} {eff:?}");
        self.wait_for_condition(timeout, &desc, |s| {
            let has = s.try_actor_view(a).is_some_and(|u| u.has_effect(eff));
            has == expected
        });
        if let (Some(name), Some(effect_key)) = (
            self.resolve_actor_rec_name(a),
            crate::vscript::catalog::effect_key(eff),
        ) {
            self.record_causal_wait(
                tick_before,
                self.current_tick(),
                WaitEventIr::Effect {
                    actor: name,
                    effect_key: effect_key.to_string(),
                    expected,
                },
                max_ticks,
            );
        } else {
            self.note_raw_read(|| "unmapped causal wait".into());
        }
    }

    #[track_caller]
    pub fn wait_spawn(
        &mut self,
        viewer: SeatHandle,
        desc: &str,
        pred: impl Fn(&UnitView) -> bool,
    ) -> UnitHandle {
        self.wait_spawn_within(viewer, DEFAULT_WAIT, desc, pred)
    }
    #[track_caller]
    pub fn wait_spawn_within(
        &mut self,
        viewer: SeatHandle,
        timeout: Duration,
        desc: &str,
        pred: impl Fn(&UnitView) -> bool,
    ) -> UnitHandle {
        self.wait_until(timeout, desc, |s| s.find_unit(viewer, &pred).is_some());
        self.find_unit(viewer, pred).expect("spawned unit visible")
    }

    #[track_caller]
    pub fn wait_summons(
        &mut self,
        owner: SeatHandle,
        inflictor: impl IntoInflictor,
        min_count: usize,
    ) -> Vec<UnitHandle> {
        self.wait_summons_within(owner, inflictor, min_count, DEFAULT_WAIT)
    }
    /// Finds a real owned summon and records its identity for native/VScript assertions.
    #[track_caller]
    pub fn summoned(
        &mut self,
        owner: SeatHandle,
        ability: AbilityId,
        unit_key: &str,
        ordinal: u8,
    ) -> UnitHandle {
        let index = usize::from(ordinal);
        let unit = {
            let depth = Rc::clone(&self.suppress_depth);
            depth.set(depth.get().saturating_add(1));
            let _g = SuppressGuard::new(&depth);
            self.wait_summons(owner, ability, index + 1)[index]
        };
        match crate::vscript::catalog::ability_key(ability) {
            Some(ability_key) => {
                if !self.is_recording_suppressed()
                    && let Some(rec) = &self.recorder
                    && let Ok(mut r) = rec.try_borrow_mut()
                {
                    r.record_bind_summon(
                        self.current_tick(),
                        owner.index(),
                        unit.id,
                        ability_key,
                        unit_key,
                        ordinal,
                    );
                }
            }
            None => self.mark_export_unsupported(format!(
                "binds summon `{unit_key}` of {ability:?}, which has no Dota ability key"
            )),
        }
        unit
    }

    /// Finds an owned summon matching Dota unit template `unit_key` and records its identity for
    /// native and VScript assertions (works for both ability and item summons, e.g. Book of the Dead).
    #[track_caller]
    pub fn summoned_by_template(
        &mut self,
        owner: SeatHandle,
        unit_key: &str,
        ordinal: u8,
    ) -> UnitHandle {
        let player = self
            .own_player_view(owner.index())
            .expect("dotaoss_testkit: own PlayerView");
        let (slot, hero) = (player.slot, player.unit);
        let index = usize::from(ordinal);
        // A copy of the hero shares its template, and the hero itself is no summon of its own.
        let pred = |u: &UnitView| {
            u.owner == Some(slot)
                && Some(u.id) != hero
                && u.hp > 0
                && u.template.and_then(dotaoss_proto::UnitTemplateId::key) == Some(unit_key)
        };
        let unit = {
            let depth = Rc::clone(&self.suppress_depth);
            depth.set(depth.get().saturating_add(1));
            let _g = SuppressGuard::new(&depth);
            self.wait_until(
                DEFAULT_WAIT,
                &format!("seat {} summon `{unit_key}` #{ordinal}", owner.seat),
                |s| s.find_units(owner, pred).len() > index,
            );
            self.find_units(owner, pred)[index]
        };
        if !self.is_recording_suppressed()
            && let Some(rec) = &self.recorder
            && let Ok(mut r) = rec.try_borrow_mut()
        {
            r.record_bind_summon(
                self.current_tick(),
                owner.index(),
                unit.id,
                "",
                unit_key,
                ordinal,
            );
        }
        unit
    }

    /// Bind an existing illusion of this hero in both simulations.
    #[track_caller]
    pub fn illusion(&self, owner: SeatHandle, ordinal: u8) -> UnitHandle {
        // `illusions_of` binds each illusion for the export by its order of creation.
        self.illusions_of(owner)[usize::from(ordinal)]
    }

    /// Waits for health loss relative to a recorded snapshot, independent of raw HP scale.
    #[track_caller]
    pub fn wait_health_decrease(&mut self, actor: impl IntoActor, baseline: Observed<i32>) {
        let actor = actor.into_actor();
        let before = self.current_tick();
        self.wait_until(DEFAULT_WAIT, "health decreases", |server| {
            server.try_actor_view(actor).map_or(0, |u| u.hp) < baseline.value()
        });
        if let (Some(name), Some(checkpoint)) = (
            self.resolve_actor_rec_name(actor),
            baseline.hp_checkpoint_label(),
        ) {
            self.record_causal_wait(
                before,
                self.current_tick(),
                WaitEventIr::HealthDecreased {
                    actor: name,
                    from_checkpoint: checkpoint,
                },
                self.duration_to_ticks_min1(DEFAULT_WAIT),
            );
        } else {
            self.mark_export_unsupported(
                "health wait needs a recorded actor HP snapshot".to_string(),
            );
        }
    }

    fn mark_export_unsupported(&self, what: String) {
        if let Some(rec) = &self.recorder
            && let Ok(mut r) = rec.try_borrow_mut()
        {
            r.mark_unsupported(UnsupportedReason::Other(what));
        }
    }

    #[track_caller]
    pub fn wait_summons_within(
        &mut self,
        owner: SeatHandle,
        inflictor: impl IntoInflictor,
        min_count: usize,
        timeout: Duration,
    ) -> Vec<UnitHandle> {
        let slot = self
            .own_player_view(owner.index())
            .expect("dotaoss_testkit: own PlayerView")
            .slot;
        let inf = inflictor.resolve_inflictor();
        let pred = |u: &UnitView| u.owner == Some(slot) && u.summoned_by == Some(inf) && u.hp > 0;
        self.wait_until(
            timeout,
            &format!("seat {} >= {min_count} summons from {inf:?}", owner.seat),
            |s| s.find_units(owner, pred).len() >= min_count,
        );
        self.find_units(owner, pred)
    }

    #[track_caller]
    pub fn wait_event(
        &mut self,
        viewer: SeatHandle,
        mark: Checkpoint,
        desc: &str,
        pred: impl Fn(&EventKind) -> bool,
    ) -> DeliveredEvent {
        self.wait_event_within(viewer, mark, DEFAULT_WAIT, desc, pred)
    }
    #[track_caller]
    pub fn wait_event_within(
        &mut self,
        viewer: SeatHandle,
        mark: Checkpoint,
        timeout: Duration,
        desc: &str,
        pred: impl Fn(&EventKind) -> bool,
    ) -> DeliveredEvent {
        self.wait_until(timeout, desc, |s| {
            s.events_for(viewer).since(mark).find(&pred).is_some()
        });
        self.events_for(viewer)
            .since(mark)
            .find(pred)
            .expect("matched event")
            .clone()
    }

    #[track_caller]
    pub fn wait_for_damage_on(
        &mut self,
        viewer: SeatHandle,
        victim: SeatHandle,
        timeout: Duration,
    ) {
        let tick_before = self.current_tick();
        let mark = self.checkpoint();
        let max_ticks = self.duration_to_ticks_min1(timeout);
        self.wait_for_condition(
            timeout,
            &format!(
                "seat {} observes damage on seat {}",
                viewer.seat, victim.seat
            ),
            |s| {
                !s.known_entities_of_seat(viewer.index(), victim).is_empty()
                    && s.events_for(viewer).since(mark).damaged(victim).any()
            },
        );
        if let Some(name) = self.resolve_actor_rec_name(ActorRef::Seat(victim)) {
            self.record_causal_wait(
                tick_before,
                self.current_tick(),
                WaitEventIr::Damage {
                    victim: name,
                    inflictor: None,
                },
                max_ticks,
            );
        } else {
            self.note_raw_read(|| "unmapped causal wait".into());
        }
    }

    #[track_caller]
    pub fn assert_stays(
        &mut self,
        duration: Duration,
        desc: &str,
        mut pred: impl FnMut(&TestServer) -> bool,
    ) {
        assert!(
            pred(self),
            "dotaoss_testkit: assert_stays failed immediately: {desc}"
        );
        for _ in 0..self.duration_to_ticks_min1(duration) {
            self.step_ticks(1);
            assert!(
                pred(self),
                "dotaoss_testkit: assert_stays failed during window: {desc}"
            );
        }
    }

    // --- Diagnostic State Expectations ---

    #[track_caller]
    fn expect_unit(&self, actor: impl IntoActor, ok: bool, msg: &str) {
        if !ok {
            let u = self.actor_view(actor);
            panic!(
                "dotaoss_testkit: {:?} {msg}\n{}",
                actor.into_actor(),
                format_unit_summary(u.as_view())
            );
        }
    }
    #[track_caller]
    pub fn expect_effect(&self, actor: impl IntoActor, eff: EffectId) {
        self.observe(actor).has_effect(eff).assert_true();
    }
    #[track_caller]
    pub fn expect_no_effect(&self, actor: impl IntoActor, eff: EffectId) {
        self.observe(actor).has_effect(eff).assert_false();
    }
    #[track_caller]
    pub fn expect_status(&self, actor: impl IntoActor, flag: u32) {
        self.observe(actor).status(flag).assert_true();
    }
    #[track_caller]
    pub fn expect_no_status(&self, actor: impl IntoActor, flag: u32) {
        self.observe(actor).status(flag).assert_false();
    }
    #[track_caller]
    pub fn expect_damaged_by(
        &self,
        viewer: SeatHandle,
        mark: Checkpoint,
        victim: impl IntoActor,
        inf: impl IntoInflictor,
    ) {
        self.events_for(viewer)
            .since(mark)
            .damaged(victim)
            .by(inf)
            .positive()
            .assert_any();
    }
    #[track_caller]
    pub fn expect_no_damage(&self, viewer: SeatHandle, mark: Checkpoint, victim: impl IntoActor) {
        self.events_for(viewer)
            .since(mark)
            .damaged(victim)
            .positive()
            .assert_none();
    }
    #[track_caller]
    pub fn expect_cooldown(&self, actor: impl IntoActor, ability: AbilityId) {
        let ok = self.actor_view(actor).ability_cooldown_remaining(ability) > Duration::ZERO;
        self.expect_unit(
            actor,
            ok,
            &format!("expected ability {ability:?} on cooldown"),
        );
    }

    // --- Match-Global Cheats ---

    #[track_caller]
    pub fn world_cheat(&mut self, cheat: Cheat) {
        self.cheat_raw(0, None, cheat);
    }
    #[track_caller]
    pub fn create_creeps(&mut self, seat: SeatHandle, enemy: bool, at: Vec2) {
        self.cheat_raw(seat.index(), None, Cheat::CreateCreeps { enemy, at });
    }
    world_cheats!(
        start_game() => Cheat::StartGame,
        set_game_time(seconds: u32) => Cheat::SetGameTime { seconds: dotaoss_proto::CheatGameTime::new(seconds).expect("game time within bounds") },
        time_of_day(night: bool) => Cheat::TimeOfDay { night },
        all_vision(on: bool) => Cheat::AllVision { on },
        spawn_neutrals() => Cheat::SpawnNeutrals,
        spawn_creeps() => Cheat::SpawnCreeps,
        kill_creeps(which: CreepSide) => Cheat::KillCreeps { which },
        spawn_rune(kind: RuneKind, at: Vec2) => Cheat::SpawnRune { kind, at },
        wtf(on: bool) => Cheat::Wtf { on },
        level_bots(count: u8) => Cheat::LevelBots { count },
        demo_towers(on: bool) => Cheat::DemoTowers { on },
        demo_creeps(on: bool) => Cheat::DemoCreeps { on },
    );

    // --- Actor & View Accessors ---

    pub fn hero(&mut self, seat: SeatHandle) -> ActorCmd<'_> {
        ActorCmd::for_seat(self, seat)
    }
    pub fn unit(&mut self, unit: UnitHandle) -> ActorCmd<'_> {
        ActorCmd::for_unit(self, unit)
    }
    pub fn actor(&mut self, actor: impl IntoActor) -> ActorCmd<'_> {
        match actor.into_actor() {
            ActorRef::Seat(s) => self.hero(s),
            ActorRef::Unit(u) => self.unit(u),
        }
    }
    #[track_caller]
    #[must_use]
    pub fn try_actor_view(&self, actor: impl IntoActor) -> Option<UnitSnap<'_>> {
        match actor.into_actor() {
            ActorRef::Seat(s) => Some(*self.try_view(s)?),
            ActorRef::Unit(u) => self.try_unit_view(u),
        }
    }
    #[track_caller]
    #[must_use]
    pub fn actor_view(&self, actor: impl IntoActor) -> UnitSnap<'_> {
        match actor.into_actor() {
            ActorRef::Seat(s) => *self.view(s),
            ActorRef::Unit(u) => self.unit_view(u),
        }
    }
    #[track_caller]
    #[must_use]
    pub fn try_view(&self, seat: SeatHandle) -> Option<HeroSnap<'_>> {
        let by_test = self.note_raw_read(|| format!("view of seat {}", seat.seat));
        let raw = self.own_hero_view(seat.index())?;
        let tick = self.current_tick();
        let actor_id = ActorRecId::Seat(seat.seat);
        let rec_ctx = self.recorder.as_ref().map(|recorder| {
            if by_test
                && !self.is_recording_suppressed()
                && let Ok(mut r) = recorder.try_borrow_mut()
            {
                r.record_unit_view_read(tick, actor_id, raw);
            }
            UnitRecCtx {
                recorder,
                suppress: &self.suppress_depth,
                actor: actor_id,
                tick,
            }
        });
        Some(HeroSnap::new(
            raw,
            self.raw_view(seat.index()),
            seat,
            self.tick_rate(),
            rec_ctx,
        ))
    }
    #[must_use]
    pub fn is_alive(&self, seat: SeatHandle) -> bool {
        let alive = self.own_hero_view(seat.index()).is_some();
        if !self.is_recording_suppressed()
            && let Some(rec) = &self.recorder
            && let Ok(mut r) = rec.try_borrow_mut()
        {
            r.record_alive_check(self.current_tick(), seat, alive);
        }
        alive
    }
    #[must_use]
    #[track_caller]
    pub fn entity_of(&self, viewer: SeatHandle, target: SeatHandle) -> Option<EntityId> {
        self.note_raw_read(|| "entity visibility".into());
        self.try_resolve_seat_entity(viewer.index(), target)
    }
    #[must_use]
    #[track_caller]
    pub fn courier(&self, seat: SeatHandle) -> Option<UnitHandle> {
        self.note_raw_read(|| "courier".into());
        Some(UnitHandle::new(
            seat,
            self.sessions[seat.index()].own_courier()?.id,
            false,
        ))
    }
    #[track_caller]
    #[must_use]
    pub fn unit_handle(&self, controller: SeatHandle, id: EntityId) -> UnitHandle {
        self.note_raw_read(|| "unit handle".into());
        assert!(
            self.raw_view(controller.index()).unit(id).is_some(),
            "dotaoss_testkit: entity {id:?} not visible to seat {} at t={}",
            controller.seat,
            format_duration(self.game_time())
        );
        UnitHandle::new(controller, id, false)
    }
    #[must_use]
    #[track_caller]
    pub fn find_unit(
        &self,
        viewer: SeatHandle,
        pred: impl Fn(&UnitView) -> bool,
    ) -> Option<UnitHandle> {
        self.note_raw_read(|| "unit search".into());
        let id = self
            .raw_view(viewer.index())
            .units
            .iter()
            .find(|u| pred(u))?
            .id;
        Some(UnitHandle::new(viewer, id, false))
    }
    #[track_caller]
    #[must_use]
    pub fn require_unit(&self, viewer: SeatHandle, pred: impl Fn(&UnitView) -> bool) -> UnitHandle {
        self.find_unit(viewer, pred).unwrap_or_else(|| {
            panic!(
                "dotaoss_testkit: no unit matched predicate for seat {} at t={}",
                viewer.seat,
                format_duration(self.game_time())
            )
        })
    }
    #[must_use]
    #[track_caller]
    pub fn find_units(
        &self,
        viewer: SeatHandle,
        pred: impl Fn(&UnitView) -> bool,
    ) -> Vec<UnitHandle> {
        self.note_raw_read(|| "units search".into());
        self.raw_view(viewer.index())
            .units
            .iter()
            .filter(|u| pred(u))
            .map(|u| UnitHandle::new(viewer, u.id, false))
            .collect()
    }
    #[track_caller]
    #[must_use]
    pub fn controlled_with_ability(
        &self,
        controller: SeatHandle,
        ability: AbilityId,
    ) -> UnitHandle {
        let owner = SlotId::new(controller.seat).expect("seat slot");
        self.require_unit(controller, |u| {
            u.owner == Some(owner) && u.abilities.iter().any(|r| r.id == ability)
        })
    }
    #[track_caller]
    #[must_use]
    pub fn view(&self, seat: SeatHandle) -> HeroSnap<'_> {
        self.try_view(seat).unwrap_or_else(|| {
            panic!(
                "dotaoss_testkit: seat {} ({:?}) has no standing hero at t={}",
                seat.seat,
                seat.hero,
                format_duration(self.game_time())
            )
        })
    }
    #[track_caller]
    #[must_use]
    pub fn try_unit_view(&self, unit: UnitHandle) -> Option<UnitSnap<'_>> {
        self.try_unit_view_for(unit.controller, unit)
    }
    #[track_caller]
    #[must_use]
    pub fn try_unit_view_for(&self, viewer: SeatHandle, unit: UnitHandle) -> Option<UnitSnap<'_>> {
        let idx = viewer.index();
        let by_test = self.note_raw_read(|| format!("view of unit {:?}", unit.id()));
        let id = self.try_resolve_unit_entity(idx, unit)?;
        let raw = self.raw_view(idx).unit(id)?;
        let rec_ctx = self.recorder.as_ref().and_then(|recorder| {
            let actor_id = recorder.try_borrow().ok()?.unit_rec_id(unit.id())?;
            let tick = self.current_tick();
            if by_test
                && !self.is_recording_suppressed()
                && let Ok(mut r) = recorder.try_borrow_mut()
            {
                r.record_unit_view_read(tick, actor_id, raw);
            }
            Some(UnitRecCtx {
                recorder,
                suppress: &self.suppress_depth,
                actor: actor_id,
                tick,
            })
        });
        Some(UnitSnap::with_rec(raw, self.tick_rate(), rec_ctx))
    }
    #[track_caller]
    #[must_use]
    pub fn unit_view(&self, unit: UnitHandle) -> UnitSnap<'_> {
        let (viewer, id) = (
            unit.controller.index(),
            self.resolve_unit_entity(unit.controller.index(), unit),
        );
        let view = self.raw_view(viewer).unit(id).unwrap_or_else(|| {
            panic!(
                "dotaoss_testkit: unit {id:?} not visible to seat {viewer} at t={}",
                format_duration(self.game_time())
            )
        });
        let by_test = self.note_raw_read(|| format!("view of unit {:?}", unit.id()));
        let rec_ctx = self.recorder.as_ref().and_then(|recorder| {
            let actor_id = recorder.try_borrow().ok()?.unit_rec_id(unit.id())?;
            let tick = self.current_tick();
            if by_test
                && !self.is_recording_suppressed()
                && let Ok(mut r) = recorder.try_borrow_mut()
            {
                r.record_unit_view_read(tick, actor_id, view);
            }
            Some(UnitRecCtx {
                recorder,
                suppress: &self.suppress_depth,
                actor: actor_id,
                tick,
            })
        });
        UnitSnap::with_rec(view, self.tick_rate(), rec_ctx)
    }
    fn fixed_respawn_ticks(&self) -> Option<dotaoss_proto::Ticks> {
        match &self.match_start {
            ServerMsg::MatchStart { info } => info.rules.fixed_respawn_ticks,
            _ => None,
        }
    }
    #[track_caller]
    #[must_use]
    pub fn view_of(&self, seat: SeatHandle) -> TeamView<'_> {
        self.note_raw_read(|| format!("world view of seat {}", seat.seat));
        TeamView::with_fixed_respawn(
            self.raw_view(seat.index()),
            self.tick_rate(),
            self.fixed_respawn_ticks(),
        )
    }
    #[track_caller]
    #[must_use]
    pub fn player(&self, seat: SeatHandle) -> PlayerSnap<'_> {
        self.note_raw_read(|| format!("player state of seat {}", seat.seat));
        PlayerSnap::new(
            self.own_player_view(seat.index()).expect("own PlayerView"),
            self.raw_view(seat.index()).tick,
            self.tick_rate(),
            self.fixed_respawn_ticks(),
        )
    }
    #[track_caller]
    #[must_use]
    pub fn events_for(&self, seat: SeatHandle) -> EventLog<'_> {
        self.note_raw_read(|| format!("event log of seat {}", seat.seat));
        EventLog::new(self, seat)
    }

    // --- Neutral, Created-Hero & Tree Staging ---

    #[track_caller]
    pub fn spawn_camp_neutral(
        &mut self,
        controller: SeatHandle,
        kind: NeutralKind,
    ) -> (UnitHandle, Vec2) {
        if let Some(rec) = &self.recorder
            && let Ok(mut r) = rec.try_borrow_mut()
        {
            r.mark_unsupported(UnsupportedReason::NeutralCampRandomDraw);
        }
        let target_id = kind.id();
        for _ in 0..8 {
            self.spawn_neutrals();
            if let Some(h) = self.find_unit(controller, |u| u.neutral_creep == Some(target_id)) {
                return (h, self.unit_view(h).pos);
            }
            if let Some(h) = self
                .spectator
                .is_some()
                .then(|| self.full_unit(controller, |u| u.neutral_creep == Some(target_id)))
                .flatten()
            {
                let pos = self
                    .spectator_view()
                    .unit(h.id())
                    .expect("spectator unit")
                    .pos;
                return (h, pos);
            }
            self.kill_creeps(CreepSide::Neutral);
        }
        panic!(
            "dotaoss_testkit: no visible neutral camp spawned {kind:?} within 8 draws at t={}",
            format_duration(self.game_time())
        );
    }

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
        self.find_unit(controller, |u| {
            u.hero == Some(hero) && !before.contains(&u.id)
        })
        .unwrap_or_else(|| {
            panic!("dotaoss_testkit: created hero {hero:?} not visible to seat {idx}")
        })
    }

    #[track_caller]
    pub fn plant_tree(&mut self, seat: SeatHandle, at: Vec2) {
        self.cheat_raw(seat.index(), None, Cheat::PlantTree { at });
    }

    // --- Wire Order-Legality Parity ---

    #[track_caller]
    pub fn server_admission(
        &self,
        seat: SeatHandle,
        unit: Option<EntityId>,
        order: Order,
        queue: QueueMode,
    ) -> Result<(), RejectReason> {
        self.note_raw_read(|| "server admission probe".into());
        let idx = seat.index();
        let mut cloned = self.sessions[idx].clone();
        let outgoing = cloned.issue_recorded(RecordedOrder::Unit { unit, order, queue });
        let (seq, single) = (outgoing.seq, [outgoing]);
        let mut batches: Vec<&[OutgoingOrder]> = vec![&[]; self.seat_count()];
        batches[idx] = &single;
        let streams = self
            .local
            .clone()
            .step(&batches)
            .expect("dotaoss_testkit: LocalMatch::step failed");
        match streams[idx].iter().find_map(|m| match *m {
            ServerMsg::OrderRejected { seq: g, reason } if g == seq => Some(reason),
            _ => None,
        }) {
            Some(reason) => Err(reason),
            None => Ok(()),
        }
    }

    #[cfg(feature = "parity")]
    #[track_caller]
    pub fn order_parity(
        &self,
        seat: SeatHandle,
        unit: Option<EntityId>,
        order: Order,
        queue: QueueMode,
    ) -> (Result<Verdict, String>, Result<(), RejectReason>) {
        let idx = seat.index();
        let verdict = self.sessions[idx]
            .session()
            .admission_facts()
            .expect("Facts")
            .admit(unit, order, queue);
        let admitted = self.server_admission(seat, unit, order, queue);
        let bad = match verdict {
            Verdict::Legal if admitted.is_err() => Some("Verdict::Legal but wire rejected"),
            Verdict::Illegal(_) if admitted.is_ok() => Some("Verdict::Illegal but wire accepted"),
            _ => None,
        };
        let checked = bad.map_or(Ok(verdict), |said| {
            Err(format!("seat {idx} unit {unit:?} order {order:?} queue={queue:?}: client {verdict:?}, {said}: {admitted:?}"))
        });
        (checked, admitted)
    }

    #[cfg(feature = "parity")]
    #[track_caller]
    pub fn assert_order_parity(
        &self,
        seat: SeatHandle,
        unit: Option<EntityId>,
        order: Order,
    ) -> Verdict {
        self.assert_order_parity_queued(seat, unit, order, QueueMode::Now)
    }

    #[cfg(feature = "parity")]
    #[track_caller]
    pub fn assert_order_parity_queued(
        &self,
        seat: SeatHandle,
        unit: Option<EntityId>,
        order: Order,
        queue: QueueMode,
    ) -> Verdict {
        self.order_parity(seat, unit, order, queue)
            .0
            .unwrap_or_else(|c| panic!("{c}"))
    }

    #[cfg(feature = "parity")]
    #[track_caller]
    pub fn assert_exact_parity(
        &self,
        seat: SeatHandle,
        unit: Option<EntityId>,
        order: Order,
        queue: QueueMode,
    ) -> Verdict {
        let (checked, admitted) = self.order_parity(seat, unit, order, queue);
        let verdict = checked.unwrap_or_else(|c| panic!("{c}"));
        assert_eq!(
            verdict,
            Verdict::from(admitted),
            "seat {} unit {unit:?} order {order:?} queue={queue:?}: client {verdict:?}, wire {admitted:?}",
            seat.seat
        );
        verdict
    }

    #[cfg(feature = "parity")]
    #[track_caller]
    pub fn server_seat_admission(
        &self,
        seat: SeatHandle,
        order: SeatOrder,
    ) -> Result<(), RejectReason> {
        self.note_raw_read(|| "server admission probe".into());
        let idx = seat.index();
        let mut cloned = self.sessions[idx].clone();
        let outgoing = cloned.issue_recorded(RecordedOrder::Seat(order));
        let (seq, single) = (outgoing.seq, [outgoing]);
        let mut batches: Vec<&[OutgoingOrder]> = vec![&[]; self.seat_count()];
        batches[idx] = &single;
        let streams = self
            .local
            .clone()
            .step(&batches)
            .expect("dotaoss_testkit: LocalMatch::step failed");
        match streams[idx].iter().find_map(|m| match *m {
            ServerMsg::OrderRejected { seq: g, reason } if g == seq => Some(reason),
            _ => None,
        }) {
            Some(reason) => Err(reason),
            None => Ok(()),
        }
    }

    #[cfg(feature = "parity")]
    #[track_caller]
    pub fn assert_seat_order_parity(&self, seat: SeatHandle, order: SeatOrder) -> Verdict {
        let idx = seat.index();
        let verdict = self.sessions[idx]
            .session()
            .admission_facts()
            .expect("Facts")
            .admit_seat(order);
        let admitted = self.server_seat_admission(seat, order);
        match (verdict, admitted) {
            (Verdict::Unknown(_), _) => {}
            _ => assert_eq!(
                verdict,
                Verdict::from(admitted),
                "seat {} seat_order {order:?}: client {verdict:?}, wire {admitted:?}",
                seat.seat
            ),
        }
        verdict
    }

    #[cfg(feature = "parity")]
    #[track_caller]
    pub fn assert_exact_seat_parity(&self, seat: SeatHandle, order: SeatOrder) -> Verdict {
        let idx = seat.index();
        let verdict = self.sessions[idx]
            .session()
            .admission_facts()
            .expect("Facts")
            .admit_seat(order);
        let admitted = self.server_seat_admission(seat, order);
        assert_eq!(
            verdict,
            Verdict::from(admitted),
            "seat {} seat_order {order:?}: client {verdict:?}, wire {admitted:?}",
            seat.seat
        );
        verdict
    }

    #[cfg(feature = "parity")]
    #[track_caller]
    pub fn server_cheat_admission(
        &self,
        seat: SeatHandle,
        unit: Option<EntityId>,
        cheat: Cheat,
    ) -> Result<(), RejectReason> {
        self.note_raw_read(|| "server admission probe".into());
        let idx = seat.index();
        let mut cloned = self.sessions[idx].clone();
        let outgoing = cloned.issue_recorded(RecordedOrder::Cheat {
            unit,
            cheat: Box::new(cheat),
        });
        let (seq, single) = (outgoing.seq, [outgoing]);
        let mut batches: Vec<&[OutgoingOrder]> = vec![&[]; self.seat_count()];
        batches[idx] = &single;
        let streams = self
            .local
            .clone()
            .step(&batches)
            .expect("dotaoss_testkit: LocalMatch::step failed");
        match streams[idx].iter().find_map(|m| match *m {
            ServerMsg::OrderRejected { seq: g, reason } if g == seq => Some(reason),
            _ => None,
        }) {
            Some(reason) => Err(reason),
            None => Ok(()),
        }
    }

    #[cfg(feature = "parity")]
    #[track_caller]
    pub fn assert_cheat_parity(
        &self,
        seat: SeatHandle,
        unit: Option<EntityId>,
        cheat: Cheat,
    ) -> Verdict {
        let idx = seat.index();
        let verdict = self.sessions[idx]
            .session()
            .admission_facts()
            .expect("Facts")
            .admit_cheat(unit, &cheat);
        let admitted = self.server_cheat_admission(seat, unit, cheat);
        match (verdict, admitted) {
            (Verdict::Unknown(_), _) => {}
            _ => assert_eq!(
                verdict,
                Verdict::from(admitted),
                "seat {} unit {unit:?} cheat {cheat:?}: client {verdict:?}, wire {admitted:?}",
                seat.seat
            ),
        }
        verdict
    }

    #[cfg(feature = "parity")]
    #[track_caller]
    pub fn assert_exact_cheat_parity(
        &self,
        seat: SeatHandle,
        unit: Option<EntityId>,
        cheat: Cheat,
    ) -> Verdict {
        let idx = seat.index();
        let verdict = self.sessions[idx]
            .session()
            .admission_facts()
            .expect("Facts")
            .admit_cheat(unit, &cheat);
        let admitted = self.server_cheat_admission(seat, unit, cheat);
        assert_eq!(
            verdict,
            Verdict::from(admitted),
            "seat {} unit {unit:?} cheat {cheat:?}: client {verdict:?}, wire {admitted:?}",
            seat.seat
        );
        verdict
    }

    // --- crate-internal plumbing ---

    #[must_use]
    pub fn tick_rate(&self) -> TickRate {
        self.schedule.tick_rate()
    }
    pub(crate) fn current_tick(&self) -> u32 {
        self.raw_view(0).tick.index()
    }
    pub(crate) fn current_seq(&self) -> EventSeq {
        EventSeq(self.next_event_seq)
    }
    pub(crate) fn duration_to_ticks_ceil(&self, d: Duration) -> u32 {
        duration_to_ticks_ceil(d, self.tick_rate())
    }
    #[track_caller]
    pub(crate) fn duration_to_ticks_min1(&self, d: Duration) -> u32 {
        duration_to_ticks_min1(d, self.tick_rate())
    }
    #[track_caller]
    pub(crate) fn step_ticks(&mut self, ticks: u32) {
        let empty: Vec<&[OutgoingOrder]> = vec![&[]; self.seat_count()];
        for _ in 0..ticks {
            self.step_orders(&empty);
        }
    }
    #[cfg(feature = "parity")]
    pub(crate) fn first_seat_on(&self, team: Team) -> Option<usize> {
        self.seats.iter().position(|s| s.team == team)
    }
    pub(crate) fn raw_view(&self, seat: usize) -> &WorldView {
        self.sessions[seat].current().expect("seat snapshot")
    }
    pub(crate) fn own_player_view(&self, seat: usize) -> Option<&PlayerView> {
        self.sessions[seat].own_player()
    }
    pub(crate) fn own_hero_view(&self, seat: usize) -> Option<&UnitView> {
        self.sessions[seat].own_hero()
    }
    pub(crate) fn own_attribute_bonus(&self, seat: usize) -> u8 {
        let slot = SlotId::new(seat as u8).expect("seat slot");
        self.sessions[seat]
            .current()
            .and_then(|v| {
                v.talents
                    .iter()
                    .find(|t| t.slot == slot)
                    .map(|t| t.attribute_bonus)
            })
            .unwrap_or(0)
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
        view.unit(view.player(SlotId::new(target.seat)?)?.unit?)
            .map(|u| u.id)
    }

    #[track_caller]
    pub(crate) fn resolve_seat_entity(&self, viewer: usize, target: SeatHandle) -> EntityId {
        self.try_resolve_seat_entity(viewer, target)
            .unwrap_or_else(|| {
                let msg = if self.is_alive(target) {
                    format!(
                        "seat {viewer} cannot see seat {} ({:?}) in fog or disguise",
                        target.seat, target.hero
                    )
                } else {
                    format!(
                        "seat {} ({:?}) has no standing hero",
                        target.seat, target.hero
                    )
                };
                self.fail_diag(
                    &msg,
                    Some(viewer),
                    None,
                    self.current_seq(),
                    self.game_time(),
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
        let vv = self.raw_view(viewer);
        if src.kind == UnitKind::Hero
            && !src.is_illusion
            && let Some(id) = src.owner.and_then(|o| vv.player(o)?.unit)
            && vv.unit(id).is_some_and(|u| u.pos == src.pos)
        {
            return Some(id);
        }
        let strict = |u: &UnitView| {
            (
                u.pos,
                u.kind,
                u.team,
                u.neutral_creep,
                u.hero,
                u.is_illusion,
                u.max_hp,
                u.hp,
                u.facing,
                u.level,
                u.summoned_by,
            )
        };
        let loose = |u: &UnitView| (u.pos, u.kind, u.team, u.neutral_creep, u.max_hp, u.hp);
        vv.units
            .iter()
            .find(|u| strict(u) == strict(src))
            .or_else(|| vv.units.iter().find(|u| loose(u) == loose(src)))
            .map(|u| u.id)
    }

    #[track_caller]
    pub(crate) fn resolve_unit_entity(&self, viewer: usize, unit: UnitHandle) -> EntityId {
        self.try_resolve_unit_entity(viewer, unit)
            .unwrap_or_else(|| {
                self.fail_diag(
                    &format!(
                        "seat {viewer} cannot see unit {:?} (controller seat {}) in fog",
                        unit.id, unit.controller.seat
                    ),
                    Some(viewer),
                    None,
                    self.current_seq(),
                    self.game_time(),
                )
            })
    }

    pub(crate) fn issue_raw(
        &mut self,
        seat: usize,
        unit: Option<EntityId>,
        order: Order,
        queue: QueueMode,
    ) -> Vec<RejectReason> {
        self.issue_recorded_impl(seat, RecordedOrder::Unit { unit, order, queue }, true)
    }

    pub(crate) fn issue_seat_raw(&mut self, seat: usize, order: SeatOrder) -> Vec<RejectReason> {
        self.issue_recorded_impl(seat, RecordedOrder::Seat(order), true)
    }

    pub(crate) fn issue_cheat_raw(
        &mut self,
        seat: usize,
        unit: Option<EntityId>,
        cheat: Cheat,
    ) -> Vec<RejectReason> {
        self.issue_recorded_impl(
            seat,
            RecordedOrder::Cheat {
                unit,
                cheat: Box::new(cheat),
            },
            true,
        )
    }

    pub(crate) fn issue_recorded_impl(
        &mut self,
        seat: usize,
        recorded: RecordedOrder,
        was_try: bool,
    ) -> Vec<RejectReason> {
        let tick_before = self.current_tick();
        let unit = match &recorded {
            RecordedOrder::Unit { unit, .. } | RecordedOrder::Cheat { unit, .. } => *unit,
            RecordedOrder::Seat(_) => None,
        };
        let queue = match &recorded {
            RecordedOrder::Unit { queue, .. } => *queue,
            RecordedOrder::Seat(_) | RecordedOrder::Cheat { .. } => QueueMode::Now,
        };
        let pre_snapshot =
            (!self.is_recording_suppressed() && self.recorder.is_some()).then(|| {
                let actor_name: Option<String> = match unit {
                    Some(id) => self.resolve_actor_name_for_entity(seat, id),
                    None => self
                        .recorder
                        .as_ref()
                        .and_then(|r| r.try_borrow().ok())
                        .and_then(|r| r.seat_name(seat).map(str::to_string)),
                };
                let actor_view = match unit {
                    Some(id) => self.raw_view(seat).unit(id).cloned(),
                    None => self.own_hero_view(seat).cloned(),
                };
                let target_entity = match &recorded {
                    RecordedOrder::Unit { order, .. } => match order {
                        Order::Attack {
                            target: AttackTarget::Unit(id),
                        }
                        | Order::Cast {
                            target: Target::Unit(id),
                            ..
                        }
                        | Order::Cast {
                            target: Target::VectorUnit { unit: id, .. },
                            ..
                        }
                        | Order::Use {
                            target: Target::Unit(id),
                            ..
                        }
                        | Order::Put {
                            target: PutTarget::Unit(id),
                            ..
                        } => Some(*id),
                        _ => None,
                    },
                    RecordedOrder::Cheat { cheat, .. } => match *cheat.as_ref() {
                        Cheat::SetVitals {
                            target: Target::Unit(id),
                            ..
                        }
                        | Cheat::SetFacing {
                            target: Target::Unit(id),
                            ..
                        }
                        | Cheat::Dispel {
                            target: Target::Unit(id),
                            ..
                        }
                        | Cheat::Hit {
                            target: Target::Unit(id),
                            ..
                        }
                        | Cheat::Damage {
                            target: Target::Unit(id),
                            ..
                        }
                        | Cheat::Control {
                            target: Target::Unit(id),
                            ..
                        }
                        | Cheat::Stun {
                            target: Target::Unit(id),
                            ..
                        }
                        | Cheat::SpellImmunity {
                            target: Target::Unit(id),
                            ..
                        }
                        | Cheat::Destroy {
                            target: Target::Unit(id),
                        } => Some(id),
                        _ => None,
                    },
                    RecordedOrder::Seat(_) => None,
                };
                let resolved_target =
                    target_entity.and_then(|id| self.resolve_actor_name_for_entity(seat, id));
                (actor_name, actor_view, target_entity, resolved_target)
            });

        let outgoing = self.as_sent_by_client(seat, recorded.clone());
        let outgoing = self.sessions[seat].issue_recorded(outgoing);
        let single = [outgoing];
        let mut batches: Vec<&[OutgoingOrder]> = vec![&[]; self.seat_count()];
        batches[seat] = &single;
        let rejected = self.step_orders_raw(&batches).swap_remove(seat);

        if let Some((actor_name, actor_view, target_entity, resolved_target)) = pre_snapshot
            && let Some(rec) = &self.recorder
            && let Ok(mut r) = rec.try_borrow_mut()
        {
            let Some(actor_name) = actor_name else {
                r.mark_unsupported(UnsupportedReason::Other(
                    "order issued by an untracked unit".into(),
                ));
                return rejected;
            };
            if queue != QueueMode::Now {
                r.mark_unsupported(UnsupportedReason::Other(
                    "queued order has no VScript timeline equivalent".into(),
                ));
                return rejected;
            }
            let tick_after = self.current_tick();
            let seat_hero = self.seats[seat].hero;
            r.record_order(
                tick_before,
                tick_after,
                &actor_name,
                actor_view.as_ref(),
                recorded,
                &|eid| {
                    if target_entity == Some(eid) {
                        resolved_target.clone()
                    } else {
                        None
                    }
                },
                seat_hero,
                was_try,
                !rejected.is_empty(),
            );
        }
        rejected
    }

    /// The order as the seat's client puts it on the wire: one the player did not queue waits for
    /// a teleport its unit channels while the seat has "Teleports Require Hold/Stop to Cancel"
    /// on ([`SeatSpec::teleport_requires_halt`](crate::SeatSpec::teleport_requires_halt)).
    fn as_sent_by_client(&self, seat: usize, mut recorded: RecordedOrder) -> RecordedOrder {
        if let RecordedOrder::Unit { unit, queue, .. } = &mut recorded
            && *queue == QueueMode::Now
            && self.teleport_requires_halt[seat]
        {
            let body = match unit {
                Some(id) => self.raw_view(seat).unit(*id),
                None => self.own_hero_view(seat),
            };
            if let Some(body) = body {
                *queue = dotaoss_core::teleport_halt_mode(body);
            }
        }
        recorded
    }

    #[track_caller]
    pub(crate) fn order_raw(
        &mut self,
        seat: usize,
        unit: Option<EntityId>,
        order: Order,
        queue: QueueMode,
    ) {
        let (seq, time) = (self.current_seq(), self.game_time());
        let rejected =
            self.issue_recorded_impl(seat, RecordedOrder::Unit { unit, order, queue }, false);
        if !rejected.is_empty() {
            self.fail_diag(
                &format!(
                    "order {order:?} (queue={queue:?}) for seat {seat} rejected: {rejected:?}"
                ),
                Some(seat),
                unit,
                seq,
                time,
            );
        }
    }

    #[track_caller]
    pub(crate) fn seat_order_raw(&mut self, seat: usize, order: SeatOrder) {
        let (seq, time) = (self.current_seq(), self.game_time());
        let rejected = self.issue_recorded_impl(seat, RecordedOrder::Seat(order), false);
        if !rejected.is_empty() {
            self.fail_diag(
                &format!("seat order {order:?} for seat {seat} rejected: {rejected:?}"),
                Some(seat),
                None,
                seq,
                time,
            );
        }
    }

    #[track_caller]
    pub(crate) fn cheat_raw(&mut self, seat: usize, unit: Option<EntityId>, cheat: Cheat) {
        let (seq, time) = (self.current_seq(), self.game_time());
        let rejected = self.issue_recorded_impl(
            seat,
            RecordedOrder::Cheat {
                unit,
                cheat: Box::new(cheat),
            },
            false,
        );
        if !rejected.is_empty() {
            self.fail_diag(
                &format!("cheat {cheat:?} for seat {seat} rejected: {rejected:?}"),
                Some(seat),
                unit,
                seq,
                time,
            );
        }
    }

    /// Places all seats of a team in the same tick (then stops them on the next tick, matching
    /// `Actor::at`), so allied proximity/solo passives (e.g. Axe's One Man Army) never observe
    /// a transient solo tick during multi-hero setup while preserving 1v1 tick timing.
    pub(crate) fn teleport_seats_simultaneously(&mut self, placements: &[(usize, Vec2)]) {
        if placements.is_empty() {
            return;
        }
        let mut per_seat: Vec<Vec<OutgoingOrder>> = vec![Vec::new(); self.seat_count()];
        for &(seat, pos) in placements {
            let tp = self.sessions[seat].issue_recorded(RecordedOrder::Cheat {
                unit: None,
                cheat: Box::new(Cheat::Teleport { at: pos }),
            });
            per_seat[seat].push(tp);
        }
        let slices: Vec<&[OutgoingOrder]> = per_seat.iter().map(Vec::as_slice).collect();
        let rejected = self.step_orders_raw(&slices);
        for (seat, reasons) in rejected.into_iter().enumerate() {
            assert!(
                reasons.is_empty(),
                "dotaoss_testkit: simultaneous setup teleport for seat {seat} rejected: {reasons:?}"
            );
        }
        let mut stop_per_seat: Vec<Vec<OutgoingOrder>> = vec![Vec::new(); self.seat_count()];
        for &(seat, _) in placements {
            let stop = self.sessions[seat].issue_recorded(RecordedOrder::Unit {
                unit: None,
                order: Order::Move {
                    target: NavTarget::None,
                },
                queue: QueueMode::Now,
            });
            stop_per_seat[seat].push(stop);
        }
        let stop_slices: Vec<&[OutgoingOrder]> = stop_per_seat.iter().map(Vec::as_slice).collect();
        let _ = self.step_orders_raw(&stop_slices);
    }

    pub(crate) fn ingest_streams(
        &mut self,
        streams: Vec<Vec<ServerMsg>>,
    ) -> Vec<Vec<RejectReason>> {
        let mut rejected = vec![Vec::new(); self.seat_count()];
        let (record_history, rate) = (self.recorded, self.tick_rate());
        for (seat, stream) in streams.into_iter().enumerate() {
            for msg in stream {
                if matches!(msg, ServerMsg::MatchStart { .. }) {
                    continue;
                }
                match &msg {
                    ServerMsg::Tick(rec) => {
                        if record_history {
                            self.history[seat].push(rec.view.clone());
                        }
                        let time = instant_to_duration(rec.tick, rate);
                        for ev in &rec.events {
                            let seq = EventSeq(self.next_event_seq);
                            self.next_event_seq += 1;
                            self.events[seat].push(DeliveredEvent {
                                seq,
                                time,
                                kind: ev.clone(),
                            });
                        }
                    }
                    ServerMsg::Spectate(rec) => {
                        if record_history {
                            self.history[seat].push(rec.view.clone());
                        }
                        let time = instant_to_duration(rec.tick, rate);
                        for ev in &rec.events {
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
                            .map_or(Duration::ZERO, |v| instant_to_duration(v.tick, rate));
                        self.rejections[seat].push((time, *reason));
                        rejected[seat].push(*reason);
                    }
                    ServerMsg::MatchOver { winner, stats } if self.match_over.is_none() => {
                        self.match_over = Some((*winner, stats.clone()));
                    }
                    _ => {}
                }
                self.sessions[seat].ingest(msg, &format!("ClientSession[{seat}]"));
            }
        }
        self.drain_local_records();
        let n = self.seats.len();
        for viewer in 0..n {
            let view = self.raw_view(viewer);
            let obs: Vec<_> = (0..n)
                .filter_map(|t| {
                    let slot = SlotId::new(self.seats[t].seat)?;
                    Some((t, view.player(slot)?.unit?))
                })
                .collect();
            for (t, id) in obs {
                let known = &mut self.known_seat_entities[viewer][t];
                if !known.contains(&id) {
                    known.push(id);
                }
            }
        }
        rejected
    }

    pub(crate) fn drain_local_records(&mut self) {
        #[cfg(feature = "parity")]
        let dumping = self.replay_dumper.is_some();
        #[cfg(not(feature = "parity"))]
        let dumping = false;

        if !self.recorded && !dumping && self.spectator.is_none() {
            return;
        }
        let records = self.local.take_records();
        if records.is_empty() {
            return;
        }
        if let Some(spec) = &mut self.spectator {
            for r in &records {
                if let ReplayRecord::Msg(msg) = r {
                    spec.ingest(msg.clone(), "spectator");
                }
            }
        }
        #[cfg(feature = "parity")]
        if let Some(dumper) = &mut self.replay_dumper {
            for r in &records {
                dumper.record(r);
            }
        }
        if self.recorded {
            self.recorded_tape.extend(records);
        }
    }

    #[must_use]
    pub fn ticks_to_dur(&self, ticks: Ticks) -> Duration {
        ticks_to_duration(ticks, self.tick_rate())
    }
    #[must_use]
    pub fn match_start_msg(&self) -> ServerMsg {
        self.match_start.clone()
    }
    #[must_use]
    pub fn is_match_over(&self) -> bool {
        self.sessions.iter().any(SeatFeed::ended)
    }

    #[track_caller]
    pub fn wait_for_match_over(&mut self, timeout: Duration) -> (Team, MatchStats) {
        self.wait_until(timeout, "match ends with MatchOver", Self::is_match_over);
        self.match_over
            .clone()
            .expect("dotaoss_testkit: match ended without MatchOver stats")
    }

    #[must_use]
    #[track_caller]
    pub fn recorded_tape(&self) -> &[ReplayRecord] {
        self.note_raw_read(|| "recorded tape".into());
        &self.recorded_tape
    }

    #[track_caller]
    pub fn send_line(&mut self, seat: SeatHandle, line: Line) -> Vec<Heard> {
        if let Some(rec) = &self.recorder
            && let Ok(mut r) = rec.try_borrow_mut()
        {
            r.mark_unsupported(UnsupportedReason::ChatOrLines);
        }
        let empty: Vec<&[OutgoingOrder]> = vec![&[]; self.seat_count()];
        let single = [line];
        let mut lines: Vec<&[Line]> = vec![&[]; self.seat_count()];
        lines[seat.index()] = &single;
        let step = self
            .local
            .step_with_lines(&empty, &lines)
            .expect("step_with_lines failed");
        let heard = step.streams[seat.index()]
            .iter()
            .filter_map(|m| match m {
                ServerMsg::Heard(h) => Some(h.clone()),
                _ => None,
            })
            .collect();
        let _ = self.ingest_streams(step.streams);
        heard
    }

    #[must_use]
    #[track_caller]
    pub fn healed_on(&self, viewer: SeatHandle, target: SeatHandle, mark: Checkpoint) -> i32 {
        self.events_for(viewer)
            .since(mark)
            .heals()
            .on(target)
            .total()
    }
    #[must_use]
    #[track_caller]
    pub fn healed_on_by(
        &self,
        viewer: SeatHandle,
        target: SeatHandle,
        inflictor: Inflictor,
        mark: Checkpoint,
    ) -> i32 {
        self.events_for(viewer)
            .since(mark)
            .heals()
            .on(target)
            .by(inflictor)
            .total()
    }
    #[must_use]
    #[track_caller]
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
    #[must_use]
    #[track_caller]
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
}

#[cfg(feature = "parity")]
#[track_caller]
fn issue_session_order(session: &mut ClientSession, order: IssuedOrder) -> OutgoingOrder {
    let mut ready = session
        .seated()
        .expect("dotaoss_testkit: ClientSession::seated failed");
    let seen = ready.latest();
    let mut outgoing = None;
    ready
        .issue_unchecked(order, seen, |sent| {
            outgoing = Some(sent.clone());
            Ok::<_, core::convert::Infallible>(())
        })
        .expect("dotaoss_testkit: ReadySeat::issue_unchecked failed");
    outgoing.expect("dotaoss_testkit: order enqueued")
}
