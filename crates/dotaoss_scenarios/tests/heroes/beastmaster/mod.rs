//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified E2E tests for Beastmaster
//! (`npc_dota_hero_beastmaster`).
//!
//! Every test outside `legacy_non_vscript.rs` runs strictly through protocol orders +
//! `dotaoss_proto::Cheat` via `dotaoss_testkit`'s `observe()` API and cross-verifies against
//! live headless Dota 2 build 7029 (`tools/vscript_oracle.py`).

mod dotaoss_only;
mod interactions;
mod legacy_non_vscript;
mod primal_roar;
mod stats_and_inner_beast;
mod summons;
mod wild_axes;

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, SeatHandle, TestServer};

/// Integer fixed-point shorthand.
pub(super) const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

/// Passive 1v1 arena: Radiant Beastmaster at `ARENA_WEST` vs Dire Axe at `east(dx)`.
pub(super) fn bm_passive_vs_axe(
    lvl: u8,
    skills: &[(Ab, u8)],
    dx: i32,
) -> (TestServer, [SeatHandle; 2]) {
    let mut b = Seat::rad(HeroId::BEASTMASTER);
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

/// Held (attack-capable, no-auto-attack) 1v1 arena: Beastmaster vs Dire Lion at `east(dx)`.
/// Uses ranged Lion (armor 3.0, zero innate melee damage block) for exact physical hit checks.
pub(super) fn bm_vs_lion(lvl: u8, skills: &[(Ab, u8)], dx: i32) -> (TestServer, [SeatHandle; 2]) {
    let mut b = Seat::rad(HeroId::BEASTMASTER).held().no_auto_attack();
    if lvl > 1 {
        b = b.level(lvl);
    }
    if !skills.is_empty() {
        b = b.skills(skills);
    }
    TestServer::arena([b, Seat::dire(HeroId::LION).east(dx).held().no_auto_attack()]).build()
}

/// Exact magical damage taken by L1 Axe (`25%` base MR + `18 INT * 0.125% = 27.25%` MR,
/// keep = `7275/10000`), ceiled to wire integer per single damage instance.
pub(super) const fn axe_l1_magic(raw: i32) -> i32 {
    (raw * 7275 + 9999) / 10000
}

/// Exact magical damage taken by L1 Axe under BKB (`+60%` MR multiplicative -> keep `2910/10000`).
pub(super) const fn axe_l1_bkb_magic(raw: i32) -> i32 {
    (raw * 2910 + 9999) / 10000
}

/// Exact magical damage taken by L1 Pudge (`27.00%` MR -> keep `7300/10000`).
pub(super) const fn pudge_l1_magic(raw: i32) -> i32 {
    (raw * 7300 + 9999) / 10000
}

/// Exact magical damage taken by L1 Sven (`27.00%` MR -> keep `7300/10000`).
pub(super) const fn sven_l1_magic(raw: i32) -> i32 {
    (raw * 7300 + 9999) / 10000
}

/// Lands one exact auto-attack from `attacker` onto `victim` and stops immediately.
pub(super) fn land_one_hit(s: &mut TestServer, attacker: SeatHandle, victim: SeatHandle) {
    s.hero(attacker).attack(victim).until_hit_on(victim);
    s.hero(attacker).stop();
}
