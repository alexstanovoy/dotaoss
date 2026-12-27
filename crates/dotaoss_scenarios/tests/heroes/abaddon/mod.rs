//! Exhaustive causal E2E tests for Abaddon (`npc_dota_hero_abaddon`, Dota 7.42a build 7029).
//!
//! All standard gameplay tests run strictly through protocol orders + `dotaoss_proto::Cheat` via
//! `dotaoss_testkit` and assert exclusively via `observe()` so every scenario exports cleanly to
//! VScript (`DOTAOSS_EXPORT_VSCRIPT`) and cross-verifies against live Dota 7029.

mod aphotic_shield;
mod borrowed_time;
mod curse_of_avernus;
mod dotaoss_only;
mod legacy_non_vscript;
mod mist_coil;
mod stats_innate;

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, SeatHandle, TestServer};

/// Held, no-auto-attack 1v1 arena: Radiant Abaddon vs Dire `foe` at `east(dx)`.
pub(super) fn abaddon_vs(
    foe: HeroId,
    dx: i32,
    lvl: u8,
    skills: &[(Ab, u8)],
) -> (TestServer, [SeatHandle; 2]) {
    let mut a = Seat::rad(HeroId::ABADDON).held().no_auto_attack();
    if lvl > 1 {
        a = a.level(lvl);
    }
    if !skills.is_empty() {
        a = a.skills(skills);
    }
    TestServer::arena([a, Seat::dire(foe).east(dx).held().no_auto_attack()]).build()
}

/// Passive (held + disarmed) 1v1 arena: Radiant Abaddon vs Dire `foe` at `east(dx)`.
pub(super) fn abaddon_passive_vs(
    foe: HeroId,
    dx: i32,
    lvl: u8,
    skills: &[(Ab, u8)],
) -> (TestServer, [SeatHandle; 2]) {
    let mut a = Seat::rad(HeroId::ABADDON);
    if lvl > 1 {
        a = a.level(lvl);
    }
    if !skills.is_empty() {
        a = a.skills(skills);
    }
    TestServer::arena([a, Seat::dire(foe).east(dx)])
        .passive()
        .build()
}
