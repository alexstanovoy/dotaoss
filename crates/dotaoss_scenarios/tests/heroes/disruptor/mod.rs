//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified scenarios for Disruptor (`npc_dota_hero_disruptor`).

mod dotaoss_only;
mod glimpse;
mod kinetic_and_storm;
mod legacy_non_vscript;
mod stats_repulsion;
mod thunder_strike;

use dotaoss_proto::{AbilityId as Ab, HeroId, StatusFlags};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer};

pub(super) use dotaoss_scenarios::helpers::fx;

/// Standard 1v1 arena: Radiant Disruptor at `ARENA_WEST` vs Dire Axe at `east(dx)`, both `held`
/// and `no_auto_attack`.
pub(super) fn disruptor_vs_axe(
    lvl: u8,
    skills: &[(Ab, u8)],
    dx: i32,
) -> (TestServer, [SeatHandle; 2]) {
    let mut d = Seat::rad(HeroId::DISRUPTOR).held().no_auto_attack();
    if lvl > 1 {
        d = d.level(lvl);
    }
    if !skills.is_empty() {
        d = d.skills(skills);
    }
    TestServer::arena([d, Seat::dire(HeroId::AXE).east(dx).held().no_auto_attack()]).build()
}

/// Passive 1v1 arena (both heroes held + disarmed).
pub(super) fn disruptor_passive_vs_axe(
    lvl: u8,
    skills: &[(Ab, u8)],
    dx: i32,
) -> (TestServer, [SeatHandle; 2]) {
    let mut d = Seat::rad(HeroId::DISRUPTOR);
    if lvl > 1 {
        d = d.level(lvl);
    }
    if !skills.is_empty() {
        d = d.skills(skills);
    }
    TestServer::arena([d, Seat::dire(HeroId::AXE).east(dx)])
        .passive()
        .build()
}

/// Oracle-clean BKB activation (zero raw reads).
pub(super) fn use_bkb(s: &mut TestServer, seat: SeatHandle) {
    s.hero(seat)
        .item("item_black_king_bar")
        .use_item("item_black_king_bar")
        .until_cast();
    s.wait_for_status(seat, StatusFlags::DEBUFF_IMMUNE, 1.s());
}
