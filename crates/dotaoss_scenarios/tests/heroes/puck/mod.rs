//! Puck (`npc_dota_hero_puck`) comprehensive Dota 7.42a (`build 7029`) scenario suite.

use dotaoss_proto::Fixed;

pub(crate) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

mod dotaoss_only;
mod dream_coil;
mod illusory_orb_jaunt;
mod legacy_non_vscript;
mod phase_shift;
mod stats_puckish;
mod waning_rift;
