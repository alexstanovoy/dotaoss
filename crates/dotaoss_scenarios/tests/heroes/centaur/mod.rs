//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified E2E tests for Centaur Warrunner
//! (`npc_dota_hero_centaur`).
//!
//! Every test outside `legacy_non_vscript.rs` runs strictly through protocol orders +
//! `dotaoss_proto::Cheat` via `dotaoss_testkit`'s `observe()` API and cross-verifies against
//! live headless Dota 2 build 7029 (`tools/vscript_oracle.py`).

mod dotaoss_only;
mod double_edge;
mod hoof_stomp;
mod interactions;
mod legacy_non_vscript;
mod retaliate;
mod stampede_and_work_horse;
mod stats_and_horsepower;

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, SeatHandle, TestServer};

/// Integer fixed-point shorthand.
pub(super) const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

/// Passive 1v1 arena: Radiant Centaur at `ARENA_WEST` vs Dire Axe at `east(dx)`.
pub(super) fn cw_passive_vs_axe(
    lvl: u8,
    skills: &[(Ab, u8)],
    dx: i32,
) -> (TestServer, [SeatHandle; 2]) {
    let mut c = Seat::rad(HeroId::CENTAUR);
    if lvl > 1 {
        c = c.level(lvl);
    }
    if !skills.is_empty() {
        c = c.skills(skills);
    }
    TestServer::arena([c, Seat::dire(HeroId::AXE).east(dx)])
        .passive()
        .build()
}

/// Held (attack-capable, no-auto-attack) 1v1 arena: Centaur vs ranged Dire Lion at `east(dx)`.
/// Lion has 3.0 armor and zero innate melee damage block.
pub(super) fn cw_vs_lion(lvl: u8, skills: &[(Ab, u8)], dx: i32) -> (TestServer, [SeatHandle; 2]) {
    let mut c = Seat::rad(HeroId::CENTAUR).held().no_auto_attack();
    if lvl > 1 {
        c = c.level(lvl);
    }
    if !skills.is_empty() {
        c = c.skills(skills);
    }
    TestServer::arena([c, Seat::dire(HeroId::LION).east(dx).held().no_auto_attack()]).build()
}

/// Exact magical damage taken by L1 Axe (`27.25%` MR -> keep `7275/10000`), ceiled to wire int.
pub(super) const fn axe_l1_magic(raw: i32) -> i32 {
    (raw * 7275 + 9999) / 10000
}

/// Exact magical damage taken by L1 Axe under BKB (`+60%` MR mult -> keep `2910/10000`).
pub(super) const fn axe_l1_bkb_magic(raw: i32) -> i32 {
    (raw * 2910 + 9999) / 10000
}

/// Exact physical damage taken by L1 Lion (`3.0` armor -> mult `100 / 118`), ceiled.
pub(super) const fn lion_l1_phys(raw: i32) -> i32 {
    (raw * 100 + 117) / 118
}
