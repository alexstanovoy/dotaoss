//! Comprehensive Dota 7.42a (`build 7029`) scenario suite for Tidehunter (`npc_dota_hero_tidehunter`).

use dotaoss_proto::Fixed;

pub(super) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

mod anchor_smash;
mod dead_in_the_water;
mod dotaoss_only;
mod gush;
mod kraken_shell;
mod legacy_non_vscript;
mod ravage;
mod stats_leviathans_catch;
