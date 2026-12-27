//! Exhaustive causal E2E tests for Huskar (`npc_dota_hero_huskar`, Dota 7.42a build 7029).
//!
//! Gameplay scenarios run strictly through protocol orders + `dotaoss_proto::Cheat` via
//! `dotaoss_testkit` and assert via `observe()` so every scenario exports cleanly to VScript
//! (`DOTAOSS_EXPORT_VSCRIPT`) and cross-verifies against live Dota 7029.

mod berserkers_blood;
mod burning_spear;
mod dotaoss_only;
mod inner_fire;
mod legacy_non_vscript;
mod life_break;
mod stats_blood_magic;

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, SeatHandle, TestServer};

pub(super) const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

/// Passive (held + disarmed) 1v1 arena: Radiant Huskar vs Dire `foe` at `east(dx)`.
pub(super) fn huskar_passive_vs(
    foe: HeroId,
    dx: i32,
    lvl: u8,
    skills: &[(Ab, u8)],
) -> (TestServer, [SeatHandle; 2]) {
    let mut h = Seat::rad(HeroId::HUSKAR);
    if lvl > 1 {
        h = h.level(lvl);
    }
    if !skills.is_empty() {
        h = h.skills(skills);
    }
    TestServer::arena([h, Seat::dire(foe).east(dx)])
        .passive()
        .build()
}
