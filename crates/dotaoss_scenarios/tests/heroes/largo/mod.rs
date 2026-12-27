//! Exhaustive causal E2E tests for Largo (`npc_dota_hero_largo`, Dota 7.42a build 7029).
//!
//! All standard gameplay scenarios run strictly through protocol orders + `dotaoss_proto::Cheat` via
//! `dotaoss_testkit` and assert exclusively via `observe()` so every test exports cleanly to
//! VScript (`DOTAOSS_EXPORT_VSCRIPT`) and cross-verifies against live Dota 7029.

mod amphibian_rhapsody;
mod dotaoss_only;
mod legacy_non_vscript;
mod lick_stomp_croak;
mod stats_encore;

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, SeatHandle, TestServer};

pub(super) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

/// Passive (held + disarmed) 1v1 arena: Radiant Largo vs Dire `foe` at `east(dx)`.
pub(super) fn largo_passive_vs(
    foe: HeroId,
    dx: i32,
    lvl: u8,
    skills: &[(Ab, u8)],
) -> (TestServer, [SeatHandle; 2]) {
    let mut l = Seat::rad(HeroId::LARGO);
    if lvl > 1 {
        l = l.level(lvl);
    }
    if !skills.is_empty() {
        l = l.skills(skills);
    }
    TestServer::arena([l, Seat::dire(foe).east(dx)])
        .passive()
        .build()
}
