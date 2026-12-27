//! Exhaustive causal E2E tests for Gyrocopter (`npc_dota_hero_gyrocopter`, Dota 7.42a build 7029).
//!
//! All standard gameplay tests run strictly through protocol orders + `dotaoss_proto::Cheat` via
//! `dotaoss_testkit` and assert exclusively via `observe()` so every scenario exports cleanly to
//! VScript (`DOTAOSS_EXPORT_VSCRIPT`) and cross-verifies against live Dota 7029.

mod call_down;
mod dotaoss_only;
mod flak_side_gunner;
mod homing_missile;
mod legacy_non_vscript;
mod rocket_barrage;
mod stats_afterburner;

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, SeatHandle, TestServer};

/// Held, no-auto-attack 1v1 arena: Radiant Gyrocopter vs Dire `foe` at `east(dx)`.
pub(super) fn gyro_vs(
    foe: HeroId,
    dx: i32,
    lvl: u8,
    skills: &[(Ab, u8)],
) -> (TestServer, [SeatHandle; 2]) {
    let mut g = Seat::rad(HeroId::GYROCOPTER).held().no_auto_attack();
    if lvl > 1 {
        g = g.level(lvl);
    }
    if !skills.is_empty() {
        g = g.skills(skills);
    }
    TestServer::arena([g, Seat::dire(foe).east(dx).held().no_auto_attack()]).build()
}

/// Passive (held + disarmed) 1v1 arena: Radiant Gyrocopter vs Dire `foe` at `east(dx)`.
pub(super) fn gyro_passive_vs(
    foe: HeroId,
    dx: i32,
    lvl: u8,
    skills: &[(Ab, u8)],
) -> (TestServer, [SeatHandle; 2]) {
    let mut g = Seat::rad(HeroId::GYROCOPTER);
    if lvl > 1 {
        g = g.level(lvl);
    }
    if !skills.is_empty() {
        g = g.skills(skills);
    }
    TestServer::arena([g, Seat::dire(foe).east(dx)])
        .passive()
        .build()
}
