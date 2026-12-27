//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified E2E tests for Razor
//! (`npc_dota_hero_razor`).
//!
//! Every test outside `legacy_non_vscript.rs` runs strictly through protocol orders +
//! `dotaoss_proto::Cheat` via `dotaoss_testkit`'s `observe()` API and cross-verifies against
//! live headless Dota 2 build 7029 (`tools/vscript_oracle.py`).

mod dotaoss_only;
mod eye_of_the_storm;
mod interactions;
mod legacy_non_vscript;
mod plasma_field;
mod static_link;
mod stats_and_unstable_current;
mod storm_surge;

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, SeatHandle, TestServer};

/// Integer fixed-point shorthand.
pub(super) const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

/// Passive 1v1 arena: Radiant Razor at `ARENA_WEST` vs Dire Axe at `east(dx)`.
pub(super) fn rz_passive_vs_axe(
    lvl: u8,
    skills: &[(Ab, u8)],
    dx: i32,
) -> (TestServer, [SeatHandle; 2]) {
    let mut r = Seat::rad(HeroId::RAZOR);
    if lvl > 1 {
        r = r.level(lvl);
    }
    if !skills.is_empty() {
        r = r.skills(skills);
    }
    TestServer::arena([r, Seat::dire(HeroId::AXE).east(dx)])
        .passive()
        .build()
}

/// Held (attack-capable, no-auto-attack) 1v1 arena: Razor vs ranged Dire Lion at `east(dx)`.
pub(super) fn rz_vs_lion(lvl: u8, skills: &[(Ab, u8)], dx: i32) -> (TestServer, [SeatHandle; 2]) {
    let mut r = Seat::rad(HeroId::RAZOR).held().no_auto_attack();
    if lvl > 1 {
        r = r.level(lvl);
    }
    if !skills.is_empty() {
        r = r.skills(skills);
    }
    TestServer::arena([r, Seat::dire(HeroId::LION).east(dx).held().no_auto_attack()]).build()
}

/// Exact magical damage taken by L1 Axe (`27.25%` MR -> keep `7275/10000`), ceiled.
pub(super) const fn axe_l1_magic(raw: i32) -> i32 {
    (raw * 7275 + 9999) / 10000
}

/// Exact magical damage taken by L1 Pudge (`27.00%` MR -> keep `7300/10000`).
pub(super) const fn pudge_l1_magic(raw: i32) -> i32 {
    (raw * 7300 + 9999) / 10000
}
