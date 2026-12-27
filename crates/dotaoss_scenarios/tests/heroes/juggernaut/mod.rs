//! Exhaustive causal E2E tests for Juggernaut (`npc_dota_hero_juggernaut`, Dota 7.42a build 7029).
//!
//! Gameplay scenarios run strictly through protocol orders + `dotaoss_proto::Cheat` via
//! `dotaoss_testkit` and assert via `observe()` so every scenario exports cleanly to VScript
//! (`DOTAOSS_EXPORT_VSCRIPT`) and cross-verifies against live Dota 7029.

mod blade_fury;
mod healing_ward_blade_dance;
mod legacy_non_vscript;
mod omnislash;
mod stats_bladeform;

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, SeatHandle, TestServer};

pub(super) const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

/// Passive (held + disarmed) 1v1 arena: Radiant Juggernaut vs Dire `foe` at `east(dx)`.
pub(super) fn jugg_passive_vs(
    foe: HeroId,
    dx: i32,
    lvl: u8,
    skills: &[(Ab, u8)],
) -> (TestServer, [SeatHandle; 2]) {
    let mut j = Seat::rad(HeroId::JUGGERNAUT);
    if lvl > 1 {
        j = j.level(lvl);
    }
    if !skills.is_empty() {
        j = j.skills(skills);
    }
    TestServer::arena([j, Seat::dire(foe).east(dx)])
        .passive()
        .build()
}
