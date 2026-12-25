//! Comprehensive Dota 7.42a (`build 7029`) scenario suite for Spectre (`npc_dota_hero_spectre`).

use dotaoss_proto::Fixed;

pub(super) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

mod dispersion;
mod dotaoss_only;
mod legacy_non_vscript;
mod shadow_step_haunt_reality;
mod spectral_dagger;
mod stats_desolate;
