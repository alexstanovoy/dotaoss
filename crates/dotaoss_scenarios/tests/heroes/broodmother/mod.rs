//! Exhaustive causal E2E tests for Broodmother (`npc_dota_hero_broodmother`, Dota 7.42a build 7029).
//!
//! Every scenario runs strictly through protocol orders + `dotaoss_proto::Cheat` via
//! `dotaoss_testkit` and asserts exclusively via `observe()` so every test exports cleanly to
//! VScript (`DOTAOSS_EXPORT_VSCRIPT`) and cross-verifies against live Dota 7029.

mod bite_snare;
mod dotaoss_only;
mod hunger_web;
mod spiderlings;
mod stats_innate;

use dotaoss_proto::{AbilityId as Ab, HeroId, Team, Vec2};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer, UnitHandle, offset};

pub(super) const SPIDERLING_KEY: &str = "npc_dota_broodmother_spiderling";

/// Standard held, no-auto-attack 1v1 arena: Radiant Broodmother vs Dire `foe` at `east(dx)`.
pub(super) fn brood_vs(
    foe: HeroId,
    dx: i32,
    lvl: u8,
    skills: &[(Ab, u8)],
) -> (TestServer, [SeatHandle; 2]) {
    let mut b = Seat::rad(HeroId::BROODMOTHER).held().no_auto_attack();
    if lvl > 1 {
        b = b.level(lvl);
    }
    if !skills.is_empty() {
        b = b.skills(skills);
    }
    TestServer::arena([b, Seat::dire(foe).east(dx).held().no_auto_attack()]).build()
}

/// Passive (held + disarmed) 1v1 arena: Radiant Broodmother vs Dire `foe` at `east(dx)`.
pub(super) fn brood_passive_vs(
    foe: HeroId,
    dx: i32,
    lvl: u8,
    skills: &[(Ab, u8)],
) -> (TestServer, [SeatHandle; 2]) {
    let mut b = Seat::rad(HeroId::BROODMOTHER);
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

/// Two endpoints of a Spinner's Snare vector cast centered at `at`, pointing 180u north.
/// Passing `start = at` ensures the wire passes through `at` in both Dota 7029 (which anchors
/// the vector at `start`) and DotaOSS.
pub(super) fn snare_at(at: Vec2) -> (Vec2, Vec2) {
    (at, offset(at, 0, 180))
}

/// Lands `count` exact attacks from `attacker` onto `victim` and stops immediately.
pub(super) fn land_hits(
    s: &mut TestServer,
    attacker: SeatHandle,
    victim: SeatHandle,
    count: usize,
) {
    for _ in 0..count {
        s.hero(attacker).attack(victim).until_hit_on(victim);
        s.hero(attacker).stop();
    }
}

/// Spawns spiderlings by casting `SPAWN_SPIDERLINGS` on a 1-HP demo creep at `near`, destroys
/// extras beyond the first, and returns the sole spiderling held in place.
/// `rank` must match Broodmother's current `SPAWN_SPIDERLINGS` level (1..=3 -> 4/5/6 spawns).
/// `existing` is the number of already-living spiderlings owned by `brood`.
pub(super) fn spawn_single_spiderling(
    s: &mut TestServer,
    brood: SeatHandle,
    near: Vec2,
    rank: u8,
    existing: u8,
) -> UnitHandle {
    let count = match rank {
        1 => 4u8,
        2 => 5,
        _ => 6,
    };
    let creep = s.spawn_demo_melee_creep(brood, Team::Dire, near);
    s.set_hp(creep, 1);
    s.unit(creep).hold();
    s.hero(brood)
        .refresh_hero(true, true)
        .cast_on(Ab::SPAWN_SPIDERLINGS, creep)
        .until_cast();
    s.wait_for_death(creep, 2.s());
    // Bind ALL newly spawned spiderlings BEFORE destroying extras, because destroying shifts ordinals.
    let mut spawned = Vec::with_capacity(usize::from(count));
    for idx in 0..count {
        spawned.push(s.summoned(brood, Ab::SPAWN_SPIDERLINGS, SPIDERLING_KEY, existing + idx));
    }
    let sp0 = spawned[0];
    s.unit(sp0).hold();
    for extra in &spawned[1..] {
        s.hero(brood).destroy(*extra);
    }
    s.advance(100.ms());
    sp0
}
