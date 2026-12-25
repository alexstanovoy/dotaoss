//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified tests for Necrophos (`npc_dota_hero_necrolyte`).

use dotaoss_proto::Fixed;

mod death_pulse_and_seeker;
mod dotaoss_only;
mod ghost_shroud_and_heartstopper;
mod legacy_non_vscript;
mod reapers_scythe;
mod stats_sadist;

pub(crate) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}
