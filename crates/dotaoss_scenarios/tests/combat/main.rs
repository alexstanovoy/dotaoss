//! Core combat: attacks, procs/orbs, casting lifecycle, illusions/aggro, and modifiers/stats.

#![cfg_attr(test, allow(clippy::unwrap_used))]
#![allow(clippy::float_arithmetic)]

mod attack_procs;
mod attacks;
mod casting;
mod illusions_and_aggro;
mod modifiers_and_stats;
