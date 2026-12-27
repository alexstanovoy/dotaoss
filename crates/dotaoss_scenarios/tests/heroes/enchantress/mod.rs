//! Exhaustive causal E2E tests for Enchantress (`npc_dota_hero_enchantress`, Dota 7.42a build 7029).
//!
//! All gameplay scenarios run strictly through protocol orders + `dotaoss_proto::Cheat` via
//! `dotaoss_testkit` and assert exclusively via `observe()` so every test exports cleanly to
//! VScript (`DOTAOSS_EXPORT_VSCRIPT`) and cross-verifies against live Dota 7029.

mod attendants_sproink_ult;
mod dotaoss_only;
mod enchant;
mod impetus;
mod legacy_non_vscript;
mod stats_innate;

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, SeatHandle, TestServer};

pub(super) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

/// Held, no-auto-attack 1v1 arena: Radiant Enchantress vs Dire `foe` at `east(dx)`.
pub(super) fn ench_vs(
    foe: HeroId,
    dx: i32,
    lvl: u8,
    skills: &[(Ab, u8)],
) -> (TestServer, [SeatHandle; 2]) {
    let mut e = Seat::rad(HeroId::ENCHANTRESS).held().no_auto_attack();
    if lvl > 1 {
        e = e.level(lvl);
    }
    if !skills.is_empty() {
        e = e.skills(skills);
    }
    TestServer::arena([e, Seat::dire(foe).east(dx).held().no_auto_attack()]).build()
}

/// Passive (held + disarmed) 1v1 arena: Radiant Enchantress vs Dire `foe` at `east(dx)`.
pub(super) fn ench_passive_vs(
    foe: HeroId,
    dx: i32,
    lvl: u8,
    skills: &[(Ab, u8)],
) -> (TestServer, [SeatHandle; 2]) {
    let mut e = Seat::rad(HeroId::ENCHANTRESS);
    if lvl > 1 {
        e = e.level(lvl);
    }
    if !skills.is_empty() {
        e = e.skills(skills);
    }
    TestServer::arena([e, Seat::dire(foe).east(dx)])
        .passive()
        .build()
}
