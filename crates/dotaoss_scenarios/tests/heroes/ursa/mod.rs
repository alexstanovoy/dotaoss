//! Ursa (`npc_dota_hero_ursa`) Dota 7.42a (`build 7029`) behavioral E2E tests.

use dotaoss_proto::Fixed;

mod earthshock_overpower;
mod enrage;
mod legacy_non_vscript;
mod stats_maul_fury;

pub(super) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}
