//! Skywrath Mage (`npc_dota_hero_skywrath_mage`) Dota 7.42a (`build 7029`) behavioral E2E tests.

use dotaoss_proto::Fixed;

mod arcane_concussive_seal;
mod dotaoss_only;
mod legacy_non_vscript;
mod mystic_flare;
mod stats_scion;

pub(super) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}
