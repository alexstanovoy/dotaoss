//! Protocol-only causal E2E tests for Tiny (`npc_dota_hero_tiny`, Dota 7.42a).
//!
//! Submodules cover base stats, Insurmountable innate and Grow passive,
//! Avalanche and Toss mechanics/talents/interactions, Tree Grab / Tree Throw /
//! Scepter Tree Volley, and non-VScript legacy coverage.

use dotaoss_proto::Fixed;

mod avalanche_toss;
mod dotaoss_only;
mod legacy_non_vscript;
mod stats_insurmountable_grow;
mod tree_grab_volley;

pub(super) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}
