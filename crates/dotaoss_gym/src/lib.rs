//! Train and evaluate bots against DotaOSS in-process.
//!
//! Everything a bot writer would otherwise build around [`dotaoss_world::local::LocalMatch`]
//! before the first experiment: single-match and vectorised deterministic runners, a typed
//! actor/critic boundary, seeding, opponent scheduling, hero pools, and match statistics. The gym
//! knows no neural network, tensor library or training algorithm: the caller owns the policy.
//!
//! # The pieces
//!
//! - [`Match`]: one lockstep match with filtered per-seat sessions and typed [`SeatView`](dotaoss_bot_sdk::SeatView)s.
//!   Step bots via [`Match::ask`], [`Match::give`], and [`Match::advance`], or run a full match
//!   with [`play`] or [`Match::play_bots`]. Omniscient state lives behind [`CriticView`], which
//!   exists only on `Match<Privileged>` and `Game<Privileged>` and never converts into `WorldView`
//!   or `SeatView`.
//! - [`Envs`]: vectorised concurrent [`Match`] instances on an owned worker pool, deterministic
//!   across thread counts.
//! - [`Game`]: lower-level lockstep match returning shared per-seat streams directly through
//!   [`Game::advance`] and [`Game::advance_with_facts`].
//! - [`Workers`], [`Episode`], [`Lockstep`], [`Tournament`], [`run_indexed`]: simulator-free
//!   worker pool and drivers for custom episode types.
//! - [`opponents`], [`Tally`], [`HeroPool`], [`seed`]: weighted opponent mixtures, win/draw/loss/cut
//!   tallies, positional hero pools, and deterministic seeding.

#![cfg_attr(
    feature = "world",
    doc = "# Example\n\nRandom bots on both seats of concurrent mid-only duels (`examples/random_duel.rs`):\n\n```no_run\n"
)]
#![cfg_attr(feature = "world", doc = include_str!("../examples/random_duel.rs"))]
#![cfg_attr(
    feature = "world",
    doc = "\n```\n\nRun it with `cargo run --release -p dotaoss_gym --example random_duel`; `examples/privileged_read.rs` shows a critic signal read through `Match<Privileged>` beside an actor policy that cannot."
)]
#![forbid(unsafe_code)]

#[cfg(feature = "world")]
mod envs;
mod error;
#[cfg(feature = "world")]
mod game;
#[cfg(feature = "world")]
mod hero_pool;
mod lockstep;
#[cfg(feature = "world")]
mod match_runner;
pub mod opponents;
mod parallel;
pub mod seed;
#[cfg(feature = "world")]
mod spec;
pub mod topology;
mod tournament;
pub mod workers;

/// Upper bound on structured chat lines accepted from one seat in one tick.
pub const MAX_LINES_PER_TICK: usize = dotaoss_proto::limits::MAX_ORDERS_PER_TICK;

#[cfg(feature = "world")]
pub use dotaoss_world::local::{
    LocalLobby, LocalMessage, PrivilegedAbility, PrivilegedBossClock, PrivilegedGlyph,
    PrivilegedItem, PrivilegedObjective, PrivilegedSeat, PrivilegedSnapshot, WalkState,
};
#[cfg(feature = "world")]
pub use dotaoss_world::{HeroVisionAudit, VisionCreditSource, VisionSourceKind};
#[cfg(feature = "world")]
pub use envs::Envs;
pub use error::GymError;
#[cfg(feature = "world")]
pub use game::{
    Access, CriticView, End, Game, MAX_ADVANCE_TICKS, MAX_ORDERS_PER_TICK, MAX_SEATS, Player,
    Privileged, Progress,
};
#[cfg(feature = "world")]
pub use hero_pool::{HeroPool, MAX_POOL_POSITIONS};
pub use lockstep::Lockstep;
#[cfg(feature = "world")]
pub use match_runner::{
    Checkpoint, Fault, Match, RefusalBucket, Refusals, ReplaySink, Report, Sit, Start, play,
};
pub use opponents::{Tally, TallyRecord};
pub use parallel::run_indexed;
pub use seed::{
    GameId, MAX_PLANS, MAX_SLOTS, Pairing, SplitMix64, derive_seed, paired_games, seat_seed,
};
#[cfg(feature = "world")]
pub use spec::{
    FULL_MAP_TRAINING_TICK_CAP, MAX_DEATH_LIMIT_OVERRIDE, MAX_SETUP_CHEATS, MAX_TICK_LIMIT,
    MatchSpec, SOLO_MID_TRAINING_TICK_CAP, SetupCheat,
};
pub use tournament::{MAX_PARALLEL, Tournament};
pub use workers::{Episode, MAX_QUEUE, MAX_THREADS, WorkerConfig, Workers};
