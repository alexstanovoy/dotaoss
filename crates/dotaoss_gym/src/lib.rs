//! Train and evaluate bots against DotaOSS in-process.
//!
//! Everything a bot writer would otherwise build around [`dotaoss_world::local::LocalMatch`]
//! before the first experiment: many concurrent matches stepped on a pool of workers, a
//! seeding scheme that makes runs replay exactly, opponent scheduling, batch runners for
//! evaluation, and per-seat statistics. The gym knows no neural network, tensor library or
//! training algorithm: the caller owns the policy.
//!
//! # The pieces
//!
//! - [`Game`]: one lockstep match. Each seat gets exactly the stream its connection to a server
//!   would carry, and gives one order a tick or a batch of them ([`Game::step_batches`]: clients
//!   may issue several orders per turn); [`MatchSpec`] picks the map, heroes, rules, order
//!   delays, a scenario's setup cheats and the tick limit. The hidden state is behind [`Game::truth`], which exists only on
//!   `Game<Privileged>`: what a policy may read and what only training signals may read are
//!   different types. [`Game::step_shared`] tells the seats of a side one snapshot to share
//!   instead of a copy each: the way to step in process.
//! - [`Episode`]: the caller's code for one game of one slot (its match and whatever its seats'
//!   clients make of their streams), run on the [`Workers`]. [`SeatEpisode`] is a ready-made one:
//!   each seat's [`ClientSession`](dotaoss_client_sdk::ClientSession) folds its stream, the policy
//!   reads the sessions and answers with one order per seat.
//! - [`Lockstep`]: a fixed set of slots stepped together, each slot playing game after game
//!   (the next one starts on the worker, in the same job that finished the last). For training.
//! - [`Tournament`]: a finite plan of games, a batch at a time, finished games replaced from the
//!   plan. For evaluation with a batched policy. [`paired_games`] plans every opponent on both
//!   sides of every seed.
//! - [`run_indexed`]: whole games as parallel jobs, for bots that need no batching.
//! - [`opponents`]: weighted opponent mixtures drawn per game from its seed, recent outcomes,
//!   and prioritised scheduling by win rate.
//! - [`seed`]: the seeding scheme.
//!
//! # Determinism
//!
//! A run is a pure function of its seeds: a match's randomness comes from its spec's seed, every
//! episode runs on whichever worker is free but owns all its state, the shared state is
//! read-only, and drivers put results in position order. The same seeds give the same
//! trajectories whatever the worker count, queue size, pinning or machine load.
//!
//! # Bounds
//!
//! Every collection and loop has a documented upper bound ([`MAX_SLOTS`], [`MAX_THREADS`],
//! [`MAX_QUEUE`], [`MAX_PARALLEL`], [`MAX_PLANS`], [`MAX_ADVANCE_TICKS`], [`MAX_TICK_LIMIT`]…).
//! Drivers allocate at start; a step only moves episodes and actions (and, in a [`Lockstep`], each
//! slot's copy of the next plan) through pre-sized channels. Caller code must be bounded too: see
//! [`workers`].
//!
//! # Example
//!
//! Random bots on both seats of concurrent mid-only duels (`examples/random_duel.rs`):
//!
//! ```no_run
#![doc = include_str!("../examples/random_duel.rs")]
//! ```
//!
//! Run it with `cargo run --release -p dotaoss_gym --example random_duel`; `examples/privileged_read.rs`
//! shows a training signal read through `Game<Privileged>` beside a policy that cannot.

#![forbid(unsafe_code)]

#[cfg(feature = "world")]
mod episode;
mod error;
#[cfg(feature = "world")]
mod game;
mod lockstep;
pub mod opponents;
mod parallel;
#[cfg(feature = "world")]
mod seated;
pub mod seed;
#[cfg(feature = "world")]
mod spec;
pub mod topology;
mod tournament;
pub mod workers;

#[cfg(feature = "world")]
pub use dotaoss_world::local::{
    LocalLobby, LocalMessage, PrivilegedAbility, PrivilegedBossClock, PrivilegedGlyph,
    PrivilegedItem, PrivilegedObjective, PrivilegedSeat, PrivilegedSnapshot, WalkState,
};
#[cfg(feature = "world")]
pub use dotaoss_world::{HeroVisionAudit, VisionCreditSource, VisionSourceKind};
#[cfg(feature = "world")]
pub use episode::{
    EpisodeConfig, Finished, SeatActions, SeatBatches, SeatEpisode, SeatOrders, SpecFn,
};
pub use error::GymError;
#[cfg(feature = "world")]
pub use game::{
    Access, Advance, Game, MAX_ADVANCE_TICKS, MAX_LINES_PER_TICK, MAX_ORDERS_PER_TICK, MAX_SEATS,
    Player, Privileged, Truth,
};
pub use lockstep::Lockstep;
pub use parallel::run_indexed;
#[cfg(feature = "world")]
pub use seated::{MatchOutcome, MatchResult, Seated, Stepped, TeamStats, play_match};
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
