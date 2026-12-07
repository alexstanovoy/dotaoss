//! E2E suite — Items, Shop, Courier, Reincarnation & Consumables E2E suite.
//!
//! Strictly protocol-only, tick-free, and causally synchronized via `bota_testkit`.

mod combining_disassembly_backpack;
mod consumables_tp_bottle;
mod courier;
mod item_support;
mod item_wave_a;
mod item_wave_b;
mod item_wave_c;
mod item_wave_d;
mod item_wave_e;
mod shop_economy;
mod stats_aoe_defenses;

use bota_proto::{HeroId, Vec2};
pub use bota_testkit::item;
use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatHandle, SeatSpec, TestServer};

/// Builds a 1v1 arena duel with Radiant `a` at [`ARENA_WEST`] and Dire `b` at [`ARENA_EAST`].
pub fn duel(a: HeroId, b: HeroId) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena_duel(a, b)
}

/// Builds a 1v1 match starting at both teams' home fountains (creeps disabled, all vision on,
/// fountain linger kept so shop/fountain tests start naturally at base).
pub fn fountain_duel(a: HeroId, b: HeroId) -> (TestServer, [SeatHandle; 2]) {
    TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .keep_fountain_linger()
        .seats([SeatSpec::radiant(a), SeatSpec::dire(b)])
        .build()
}

/// Builds a 1v1 match with Radiant `a` and Dire `b` separated by `distance` units east of
/// [`ARENA_WEST`], arena defaults enabled.
pub fn spaced_duel(a: HeroId, b: HeroId, distance: i32) -> (TestServer, [SeatHandle; 2]) {
    TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(a).at(ARENA_WEST),
            SeatSpec::dire(b).at(ARENA_WEST + Vec2::from_ints(distance, 0)),
        ])
        .build()
}

/// Builds a 2v1 arena match (`[rad_a, dire, rad_b]`) with Radiant ally at `ARENA_WEST + (0, 120)`.
pub fn team_arena(a: HeroId, foe: HeroId, ally: HeroId) -> (TestServer, [SeatHandle; 3]) {
    TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(a).at(ARENA_WEST),
            SeatSpec::dire(foe).at(ARENA_EAST),
            SeatSpec::radiant(ally).at(ARENA_WEST + Vec2::from_ints(0, 120)),
        ])
        .build()
}
