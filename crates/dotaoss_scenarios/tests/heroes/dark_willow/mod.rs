//! Exhaustive causal E2E tests for Dark Willow (`npc_dota_hero_dark_willow`, Dota 7.42a build 7029).
//!
//! All gameplay scenarios run strictly through protocol orders + `dotaoss_proto::Cheat` via
//! `dotaoss_testkit` and assert exclusively via `observe()` so every test exports cleanly to
//! VScript (`DOTAOSS_EXPORT_VSCRIPT`) and cross-verifies against live Dota 7029.

mod bedlam_terrorize;
mod bramble_maze;
mod cursed_crown;
mod dotaoss_only;
mod shadow_realm;
mod stats_pixie_dust;

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, SeatHandle, TestServer};

pub(super) const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

/// Passive (held + disarmed) 1v1 arena: Radiant Dark Willow vs Dire `foe` at `east(dx)`.
pub(super) fn dw_passive_vs(
    foe: HeroId,
    dx: i32,
    lvl: u8,
    skills: &[(Ab, u8)],
) -> (TestServer, [SeatHandle; 2]) {
    let mut d = Seat::rad(HeroId::DARK_WILLOW);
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
