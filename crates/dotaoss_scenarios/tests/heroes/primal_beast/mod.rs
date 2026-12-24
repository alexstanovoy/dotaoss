//! Primal Beast (`npc_dota_hero_primal_beast`) comprehensive Dota 7.42a (`build 7029`) scenario suite.

use dotaoss_proto::Fixed;

pub(crate) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

mod dotaoss_only;
mod legacy_non_vscript;
mod onslaught;
mod pulverize;
mod stats_colossal;
mod trample_rock_throw;
mod uproar;
