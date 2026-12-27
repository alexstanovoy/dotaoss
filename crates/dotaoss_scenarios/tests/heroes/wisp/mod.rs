//! Comprehensive Dota 7.42a (`build 7029`) live-oracle-verified scenario suite for
//! Io / Wisp (`npc_dota_hero_wisp`).

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, SeatHandle, TestServer};

mod dotaoss_only;
mod interactions;
mod legacy_non_vscript;
mod overcharge_and_relocate;
mod spirits;
mod stats_and_equilibrium;
mod tether;

pub(super) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

pub(super) fn io_passive_vs_pudge(
    level: u8,
    skills: &[(Ab, u8)],
    dx: i32,
) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::WISP).level(level).skills(skills),
        Seat::dire(HeroId::PUDGE)
            .east(dx)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build()
}
