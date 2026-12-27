//! Exhaustive causal E2E tests for Bristleback (`npc_dota_hero_bristleback`, Dota 7.42a build 7029).
//!
//! All gameplay scenarios run strictly through protocol orders + `dotaoss_proto::Cheat` via
//! `dotaoss_testkit` and assert exclusively via `observe()` so every test exports cleanly to
//! VScript (`DOTAOSS_EXPORT_VSCRIPT`) and cross-verifies against live Dota 7029.

mod bristleback_passive_scepter;
mod dotaoss_only;
mod nasal_goo_hairball;
mod quill_spray;
mod stats_prickly;
mod warpath;

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId, Vec2};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer};

pub(super) const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

/// Held, no-auto-attack 1v1 arena: Radiant Bristleback vs Dire `foe` at `east(dx)`.
pub(super) fn bb_vs(
    foe: HeroId,
    dx: i32,
    lvl: u8,
    skills: &[(Ab, u8)],
) -> (TestServer, [SeatHandle; 2]) {
    let mut b = Seat::rad(HeroId::BRISTLEBACK).held().no_auto_attack();
    if lvl > 1 {
        b = b.level(lvl);
    }
    if !skills.is_empty() {
        b = b.skills(skills);
    }
    TestServer::arena([b, Seat::dire(foe).east(dx).held().no_auto_attack()]).build()
}

/// Passive (held + disarmed) 1v1 arena: Radiant Bristleback vs Dire `foe` at `east(dx)`.
pub(super) fn bb_passive_vs(
    foe: HeroId,
    dx: i32,
    lvl: u8,
    skills: &[(Ab, u8)],
) -> (TestServer, [SeatHandle; 2]) {
    let mut b = Seat::rad(HeroId::BRISTLEBACK);
    if lvl > 1 {
        b = b.level(lvl);
    }
    if !skills.is_empty() {
        b = b.skills(skills);
    }
    TestServer::arena([b, Seat::dire(foe).east(dx)])
        .passive()
        .build()
}

/// Permanently faces `seat` from `home` toward `dir_point` in both `dotaoss` and live Dota 7029.
/// Walking briefly updates Dota's internal `m_flDesiredYaw` (unlike `SetForwardVector` alone,
/// which snaps back to spawn yaw on subsequent ticks when the hero is not stunned).
pub(super) fn face_permanently(s: &mut TestServer, seat: SeatHandle, home: Vec2, dir_point: Vec2) {
    s.hero(seat).move_to(dir_point);
    s.advance(350.ms());
    s.hero(seat).hold().at(home).hold();
}
