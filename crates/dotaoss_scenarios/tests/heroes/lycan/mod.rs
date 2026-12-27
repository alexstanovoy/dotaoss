//! Exhaustive causal E2E tests for Lycan (`npc_dota_hero_lycan`, Dota 7.42a build 7029).
//!
//! All gameplay scenarios run strictly through protocol orders + `dotaoss_proto::Cheat` via
//! `dotaoss_testkit` and assert exclusively via `observe()` so every test exports cleanly to
//! VScript (`DOTAOSS_EXPORT_VSCRIPT`) and cross-verifies against live Dota 7029.

mod dotaoss_only;
mod howl_feral;
mod legacy_non_vscript;
mod shapeshift_wolf_bite;
mod stats_pack_hunter;
mod summon_wolves;

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, SeatHandle, TestServer};

pub(super) const WOLF_KEYS: [&str; 4] = [
    "npc_dota_lycan_wolf1",
    "npc_dota_lycan_wolf2",
    "npc_dota_lycan_wolf3",
    "npc_dota_lycan_wolf4",
];

pub(super) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

/// Held, no-auto-attack 1v1 arena: Radiant Lycan vs Dire `foe` at `east(dx)`.
pub(super) fn lycan_vs(
    foe: HeroId,
    dx: i32,
    lvl: u8,
    skills: &[(Ab, u8)],
) -> (TestServer, [SeatHandle; 2]) {
    let mut l = Seat::rad(HeroId::LYCAN).held().no_auto_attack();
    if lvl > 1 {
        l = l.level(lvl);
    }
    if !skills.is_empty() {
        l = l.skills(skills);
    }
    TestServer::arena([l, Seat::dire(foe).east(dx).held().no_auto_attack()]).build()
}

/// Passive (held + disarmed) 1v1 arena: Radiant Lycan vs Dire `foe` at `east(dx)`.
pub(super) fn lycan_passive_vs(
    foe: HeroId,
    dx: i32,
    lvl: u8,
    skills: &[(Ab, u8)],
) -> (TestServer, [SeatHandle; 2]) {
    let mut l = Seat::rad(HeroId::LYCAN);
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
