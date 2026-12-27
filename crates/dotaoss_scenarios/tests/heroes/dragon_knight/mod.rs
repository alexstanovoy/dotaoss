//! Exhaustive causal E2E tests for Dragon Knight (`npc_dota_hero_dragon_knight`, Dota 7.42a build 7029).
//!
//! Gameplay scenarios run strictly through protocol orders + `dotaoss_proto::Cheat` via
//! `dotaoss_testkit` and assert via `observe()` so every scenario exports cleanly to VScript
//! (`DOTAOSS_EXPORT_VSCRIPT`) and cross-verifies against live Dota 7029.

mod breathe_fire;
mod dotaoss_only;
mod dragon_tail;
mod elder_dragon_form;
mod legacy_non_vscript;
mod stats_dragon_blood;
mod wyrms_wrath_fireball;

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, SeatHandle, TestServer};

pub(super) const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

/// Passive (held + disarmed) 1v1 arena: Radiant Dragon Knight vs Dire `foe` at `east(dx)`.
pub(super) fn dk_passive_vs(
    foe: HeroId,
    dx: i32,
    lvl: u8,
    skills: &[(Ab, u8)],
) -> (TestServer, [SeatHandle; 2]) {
    let mut d = Seat::rad(HeroId::DRAGON_KNIGHT);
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
