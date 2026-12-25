//! Comprehensive Dota 7.42a (`build 7029`) scenario suite for Void Spirit (`npc_dota_hero_void_spirit`).

use dotaoss_proto::Fixed;

pub(super) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

mod aether_remnant;
mod astral_step;
mod dissimilate;
mod dotaoss_only;
mod legacy_non_vscript;
mod resonant_pulse;
mod stats_intrinsic_edge;
