//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified tests for Warlock (`npc_dota_hero_warlock`).

use dotaoss_proto::Fixed;

mod dotaoss_only;
mod fatal_bonds_and_shadow_word;
mod legacy_non_vscript;
mod stats_eldritch;
mod upheaval_and_chaotic_offering;

pub(crate) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}
