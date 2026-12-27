//! Exhaustive causal E2E tests for Marci (`npc_dota_hero_marci`, Dota 7.42a build 7029).
//!
//! All gameplay scenarios run strictly through protocol orders + `dotaoss_proto::Cheat` via
//! `dotaoss_testkit` and assert exclusively via `observe()` so every test exports cleanly to
//! VScript (`DOTAOSS_EXPORT_VSCRIPT`) and cross-verifies against live Dota 7029.

mod bodyguard;
mod dispose;
mod dotaoss_only;
mod legacy_non_vscript;
mod rebound;
mod stats_delivery;
mod unleash;

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, SeatHandle, TestServer};

pub(super) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

pub(super) fn marci_passive_vs(
    foe: HeroId,
    dx: i32,
    lvl: u8,
    skills: &[(Ab, u8)],
) -> (TestServer, [SeatHandle; 2]) {
    let mut m = Seat::rad(HeroId::MARCI);
    if lvl > 1 {
        m = m.level(lvl);
    }
    if !skills.is_empty() {
        m = m.skills(skills);
    }
    TestServer::arena([m, Seat::dire(foe).east(dx)])
        .passive()
        .build()
}
