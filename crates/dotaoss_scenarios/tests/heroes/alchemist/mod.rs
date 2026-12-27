//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified E2E scenario suite for Alchemist
//! (`npc_dota_hero_alchemist`).

mod acid_spray;
mod concoction_weaponry;
mod dotaoss_only;
mod legacy_non_vscript;
mod potion_rage;
mod stats_greed;

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, SeatHandle, TestServer};

pub(super) const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

/// Passive 1v1 arena: Radiant Alchemist at `ARENA_WEST` vs Dire Sven at `east(dx)`.
/// Both heroes are held with auto-attack disabled (no fake `DISARMED` flag).
pub(super) fn alch_vs_sven(lvl: u8, skills: &[(Ab, u8)], dx: i32) -> (TestServer, [SeatHandle; 2]) {
    let mut a = Seat::rad(HeroId::ALCHEMIST);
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
