//! Deterministic 30 Hz simulation for DotaOSS.
//!
//! [`Match`] is the host-agnostic match state machine. [`engine`] and [`game`]
//! hold the internal ECS and Dota mechanics; everything a participant is allowed
//! to see leaves through `dotaoss_proto`, while randomness and hidden state stay
//! inside this crate.

#![forbid(unsafe_code)]

#[cfg(any(feature = "bench", test))]
#[doc(hidden)]
pub mod bench_support;
pub mod chat;
pub mod draft;
pub mod engine;
pub mod game;
pub mod lobby;
pub mod local;
pub mod pause;
pub mod profile;
pub mod session;

pub use crate::draft::{
    AD_EXTRA_HEROES, AD_PICK_TIMEOUT_TICKS, ALL_PICK_PENALTY_TICKS, ALL_PICK_SELECT_TICKS,
    AdTimings, AllPickTimings, CmTimings, DraftAction, DraftPhase, DraftSeat, DraftSetupError,
    DraftSubmitError, MatchAction, STRATEGY_TICKS, cm_tick_ms, late_pick_gold_lost,
};
pub use crate::game::perspective::clamp_event_batch;
pub use crate::game::{
    AbilityDraftConfig, AbilityDraftError, Command, DRIFT_COUNTER,
    DraftError as AbilityDraftPickError, EconomyEvent, EconomyEventError, Event, EventVisibility,
    HeroVisionAudit, MAX_DEATH_LIMIT_OVERRIDE, MatchConfig, MatchConfigError, MatchSecrets,
    ModifierDuration, OrderDelay, OrderDelayError, PickError, RefusedOrder, SpawnCategory,
    SpawnModifier, SpawnModifierError, SpawnSelector, SpawnTarget, VisionCreditSource,
    VisionSourceKind, check_match_rules, check_order_delays, check_spawn_modifier,
};
pub use crate::pause::{
    DISCONNECT_ABANDON_TICKS, EARLY_PAUSE_BAN_TICKS, MatchPause, PAUSE_COOLDOWN_TICKS,
    PAUSE_MAX_TICKS, PAUSE_MIN_TICKS, PAUSE_NORMAL_LOCK_TICKS,
};
pub use session::{
    DraftSetup, HostFact, Match, MatchCommand, MatchSetup, NoSuchSeat, Outcome, Phase,
    ProjectionKey, ProjectorState, Sandbox, SetupError, Side, SideRecord, Sight, SpectatorRecord,
    StepReport, SubmitError, WorldHash,
};

#[cfg(any(feature = "unstable", feature = "test-support"))]
impl crate::Match {
    /// Borrow the underlying authoritative ECS [`crate::game::World`].
    #[inline]
    pub fn world(&self) -> &crate::game::World {
        self.world
            .as_deref()
            .expect("Match world is not spawned until draft/strategy completes")
    }

    /// Mutably borrow the underlying authoritative ECS [`crate::game::World`].
    #[inline]
    pub fn world_mut(&mut self) -> &mut crate::game::World {
        self.world
            .as_deref_mut()
            .expect("Match world is not spawned until draft/strategy completes")
    }
}

/// Raw ECS access strictly for external test harnesses building worlds directly.
///
/// Forbidden for every `dotaoss_*` workspace crate (enforced by `tools/crate_graph.py`).
#[cfg(feature = "test-support")]
pub mod test_support {
    pub use crate::game::*;
    pub use dotaoss_core::ModifierKind;
}

/// Unstable raw ECS access strictly for external harnesses migrating off direct `World` reads.
///
/// Forbidden for every `dotaoss_*` workspace crate (enforced by `tools/crate_graph.py`).
#[cfg(feature = "unstable")]
pub mod unstable {
    pub use crate::game::*;
    pub use dotaoss_core::ModifierKind;
}

pub use crate::game::systems::kit_calls::KitCalls;
