//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified E2E scenario suite for Anti-Mage
//! (`npc_dota_hero_antimage`).

mod counterspell_void;
mod dotaoss_only;
mod legacy_non_vscript;
mod mana_break_blink;
mod stats_persecutor;

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, SeatHandle, TestServer};

pub(super) const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

/// Passive 1v1 arena: Radiant Anti-Mage at `ARENA_WEST` vs Dire Sven at `east(dx)`.
pub(super) fn am_vs_sven(lvl: u8, skills: &[(Ab, u8)], dx: i32) -> (TestServer, [SeatHandle; 2]) {
    let mut a = Seat::rad(HeroId::ANTIMAGE);
    if lvl > 1 {
        a = a.level(lvl);
    }
    if !skills.is_empty() {
        a = a.skills(skills);
    }
    TestServer::arena([a, Seat::dire(HeroId::SVEN).east(dx)])
        .passive()
        .build()
}
