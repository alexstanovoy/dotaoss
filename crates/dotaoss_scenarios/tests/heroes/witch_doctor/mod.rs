//! Comprehensive Dota 7.42a (`build 7029`) scenario suite for Witch Doctor
//! (`npc_dota_hero_witch_doctor`).

use dotaoss_proto::Fixed;

mod cask_voodoo;
mod dotaoss_only;
mod legacy_non_vscript;
mod maledict_ward;
mod stats_grisgris;

pub(super) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}
