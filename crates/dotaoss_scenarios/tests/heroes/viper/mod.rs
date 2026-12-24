//! Comprehensive Dota 7.42a (`build 7029`) scenario suite for Viper (`npc_dota_hero_viper`).

use dotaoss_proto::Fixed;

mod corrosive_dive_strike;
mod dotaoss_only;
mod legacy_non_vscript;
mod poison_nethertoxin;
mod stats_predator;

pub(super) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}
