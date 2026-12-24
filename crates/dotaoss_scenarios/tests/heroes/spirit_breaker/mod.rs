//! Comprehensive Dota 7.42a (`build 7029`) scenario suite for Spirit Breaker
//! (`npc_dota_hero_spirit_breaker`).

use dotaoss_proto::Fixed;

mod bash_pocket_nether;
mod charge_bulldoze;
mod dotaoss_only;
mod legacy_non_vscript;
mod stats_bull_rush;

pub(super) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}
