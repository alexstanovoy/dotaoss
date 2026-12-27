//! Leshrac (`npc_dota_hero_leshrac`, Dota 7.42a build 7029) oracle-verified scenario suite.

mod diabolic_edict;
mod dotaoss_only;
mod legacy_non_vscript;
mod lightning_and_nihilism;
mod pulse_nova;
mod split_earth;
mod stats_defilement;

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId, StatusFlags};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer};

pub(super) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

pub(super) fn leshrac_passive_vs_axe(
    lvl: u8,
    skills: &[(Ab, u8)],
    dx: i32,
) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::LESHRAC).level(lvl).skills(skills),
        Seat::dire(HeroId::AXE).east(dx).level(1),
    ])
    .passive()
    .build()
}

pub(super) fn leshrac_vs_axe(
    lvl: u8,
    skills: &[(Ab, u8)],
    dx: i32,
) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::LESHRAC).level(lvl).skills(skills),
        Seat::dire(HeroId::AXE)
            .east(dx)
            .level(1)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build()
}

pub(super) fn use_bkb(s: &mut TestServer, seat: SeatHandle) {
    s.hero(seat).use_item("item_black_king_bar").until_cast();
    s.wait_for_status(seat, StatusFlags::DEBUFF_IMMUNE, 1.s());
}
