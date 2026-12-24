//! Protocol-only, oracle-clean E2E tests for Tusk (`npc_dota_hero_tusk`, Dota 7.42a build 7029).
//!
//! Organized by ability/subsystem; every test uses `observe()` and cross-verifies against
//! live headless Dota 7.42a (`tools/vscript_oracle.py`).

pub(crate) use dotaoss_scenarios::helpers::prelude::*;

mod dotaoss_only;
mod drinking_buddies;
mod ice_shards;
mod snowball;
mod stats_and_bitter_chill;
mod tag_team;
mod walrus_kick;
mod walrus_punch;

pub(crate) fn me() -> Seat {
    Seat::rad(Hero::TUSK).passive()
}

pub(crate) fn target_pudge(east: i32) -> Seat {
    Seat::dire(Hero::PUDGE).east(east).passive()
}

pub(crate) fn target_sven(east: i32) -> Seat {
    Seat::dire(Hero::SVEN).east(east).passive()
}

pub(crate) fn dire(hero: Hero, east: i32) -> Seat {
    Seat::dire(hero).east(east).passive()
}
