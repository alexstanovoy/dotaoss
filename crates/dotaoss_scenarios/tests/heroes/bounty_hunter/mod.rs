//! End-to-end Dota 7.42a (`build 7029`) scenario suite for Bounty Hunter
//! (`npc_dota_hero_bounty_hunter`).

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, SeatHandle, TestServer};

mod dotaoss_only;
mod legacy_non_vscript;
mod shadow_walk;
mod shuriken_track;
mod stats_jinada;

pub(super) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

pub(super) fn bh_vs_lina(lvl: u8, skills: &[(Ab, u8)], dx: i32) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::BOUNTY_HUNTER).level(lvl).skills(skills),
        Seat::dire(HeroId::LINA).level(1).east(dx),
    ])
    .passive()
    .build()
}
