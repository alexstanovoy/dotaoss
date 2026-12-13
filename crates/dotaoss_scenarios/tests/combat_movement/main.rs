//! Unified causal E2E test suite for shard `s08`:
//! attacks, attack classes, attack launch/evasion/pierce, attack procs, on-attack orbs,
//! illusions/aggro/tracking, casting/cast-start/banish-motion, auras/barriers/regen/talents/stats/modifiers,
//! movement/forced-motion/turning/orders/queue/inventory-movement, and client-server order legality parity.

#![allow(clippy::float_arithmetic)]

mod attack_procs;
mod attacks;
mod casting;
mod illusions_aggro;
mod modifiers_stats;
mod movement_orders;
mod on_attack;
mod order_legality;
