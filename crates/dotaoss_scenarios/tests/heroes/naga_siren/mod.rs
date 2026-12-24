//! Naga Siren (`npc_dota_hero_naga_siren`) Dota 7.42a (`build 7029`) comprehensive E2E suite.

use dotaoss_proto::Fixed;

mod dotaoss_only;
mod ensnare_reelin_riptide;
mod legacy_non_vscript;
mod song_of_the_siren;
mod stats_eelskin_mirror;

pub(super) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}
