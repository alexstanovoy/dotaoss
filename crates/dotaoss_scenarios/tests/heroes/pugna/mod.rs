//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified tests for Pugna (`npc_dota_hero_pugna`).

use dotaoss_proto::Fixed;

mod dotaoss_only;
mod legacy_non_vscript;
mod nether_blast_and_decrepify;
mod nether_ward_and_life_drain;
mod stats_oblivion;

pub(crate) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}
