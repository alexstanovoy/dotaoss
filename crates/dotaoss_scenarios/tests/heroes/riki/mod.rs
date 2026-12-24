//! Riki (`npc_dota_hero_riki`) Dota 7.42a (`build 7029`) behavioral E2E tests.

use dotaoss_proto::Fixed;

mod dotaoss_only;
mod legacy_non_vscript;
mod smoke_blink_strike;
mod stats_backstab_cloak;
mod tricks_of_the_trade;

pub(super) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}
