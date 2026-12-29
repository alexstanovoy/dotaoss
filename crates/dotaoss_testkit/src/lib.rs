//! Shared black-box causal test framework for `DotaOSS` end-to-end scenarios.
//!
//! [`TestServer`] drives [`dotaoss_sim::local::LocalMatch`] strictly through its public wire
//! match/session interface ([`dotaoss_proto::Order`] and [`dotaoss_proto::Cheat`]), validates every
//! simulation update through real client sessions when `feature = "parity"` is enabled,
//! synchronizes via causal events and [`std::time::Duration`] rather than raw server ticks, and
//! optionally records [`dotaoss_proto::ReplayRecord`] streams for live-vs-replay parity checks.

#![forbid(unsafe_code)]

mod actor;
mod builder;
mod combat;
mod diag;
pub mod f32_growth;
#[cfg(feature = "host")]
pub mod host;
mod interval;
mod neutral;
mod observe;
mod replay;
#[cfg(feature = "parity")]
mod replay_dump;
mod server;
mod shop;
mod view;
pub mod vscript;
mod world;

use core::fmt;
use std::time::Duration;

use dotaoss_core::{Talent, hero_def, hero_talent_keys};
use dotaoss_proto::{
    AbilityId, EffectId, EntityId, HeroId, Inflictor, ItemId, TalentSlot, Target, Tick, TickRate,
    Ticks, Vec2,
};

pub use actor::{ActionResult, ActorCmd, OrderReceipt, SeatHandle, TryOrder, UnitHandle};
pub use builder::{
    DynSeatedBuilder, EconomyEvent, ModifierDuration, ScenarioBuilder, Seat, SeatDelay, SeatSpec,
    SeatedBuilder, SpawnCategory, SpawnModifier, SpawnSelector, SpawnTarget,
};
pub use combat::{
    AttackOutcome, arena_east, arena_offset, assert_dota_prd_runs, dist, dist_units, east,
    facing_gap_deg, offset,
};
pub use dotaoss_proto::fixed;
pub use interval::{Interval, Rounding};
pub use neutral::{neutral_duel_with, neutral_tier_of};
pub use observe::{
    AssertBool, AssertEq, AssertOrd, Observed, ObservedAbility, ObservedActor, ObservedDamage,
    ObservedItem,
};
pub use replay::without_handles;
#[cfg(feature = "parity")]
pub use replay_dump::{DUMP_REPLAY_DIR_ENV, dump_replay_dir};
pub use server::{CooldownTarget, IntoCooldownTarget, TestServer};
pub use view::{
    AttackLaunchQuery, CastQuery, CausalEvent, DamageQuery, DeathQuery, DeliveredEvent,
    EventFilter, EventLog, EventQuery, HealQuery, HeroSnap, ItemProcQuery, ItemUseQuery,
    MissedQuery, PlayerSnap, TeamView, UnitSnap,
};
pub use world::{GlyphState, ScanRadar, ScanState};

/// Public black-box `dotaoss_sim::Match` & `LocalMatch` match/draft/pause facade for
/// deterministic scenarios (zero ECS/World internals).
pub mod draft_match {
    pub use dotaoss_sim::chat::SeatChat;
    pub use dotaoss_sim::local::{LocalError, LocalMatch, LocalMessage};
    pub use dotaoss_sim::{
        AD_EXTRA_HEROES, AD_PICK_TIMEOUT_TICKS, ALL_PICK_PENALTY_TICKS, ALL_PICK_SELECT_TICKS,
        AbilityDraftConfig, AbilityDraftPickError, AdTimings, AllPickTimings, CmTimings,
        DISCONNECT_ABANDON_TICKS, DraftAction, DraftPhase, DraftSeat, DraftSetup, DraftSetupError,
        DraftSubmitError, EARLY_PAUSE_BAN_TICKS, HostFact, Match, MatchAction, MatchCommand,
        MatchConfig, MatchPause, MatchSecrets, MatchSetup, OrderDelay, Outcome,
        PAUSE_COOLDOWN_TICKS, PAUSE_MAX_TICKS, PAUSE_MIN_TICKS, PAUSE_NORMAL_LOCK_TICKS, Phase,
        STRATEGY_TICKS, Sandbox, SetupError, Side, SubmitError, WorldHash, cm_tick_ms,
        late_pick_gold_lost,
    };
}

/// Radiant side of the standard test arena on `DOTA_ID`: a dry, level clearing of the Radiant
/// jungle by the bottom river. On the line from 400 west to 1600 east of it a hero stands in
/// Dota 7.42a exactly where it is put (`FindClearSpaceForUnit` keeps the spot), and from 400
/// west to 1900 east every tower is over 2000 away, beyond its 1900 day vision.
/// On the 64-unit cell grid as the old arena (8000, 5000) was, so cell-snapped offsets keep
/// their meaning.
pub const ARENA_WEST: Vec2 = Vec2::from_ints(13_248, 5_000);
/// Dire side of the standard test arena on `DOTA_ID` (250 units east).
pub const ARENA_EAST: Vec2 = Vec2::from_ints(13_498, 5_000);
/// Default upper bound for bounded causal wait helpers.
pub const DEFAULT_WAIT: Duration = Duration::from_secs(10);

/// Resolves a catalogued Dota item key (`"item_..."`) into its wire [`ItemId`].
#[track_caller]
#[must_use]
pub fn item(key: &str) -> ItemId {
    dotaoss_core::item_by_key(key)
        .unwrap_or_else(|| panic!("dotaoss_testkit: unknown catalogued item key '{key}'"))
}

/// Resolves a catalogued Dota ability key (`"sven_storm_bolt"`) into its wire [`AbilityId`].
#[track_caller]
#[must_use]
pub fn ability(key: &str) -> AbilityId {
    dotaoss_core::ABILITIES
        .iter()
        .find(|def| def.key == key)
        .map(|def| def.id)
        .unwrap_or_else(|| panic!("dotaoss_testkit: unknown catalogued ability key '{key}'"))
}

/// Resolves a catalogued Dota modifier/effect key (`"modifier_stunned"`) into its wire [`EffectId`].
#[track_caller]
#[must_use]
pub fn effect(key: &str) -> EffectId {
    dotaoss_core::EFFECTS
        .iter()
        .find(|def| !def.retired && def.key == key)
        .map(|def| def.id)
        .unwrap_or_else(|| panic!("dotaoss_testkit: unknown catalogued effect key '{key}'"))
}

/// Postfix constructors turning numeric values into [`Duration`]: `166.ms()`, `2.s()`, `1.5.s()`.
pub trait DurationExt: Copy {
    /// Converts this quantity in milliseconds into a [`Duration`].
    #[must_use]
    fn ms(self) -> Duration;

    /// Converts this quantity in seconds into a [`Duration`].
    #[must_use]
    fn s(self) -> Duration;
}

impl DurationExt for u64 {
    #[inline]
    fn ms(self) -> Duration {
        Duration::from_millis(self)
    }

    #[inline]
    fn s(self) -> Duration {
        Duration::from_secs(self)
    }
}

impl DurationExt for f64 {
    #[track_caller]
    #[inline]
    #[allow(
        clippy::float_arithmetic,
        reason = "converts a test duration literal in milliseconds to Duration"
    )]
    fn ms(self) -> Duration {
        Duration::try_from_secs_f64(self / 1000.0).unwrap_or_else(|err| {
            panic!("dotaoss_testkit: ({self}).ms() requires a finite non-negative duration: {err}")
        })
    }

    #[track_caller]
    #[inline]
    fn s(self) -> Duration {
        Duration::try_from_secs_f64(self).unwrap_or_else(|err| {
            panic!("dotaoss_testkit: ({self}).s() requires a finite non-negative duration: {err}")
        })
    }
}

/// Converts a simulation tick count into elapsed simulation [`Duration`] at `tick_rate` Hz.
pub(crate) fn ticks_to_duration(ticks: Ticks, tick_rate: TickRate) -> Duration {
    let rate = u64::from(tick_rate.per_second());
    // A u32 tick count scaled to nanoseconds fits in u64, including the rounding term.
    Duration::from_nanos((u64::from(ticks.count()) * 1_000_000_000 + rate / 2) / rate)
}

fn instant_to_duration(tick: Tick, rate: TickRate) -> Duration {
    ticks_to_duration(Ticks::new(tick.index()), rate)
}

/// Converts a [`Duration`] to simulation ticks at `tick_rate` Hz, rounding up to guarantee at
/// least `duration` elapses while preserving exact round-trips from [`ticks_to_duration`].
pub(crate) fn duration_to_ticks_ceil(duration: Duration, tick_rate: TickRate) -> u32 {
    if duration.is_zero() {
        return 0;
    }
    if duration.subsec_nanos().is_multiple_of(1_000_000)
        && let Ok(ms) = u32::try_from(duration.as_millis())
    {
        return tick_rate
            .ticks_ceil(dotaoss_proto::GameSpan::from_millis(ms))
            .count();
    }
    // Sub-millisecond waits also accept a tick rounded to the nearest nanosecond.
    let rate = u128::from(tick_rate.per_second());
    let scaled = duration.as_nanos() * rate;
    let ticks = scaled.saturating_sub(rate).div_ceil(1_000_000_000).max(1);
    u32::try_from(ticks).unwrap_or(u32::MAX)
}

/// Like [`duration_to_ticks_ceil`], requiring a non-zero duration (at least 1 tick).
#[track_caller]
pub(crate) fn duration_to_ticks_min1(duration: Duration, tick_rate: TickRate) -> u32 {
    assert!(
        !duration.is_zero(),
        "dotaoss_testkit: duration must be greater than zero"
    );
    duration_to_ticks_ceil(duration, tick_rate).max(1)
}

/// Monotonic causal sequence number assigned to each delivered wire event in delivery order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EventSeq(pub(crate) usize);

impl EventSeq {
    /// Raw monotonic ordinal of this event in the delivery stream.
    #[must_use]
    pub const fn index(self) -> usize {
        self.0
    }
}

impl fmt::Display for EventSeq {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{}", self.0)
    }
}

/// Recorded causal timeline position returned by [`TestServer::checkpoint`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Checkpoint {
    pub(crate) seq: EventSeq,
    pub(crate) time: Duration,
    pub(crate) tick: Tick,
    pub(crate) history_len: usize,
}

impl Checkpoint {
    /// Elapsed simulation time when this checkpoint was captured.
    #[must_use]
    pub const fn time(self) -> Duration {
        self.time
    }
}

/// Unified protocol reference to either a seat's primary hero or a specific non-hero unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActorRef {
    Seat(SeatHandle),
    Unit(UnitHandle),
}

impl ActorRef {
    pub(crate) const fn controller(self) -> SeatHandle {
        match self {
            Self::Seat(s) => s,
            Self::Unit(u) => u.controller(),
        }
    }
}

/// Trait unifying [`SeatHandle`] and [`UnitHandle`] across views, staging cheats, waits, and
/// expectations.
pub trait IntoActor: IntoTarget + Copy {
    fn into_actor(self) -> ActorRef;
}

impl IntoActor for ActorRef {
    fn into_actor(self) -> ActorRef {
        self
    }
}

impl IntoActor for SeatHandle {
    fn into_actor(self) -> ActorRef {
        ActorRef::Seat(self)
    }
}

impl IntoActor for UnitHandle {
    fn into_actor(self) -> ActorRef {
        ActorRef::Unit(self)
    }
}

impl IntoTarget for ActorRef {
    #[track_caller]
    fn resolve_target(self, server: &TestServer, acting_seat: usize) -> Target {
        match self {
            Self::Seat(s) => s.resolve_target(server, acting_seat),
            Self::Unit(u) => u.resolve_target(server, acting_seat),
        }
    }
    fn target_actor(self) -> Option<ActorRef> {
        Some(self)
    }
}

/// Converts a compile-time [`ItemId`] or catalogued item key (`"item_abyssal_blade"`) to [`ItemId`].
pub trait IntoItem: Copy {
    fn resolve_item(self) -> ItemId;
}

impl IntoItem for ItemId {
    fn resolve_item(self) -> ItemId {
        self
    }
}

impl IntoItem for &ItemId {
    fn resolve_item(self) -> ItemId {
        *self
    }
}

impl IntoItem for &str {
    #[track_caller]
    fn resolve_item(self) -> ItemId {
        item(self)
    }
}

impl IntoItem for &&str {
    #[track_caller]
    fn resolve_item(self) -> ItemId {
        item(self)
    }
}

/// Converts an [`Inflictor`], [`AbilityId`], or [`ItemId`] into an [`Inflictor`].
pub trait IntoInflictor: Copy {
    fn resolve_inflictor(self) -> Inflictor;
}

impl IntoInflictor for Inflictor {
    fn resolve_inflictor(self) -> Inflictor {
        self
    }
}

impl IntoInflictor for AbilityId {
    fn resolve_inflictor(self) -> Inflictor {
        Inflictor::Ability(self)
    }
}

impl IntoInflictor for ItemId {
    fn resolve_inflictor(self) -> Inflictor {
        Inflictor::Item(self)
    }
}

/// Converts a [`TalentSlot`], [`dotaoss_core::Talent`], or Dota talent key string into a hero's
/// [`TalentSlot`].
pub trait IntoTalent: Copy {
    fn resolve_talent(self, hero: HeroId) -> TalentSlot;
}

impl IntoTalent for TalentSlot {
    fn resolve_talent(self, _hero: HeroId) -> TalentSlot {
        self
    }
}

fn find_talent_slot(hero: HeroId, key: &str, typed: Option<Talent>) -> Option<TalentSlot> {
    let idx = typed
        .and_then(|t| hero_def(hero)?.talents?.iter().position(|&e| e == t))
        .or_else(|| hero_talent_keys(hero)?.iter().position(|&k| k == key))
        .or_else(|| hero_def(hero)?.talents?.iter().position(|e| e.key() == key))?;
    TalentSlot::new(u8::try_from(idx).expect("talent slot fits u8"))
}

impl IntoTalent for Talent {
    #[track_caller]
    fn resolve_talent(self, hero: HeroId) -> TalentSlot {
        find_talent_slot(hero, self.key(), Some(self)).unwrap_or_else(|| {
            panic!("dotaoss_testkit: hero {hero:?} does not have talent {self:?}")
        })
    }
}

impl IntoTalent for &str {
    #[track_caller]
    fn resolve_talent(self, hero: HeroId) -> TalentSlot {
        find_talent_slot(hero, self, None)
            .unwrap_or_else(|| panic!("dotaoss_testkit: hero {hero:?} lacks talent key '{self}'"))
    }
}

/// Converts a handle, wire [`EntityId`], ground [`Vec2`], or [`Target`] into the acting seat's
/// fog-of-war handle namespace.
pub trait IntoTarget: Copy {
    fn resolve_target(self, server: &TestServer, acting_seat: usize) -> Target;
    /// The handle the test names the target by. The acting seat may know a unit of the other team
    /// under an id of its own, so the export names such a target by its handle, not by that id.
    fn target_actor(self) -> Option<ActorRef> {
        None
    }
}

impl IntoTarget for Target {
    fn resolve_target(self, _server: &TestServer, _acting_seat: usize) -> Target {
        self
    }
}

impl IntoTarget for Vec2 {
    fn resolve_target(self, _server: &TestServer, _acting_seat: usize) -> Target {
        Target::Pos(self)
    }
}

impl IntoTarget for EntityId {
    fn resolve_target(self, _server: &TestServer, _acting_seat: usize) -> Target {
        Target::Unit(self)
    }
}

impl IntoTarget for SeatHandle {
    #[track_caller]
    fn resolve_target(self, server: &TestServer, acting_seat: usize) -> Target {
        Target::Unit(server.resolve_seat_entity(acting_seat, self))
    }
    fn target_actor(self) -> Option<ActorRef> {
        Some(ActorRef::Seat(self))
    }
}

impl IntoTarget for UnitHandle {
    #[track_caller]
    fn resolve_target(self, server: &TestServer, acting_seat: usize) -> Target {
        Target::Unit(server.resolve_unit_entity(acting_seat, self))
    }
    fn target_actor(self) -> Option<ActorRef> {
        Some(ActorRef::Unit(self))
    }
}
