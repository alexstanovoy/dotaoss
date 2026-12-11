//! Divergences found by the projectile lane (bota-wave1-proj), verified against live Dota 7.42a
//! (build 6997) through the VScript oracle.
//! Dota run: `wip/bota-wave1-proj/scratch/oracle_tidal_wave_red.json`.

use bota_proto::{AbilityId as Ab, HeroId};
use bota_testkit::{DurationExt, Seat, TestServer, arena_east};

/// Kunkka's Tidal Wave (`radius` 750) strikes a hero 460 to the side of its course in Dota
/// (probes: 472 struck, 502 missed); bota reaches only `radius / 2` (375) plus the hull.
#[test]
#[ignore = "pv3 RED: W02 G-ARCH-4 motion"]
fn bota_bug_tidal_wave_strikes_a_hero_460_to_the_side() {
    let (mut s, [kunkka, _, aside]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA).level(7).shard(),
        Seat::dire(HeroId::AXE).offset(500, 100),
        Seat::dire(HeroId::SVEN).offset(500, 460),
    ])
    .passive()
    .build();
    let mark = s.checkpoint();
    s.hero(kunkka)
        .cast_on(Ab::TIDAL_WAVE, arena_east(500))
        .until_cast();
    s.advance(3.s());
    s.observe_damage_since(mark, aside)
        .by_ability(Ab::TIDAL_WAVE)
        .assert_gt(0);
}
