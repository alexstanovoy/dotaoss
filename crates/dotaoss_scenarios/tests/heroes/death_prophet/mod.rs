//! Exhaustive causal E2E tests for Death Prophet (`npc_dota_hero_death_prophet`, Dota 7.42a build 7029).
//!
//! All standard gameplay scenarios run strictly through protocol orders + `dotaoss_proto::Cheat` via
//! `dotaoss_testkit` and assert exclusively via `observe()` so every test exports cleanly to
//! VScript (`DOTAOSS_EXPORT_VSCRIPT`) and cross-verifies against live Dota 7029.

mod crypt_swarm_silence;
mod dotaoss_only;
mod exorcism;
mod legacy_non_vscript;
mod spirit_siphon;
mod stats_witchcraft;

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, SeatHandle, TestServer};

pub(super) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

/// Held, no-auto-attack 1v1 arena: Radiant Death Prophet vs Dire `foe` at `east(dx)`.
pub(super) fn dp_vs(
    foe: HeroId,
    dx: i32,
    lvl: u8,
    skills: &[(Ab, u8)],
) -> (TestServer, [SeatHandle; 2]) {
    let mut d = Seat::rad(HeroId::DEATH_PROPHET).held().no_auto_attack();
    if lvl > 1 {
        d = d.level(lvl);
    }
    if !skills.is_empty() {
        d = d.skills(skills);
    }
    TestServer::arena([d, Seat::dire(foe).east(dx).held().no_auto_attack()]).build()
}

/// Passive (held + disarmed) 1v1 arena: Radiant Death Prophet vs Dire `foe` at `east(dx)`.
pub(super) fn dp_passive_vs(
    foe: HeroId,
    dx: i32,
    lvl: u8,
    skills: &[(Ab, u8)],
) -> (TestServer, [SeatHandle; 2]) {
    let mut d = Seat::rad(HeroId::DEATH_PROPHET);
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
