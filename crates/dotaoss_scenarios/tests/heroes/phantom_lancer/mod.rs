//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified scenarios for Phantom Lancer.

mod doppelganger;
mod dotaoss_only;
mod legacy_non_vscript;
mod phantom_rush_and_juxtapose;
mod spirit_lance;
mod stats_and_armaments;

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId, StatusFlags as Sf};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer};

pub(super) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

pub(super) fn pl_passive_vs_axe(
    level: u8,
    skills: &[(Ab, u8)],
    axe_east: i32,
) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::PHANTOM_LANCER)
            .level(level)
            .skills(skills),
        Seat::dire(HeroId::AXE).east(axe_east).level(1),
    ])
    .passive()
    .build()
}

pub(super) fn use_bkb(s: &mut TestServer, target: SeatHandle) {
    s.hero(target).use_item("item_black_king_bar").until_cast();
    s.wait_for_status(target, Sf::DEBUFF_IMMUNE, 1.s());
}
