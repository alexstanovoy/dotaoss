//! End-to-end Dota 7.42a (`build 7029`) scenario suite for Dawnbreaker
//! (`npc_dota_hero_dawnbreaker`).

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, SeatHandle, TestServer};

mod dotaoss_only;
mod hammer_guardian;
mod legacy_non_vscript;
mod starbreaker_luminosity;
mod stats_break_of_dawn;

pub(super) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

pub(super) fn db_night_vs_lina(
    lvl: u8,
    skills: &[(Ab, u8)],
    dx: i32,
) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::DAWNBREAKER).level(lvl).skills(skills),
        Seat::dire(HeroId::LINA).level(1).east(dx),
    ])
    .night()
    .passive()
    .build()
}
