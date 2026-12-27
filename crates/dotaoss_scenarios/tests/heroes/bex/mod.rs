//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified scenarios for Bex & Bogg (`npc_dota_hero_bex`).

mod cosmic_horrors;
mod dotaoss_only;
mod eldritch_grasp;
mod howling_mass_engorge;
mod interactions;
mod shriek;
mod stats_madness;
mod tendril;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, StatusFlags};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer, arena_east};

pub(super) use dotaoss_scenarios::helpers::fx;

/// Standard 1v1 arena: Radiant Bex at `ARENA_WEST` vs Dire Axe at `east(dx)`, both `held`
/// and `no_auto_attack` so only explicitly commanded attacks land.
pub(super) fn bex_vs_axe(lvl: u8, skills: &[(Ab, u8)], dx: i32) -> (TestServer, [SeatHandle; 2]) {
    let mut b = Seat::rad(HeroId::BEX).held().no_auto_attack();
    if lvl > 1 {
        b = b.level(lvl);
    }
    if !skills.is_empty() {
        b = b.skills(skills);
    }
    TestServer::arena([b, Seat::dire(HeroId::AXE).east(dx).held().no_auto_attack()]).build()
}

/// Passive 1v1 arena (both heroes held + disarmed).
pub(super) fn bex_passive_vs_axe(
    lvl: u8,
    skills: &[(Ab, u8)],
    dx: i32,
) -> (TestServer, [SeatHandle; 2]) {
    let mut b = Seat::rad(HeroId::BEX);
    if lvl > 1 {
        b = b.level(lvl);
    }
    if !skills.is_empty() {
        b = b.skills(skills);
    }
    TestServer::arena([b, Seat::dire(HeroId::AXE).east(dx)])
        .passive()
        .build()
}

/// Oracle-clean BKB activation (zero raw reads, unlike `TestServer::activate_bkb`).
pub(super) fn use_bkb(s: &mut TestServer, seat: SeatHandle) {
    s.hero(seat)
        .item("item_black_king_bar")
        .use_item("item_black_king_bar")
        .until_cast();
    s.wait_for_status(seat, StatusFlags::DEBUFF_IMMUNE, 1.s());
}

/// Lands `count` exact auto-attacks from `attacker` onto `victim` causally.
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

/// Triggers active `BEX_MADNESS_DEBUFF` on `victim` via full R4 Shriek (`80` stacks) + Bex hits.
pub(super) fn trigger_madness_via_shriek(
    s: &mut TestServer,
    bex: SeatHandle,
    victim: SeatHandle,
    victim_dx: i32,
) {
    s.hero(bex)
        .cast_on(Ab::BEX_SHRIEK, arena_east(victim_dx))
        .until_cast();
    s.advance(4.2.s());
    s.hero(bex).attack(victim);
    s.wait_for_effect(victim, Ef::BEX_MADNESS_DEBUFF, 5.s());
    s.hero(bex).stop();
}
