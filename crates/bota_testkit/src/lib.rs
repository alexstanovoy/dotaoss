//! Shared black-box causal test framework for `bota` end-to-end scenarios.
//!
//! [`TestServer`] drives [`bota_server::local::LocalMatch`] strictly through its public wire
//! match/session interface ([`bota_proto::Order`] and [`bota_proto::Cheat`]), validates every
//! simulation update through real [`bota_client_core::ClientSession`] instances, synchronizes via
//! causal events and [`std::time::Duration`] rather than raw server ticks, and optionally records
//! [`bota_proto::ReplayRecord`] streams for live-vs-[`bota_replay::project::TeamProjector`]
//! parity verification.

mod actor;
mod builder;
mod combat;
mod diag;
mod neutral;
mod replay;
mod server;
mod shop;
mod ui;
mod view;
mod world;

use core::fmt;
use std::time::Duration;

use bota_core::{Talent, hero_def, hero_talent_keys};
use bota_proto::{EntityId, HeroId, ItemId, TalentSlot, Target, Vec2};

pub use actor::{ActorCmd, OrderReceipt, SeatHandle, TryOrder, UnitHandle};
pub use builder::{
    DynSeatedBuilder, EconomyEvent, ModifierDuration, ScenarioBuilder, SeatDelay, SeatSpec,
    SeatedBuilder, SpawnCategory, SpawnModifier, SpawnSelector, SpawnTarget,
};
pub use combat::{
    AttackOutcome, arena_east, arena_offset, assert_dota_prd_runs, assert_duration_approx,
    assert_fixed_near, dist, dist_units, east, facing_gap_deg, offset,
};
pub use diag::status_names;
pub use neutral::{master_key_for_neutral, master_key_for_neutrals, neutral_tier_of};
pub use replay::without_handles;
pub use server::TestServer;
pub use shop::item;
pub use ui::CapturingLiveLink;
pub use view::{
    CastQuery, DamageQuery, DeathQuery, DeliveredEvent, EventLog, HeroSnap, ItemUseQuery,
    PlayerSnap, TeamView, UnitSnap,
};
pub use world::{GlyphState, ScanRadar, ScanState, neutral_duel};

/// Open, flat, tower-free Radiant side of the standard test arena on `DOTA_ID`.
pub const ARENA_WEST: Vec2 = Vec2::from_ints(8000, 5000);
/// Open, flat, tower-free Dire side of the standard test arena on `DOTA_ID` (250 units east).
pub const ARENA_EAST: Vec2 = Vec2::from_ints(8250, 5000);
/// Default upper bound for bounded causal wait helpers.
pub const DEFAULT_WAIT: Duration = Duration::from_secs(10);

/// Converts seconds (`f64`, finite and non-negative) into a [`Duration`].
#[track_caller]
#[must_use]
pub fn secs(seconds: f64) -> Duration {
    Duration::try_from_secs_f64(seconds).unwrap_or_else(|err| {
        panic!("bota_testkit: secs({seconds}) requires a finite non-negative duration: {err}")
    })
}

/// Converts milliseconds into a [`Duration`].
#[must_use]
pub const fn ms(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

/// Converts a simulation tick count into elapsed simulation [`Duration`] at `tick_rate` Hz.
pub(crate) fn ticks_to_duration(ticks: u32, tick_rate: u16) -> Duration {
    let rate = u64::from(tick_rate.max(1));
    let nanos = u64::from(ticks)
        .saturating_mul(1_000_000_000)
        .saturating_add(rate / 2)
        / rate;
    Duration::from_nanos(nanos)
}

/// Converts a [`Duration`] to simulation ticks at `tick_rate` Hz, rounding up to guarantee at
/// least `duration` elapses while preserving exact round-trips from [`ticks_to_duration`] and
/// fractional literals such as `secs(2.0 / 3.0)`.
pub(crate) fn duration_to_ticks_ceil(duration: Duration, tick_rate: u16) -> u32 {
    if duration.is_zero() {
        return 0;
    }
    let rate = u128::from(tick_rate.max(1));
    let scaled = duration.as_nanos().saturating_mul(rate);
    let ticks = scaled.saturating_sub(rate).div_ceil(1_000_000_000).max(1);
    u32::try_from(ticks).unwrap_or(u32::MAX)
}

/// Like [`duration_to_ticks_ceil`], requiring a non-zero duration (at least 1 tick).
#[track_caller]
pub(crate) fn duration_to_ticks_min1(duration: Duration, tick_rate: u16) -> u32 {
    assert!(
        !duration.is_zero(),
        "bota_testkit: duration must be greater than zero"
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
    pub(crate) tick: u32,
    pub(crate) history_len: usize,
}

impl Checkpoint {
    /// Causal event sequence boundary at the moment this checkpoint was captured.
    #[must_use]
    pub const fn seq(self) -> EventSeq {
        self.seq
    }

    /// Elapsed simulation time when this checkpoint was captured.
    #[must_use]
    pub const fn time(self) -> Duration {
        self.time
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

impl IntoItem for &str {
    #[track_caller]
    fn resolve_item(self) -> ItemId {
        bota_core::item_by_key(self)
            .unwrap_or_else(|| panic!("bota_testkit: unknown catalogued item key '{self}'"))
    }
}

/// Converts a [`TalentSlot`], [`bota_core::Talent`], or Dota talent key string into a hero's
/// [`TalentSlot`].
pub trait IntoTalent: Copy {
    fn resolve_talent(self, hero: HeroId) -> TalentSlot;
}

impl IntoTalent for TalentSlot {
    fn resolve_talent(self, _hero: HeroId) -> TalentSlot {
        self
    }
}

impl IntoTalent for Talent {
    #[track_caller]
    fn resolve_talent(self, hero: HeroId) -> TalentSlot {
        if let Some(tree) = hero_def(hero).and_then(|def| def.talents)
            && let Some(pos) = tree.iter().position(|&entry| entry == self)
        {
            return TalentSlot(u8::try_from(pos).expect("talent slot fits u8"));
        }
        if let Some(keys) = hero_talent_keys(hero)
            && let Some(pos) = keys.iter().position(|&key| key == self.key())
        {
            return TalentSlot(u8::try_from(pos).expect("talent slot fits u8"));
        }
        panic!("bota_testkit: hero {hero:?} does not have talent {self:?}");
    }
}

impl IntoTalent for &str {
    #[track_caller]
    fn resolve_talent(self, hero: HeroId) -> TalentSlot {
        if let Some(keys) = hero_talent_keys(hero)
            && let Some(pos) = keys.iter().position(|&key| key == self)
        {
            return TalentSlot(u8::try_from(pos).expect("talent slot fits u8"));
        }
        if let Some(tree) = hero_def(hero).and_then(|def| def.talents)
            && let Some(pos) = tree.iter().position(|entry| entry.key() == self)
        {
            return TalentSlot(u8::try_from(pos).expect("talent slot fits u8"));
        }
        panic!("bota_testkit: hero {hero:?} does not have talent key '{self}'");
    }
}

/// Converts a handle, wire [`EntityId`], ground [`Vec2`], or [`Target`] into the acting seat's
/// fog-of-war handle namespace.
pub trait IntoTarget: Copy {
    fn resolve_target(self, server: &TestServer, acting_seat: usize) -> Target;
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
}

impl IntoTarget for UnitHandle {
    #[track_caller]
    fn resolve_target(self, server: &TestServer, acting_seat: usize) -> Target {
        Target::Unit(server.resolve_unit_entity(acting_seat, self))
    }
}
