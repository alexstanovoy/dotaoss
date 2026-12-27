//! Comprehensive Dota 7.42a (`build 7029`) live-oracle-verified scenario suite for
//! Terrorblade (`npc_dota_hero_terrorblade`).

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, SeatHandle, TestServer};

mod dotaoss_only;
mod interactions;
mod legacy_non_vscript;
mod metamorphosis_zeal_wave;
mod reflection_and_conjure;
mod stats_and_dark_unity;
mod sunder;

pub(super) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

/// Exact magical damage taken by a bare L1 Pudge (`27.00%` MR -> keep `7300/10000`), ceiled to
/// the wire integer per damage instance.
pub(super) const fn pudge_l1_magic(raw: i32) -> i32 {
    (raw * 7300 + 9999) / 10000
}

pub(super) fn tb_passive_vs_pudge(
    level: u8,
    skills: &[(Ab, u8)],
    dx: i32,
) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::TERRORBLADE).level(level).skills(skills),
        Seat::dire(HeroId::PUDGE)
            .east(dx)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build()
}
