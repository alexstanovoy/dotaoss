//! Exhaustive causal E2E tests for Legion Commander (`npc_dota_hero_legion_commander`, Dota 7.42a build 7029).
//!
//! All standard gameplay scenarios run strictly through protocol orders + `dotaoss_proto::Cheat` via
//! `dotaoss_testkit` and assert exclusively via `observe()` so every test exports cleanly to
//! VScript (`DOTAOSS_EXPORT_VSCRIPT`) and cross-verifies against live Dota 7029.

mod courage_and_duel;
mod dotaoss_only;
mod legacy_non_vscript;
mod odds_and_press;
mod stats_outfight;

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, SeatHandle, TestServer};

pub(super) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

pub(super) fn lc_passive_vs(
    foe: HeroId,
    dx: i32,
    lvl: u8,
    skills: &[(Ab, u8)],
) -> (TestServer, [SeatHandle; 2]) {
    let mut lc = Seat::rad(HeroId::LEGION_COMMANDER);
    if lvl > 1 {
        lc = lc.level(lvl);
    }
    if !skills.is_empty() {
        lc = lc.skills(skills);
    }
    TestServer::arena([lc, Seat::dire(foe).east(dx)])
        .passive()
        .build()
}
