//! Protocol-only causal E2E tests for Winter Wyvern (`npc_dota_hero_winter_wyvern`, Dota 7.42a).
//!
//! Submodules cover base stats & Eldwurm's Edda innate, Arctic Burn (including Scepter toggle)
//! and Splinter Blast, Cold Embrace (including Shard) and Winter's Curse, and non-VScript legacy
//! coverage (including the known Dota 7.42a Eldwurm's Edda item-INT bug test).

use dotaoss_proto::Fixed;

mod arctic_burn_splinter;
mod dotaoss_only;
mod embrace_curse;
mod legacy_non_vscript;
mod stats_edda;

pub(super) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}
