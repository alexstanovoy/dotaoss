//! Core combat: attacks, procs/orbs, casting lifecycle, illusions/aggro, and modifiers/stats.

#![expect(clippy::unwrap_used, reason = "integration test helpers")]
#![allow(clippy::float_arithmetic)]

mod attack_flight;
mod attack_procs;
mod attacks;
mod casting;
mod illusions_and_aggro;
mod modifiers_and_stats;
