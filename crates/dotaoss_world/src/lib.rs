//! Deterministic 30 Hz simulation for DotaOSS.
//!
//! [`Match`] is the host-agnostic match state machine. [`engine`] and [`game`]
//! hold the internal ECS and Dota mechanics; everything a participant is allowed
//! to see leaves through `dotaoss_proto`, while randomness and hidden state stay
//! inside this crate.

#![forbid(unsafe_code)]

#[doc(hidden)]
pub mod bench_support;
pub mod chat;
pub mod engine;
pub mod game;
pub mod lobby;
pub mod local;
pub mod profile;
mod session;

pub use crate::game::{
    EconomyEvent, EconomyEventError, HeroVisionAudit, MatchConfig, MatchConfigError, MatchSecrets,
    OrderDelay, OrderDelayError, RefusedOrder, SpawnModifier, SpawnModifierError,
};
pub use session::{
    DraftSetup, HostFact, Match, MatchCommand, MatchSetup, NoSuchSeat, Outcome, Phase,
    ProjectionKey, ProjectorState, Sandbox, SetupError, Side, SideRecord, Sight, SpectatorRecord,
    StepReport, SubmitError, WorldHash,
};

/// Unstable raw ECS access strictly for external harnesses migrating off direct `World` reads.
///
/// Forbidden for every `dotaoss_*` workspace crate (enforced by `tools/crate_graph.py`).
#[cfg(feature = "unstable")]
pub mod unstable {
    pub use crate::game::{Entity, HeroVisionAudit, ItemStack, World, wire_id};
    pub use dotaoss_core::ModifierKind;

    impl crate::Match {
        /// Borrow the underlying authoritative ECS [`World`].
        #[inline]
        pub fn world(&self) -> &World {
            &self.world
        }

        /// Mutably borrow the underlying authoritative ECS [`World`].
        #[inline]
        pub fn world_mut(&mut self) -> &mut World {
            &mut self.world
        }
    }
}
