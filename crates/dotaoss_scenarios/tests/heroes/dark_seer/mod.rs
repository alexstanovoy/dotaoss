//! Exhaustive causal E2E tests for Dark Seer (`npc_dota_hero_dark_seer`, Dota 7.42a build 7029).
//!
//! All standard gameplay tests run strictly through protocol orders + `dotaoss_proto::Cheat` via
//! `dotaoss_testkit` and assert exclusively via `observe()` so every scenario exports cleanly to
//! VScript (`DOTAOSS_EXPORT_VSCRIPT`) and cross-verifies against live Dota 7029.

mod dotaoss_only;
mod ion_shell;
mod legacy_non_vscript;
mod normal_punch_wall;
mod stats_innate;
mod vacuum_surge;

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, SeatHandle, TestServer};

/// Held, no-auto-attack 1v1 arena: Radiant Dark Seer vs Dire `foe` at `east(dx)`.
pub(super) fn ds_vs(
    foe: HeroId,
    dx: i32,
    lvl: u8,
    skills: &[(Ab, u8)],
) -> (TestServer, [SeatHandle; 2]) {
    let mut d = Seat::rad(HeroId::DARK_SEER).held().no_auto_attack();
    if lvl > 1 {
        d = d.level(lvl);
    }
    if !skills.is_empty() {
        d = d.skills(skills);
    }
    TestServer::arena([d, Seat::dire(foe).east(dx).held().no_auto_attack()]).build()
}

/// Passive (held + disarmed) 1v1 arena: Radiant Dark Seer vs Dire `foe` at `east(dx)`.
pub(super) fn ds_passive_vs(
    foe: HeroId,
    dx: i32,
    lvl: u8,
    skills: &[(Ab, u8)],
) -> (TestServer, [SeatHandle; 2]) {
    let mut d = Seat::rad(HeroId::DARK_SEER);
    if lvl > 1 {
        d = d.level(lvl);
    }
    if !skills.is_empty() {
        d = d.skills(skills);
    }
    TestServer::arena([d, Seat::dire(foe).east(dx)])
        .passive()
        .build()
}
