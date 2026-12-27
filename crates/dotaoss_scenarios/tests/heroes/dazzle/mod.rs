//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified scenarios for Dazzle (`npc_dota_hero_dazzle`).

mod dotaoss_only;
mod legacy_non_vscript;
mod nothl_projection;
mod nothl_projection_items;
mod poison_touch;
mod shadow_wave;
mod shallow_grave;
mod stats_weave;

use dotaoss_proto::{AbilityId as Ab, HeroId, StatusFlags};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer, UnitHandle};

pub(super) use dotaoss_scenarios::helpers::fx;

/// The soul `dazzle` has out in Nothl Projection.
pub(super) fn nothl_soul(s: &mut TestServer, dazzle: SeatHandle) -> UnitHandle {
    s.summoned(dazzle, Ab::NOTHL_PROJECTION, "npc_dota_hero_dazzle", 0)
}

/// Standard 1v1 arena: Radiant Dazzle at `ARENA_WEST` vs Dire Axe at `east(dx)`, both `held`
/// and `no_auto_attack` so only explicitly commanded attacks land.
pub(super) fn dazzle_vs_axe(
    lvl: u8,
    skills: &[(Ab, u8)],
    dx: i32,
) -> (TestServer, [SeatHandle; 2]) {
    let mut d = Seat::rad(HeroId::DAZZLE).held().no_auto_attack();
    if lvl > 1 {
        d = d.level(lvl);
    }
    if !skills.is_empty() {
        d = d.skills(skills);
    }
    TestServer::arena([d, Seat::dire(HeroId::AXE).east(dx).held().no_auto_attack()]).build()
}

/// Passive 1v1 arena (both heroes held + disarmed).
pub(super) fn dazzle_passive_vs_axe(
    lvl: u8,
    skills: &[(Ab, u8)],
    dx: i32,
) -> (TestServer, [SeatHandle; 2]) {
    let mut d = Seat::rad(HeroId::DAZZLE);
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
