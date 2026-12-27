//! Outworld Destroyer (`npc_dota_hero_obsidian_destroyer`, Dota 7.42a build 7029)
//! comprehensive black-box scenario suite.

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId, StatusFlags};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer};

mod arcane_orb;
mod astral_imprisonment;
mod dotaoss_only;
mod legacy_non_vscript;
mod objurgation_and_eclipse;
mod stats_and_equilibrium;

pub(super) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

pub(super) fn od_passive_vs_axe(
    lvl: u8,
    skills: &[(Ab, u8)],
    dx: i32,
) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::OBSIDIAN_DESTROYER)
            .level(lvl)
            .skills(skills),
        Seat::dire(HeroId::AXE).east(dx).level(1),
    ])
    .passive()
    .build()
}

pub(super) fn od_vs_axe(lvl: u8, skills: &[(Ab, u8)], dx: i32) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::OBSIDIAN_DESTROYER)
            .level(lvl)
            .skills(skills),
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
