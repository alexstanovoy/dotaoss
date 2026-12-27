//! Message sources for front ends that drive their own match loop.

pub use dotaoss_wire::{LinkEnd, LiveLink};

/// The seconds of play ([`dotaoss_proto::MAX_SKIPPED_TICKS`] ticks) after which the game server lets go of a
/// client that reads nothing: how long a window can be in the background with the match kept.
pub const BACKGROUND_LIMIT_SECS: u32 =
    dotaoss_proto::MAX_SKIPPED_TICKS as u32 / dotaoss_core::rules::TICKS_PER_SECOND;
