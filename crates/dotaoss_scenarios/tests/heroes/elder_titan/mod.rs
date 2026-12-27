//! Exhaustive causal E2E tests for Elder Titan (`npc_dota_hero_elder_titan`, Dota 7.42a build 7029).
//!
//! All gameplay scenarios run strictly through protocol orders + `dotaoss_proto::Cheat` via
//! `dotaoss_testkit` and assert exclusively via `observe()` so every test exports cleanly to
//! VScript (`DOTAOSS_EXPORT_VSCRIPT`) and cross-verifies against live Dota 7029.

mod astral_spirit;
mod dotaoss_only;
mod earth_splitter;
mod echo_stomp;
mod legacy_non_vscript;
mod natural_order;
mod stats_momentum;

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, SeatHandle, TestServer};

pub(super) const SPIRIT_KEY: &str = "npc_dota_elder_titan_ancestral_spirit";

pub(super) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

/// Passive (held + disarmed) 1v1 arena: Radiant Elder Titan vs Dire `foe` at `east(dx)`.
pub(super) fn et_passive_vs(
    foe: HeroId,
    dx: i32,
    lvl: u8,
    skills: &[(Ab, u8)],
) -> (TestServer, [SeatHandle; 2]) {
    let mut et = Seat::rad(HeroId::ELDER_TITAN);
    if lvl > 1 {
        et = et.level(lvl);
    }
    if !skills.is_empty() {
        et = et.skills(skills);
    }
    TestServer::arena([et, Seat::dire(foe).east(dx)])
        .passive()
        .build()
}
