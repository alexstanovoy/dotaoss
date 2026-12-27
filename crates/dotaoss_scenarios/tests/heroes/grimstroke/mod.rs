//! Exhaustive causal E2E tests for Grimstroke (`npc_dota_hero_grimstroke`, Dota 7.42a build 7029).
//!
//! All standard gameplay scenarios run strictly through protocol orders + `dotaoss_proto::Cheat` via
//! `dotaoss_testkit` and assert exclusively via `observe()` so every test exports cleanly to
//! VScript (`DOTAOSS_EXPORT_VSCRIPT`) and cross-verifies against live Dota 7029.

mod dotaoss_only;
mod ink_swell_portrait_soulbind;
mod legacy_non_vscript;
mod stats_ink_trail;
mod stroke_and_phantom;

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, SeatHandle, TestServer};

pub(super) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

/// Held, no-auto-attack 1v1 arena: Radiant Grimstroke vs Dire `foe` at `east(dx)`.
pub(super) fn grim_vs(
    foe: HeroId,
    dx: i32,
    lvl: u8,
    skills: &[(Ab, u8)],
) -> (TestServer, [SeatHandle; 2]) {
    let mut g = Seat::rad(HeroId::GRIMSTROKE).held().no_auto_attack();
    if lvl > 1 {
        g = g.level(lvl);
    }
    if !skills.is_empty() {
        g = g.skills(skills);
    }
    TestServer::arena([g, Seat::dire(foe).east(dx).held().no_auto_attack()]).build()
}

/// Passive (held + disarmed) 1v1 arena: Radiant Grimstroke vs Dire `foe` at `east(dx)`.
pub(super) fn grim_passive_vs(
    foe: HeroId,
    dx: i32,
    lvl: u8,
    skills: &[(Ab, u8)],
) -> (TestServer, [SeatHandle; 2]) {
    let mut g = Seat::rad(HeroId::GRIMSTROKE);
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
