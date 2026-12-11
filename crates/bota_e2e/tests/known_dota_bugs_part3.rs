//! Valve regressions confirmed on Dota 7.42a (build 6997).
//! Source: rule-parity hunter olive, branch ruleparity-olive be5d1686.

use bota_proto::{AbilityId as Ab, HeroId};
use bota_testkit::{DurationExt, Seat, TestServer};

/// Dota 7.42a lands no Scorched Earth damage pulses on an enemy hero inside its radius, while
/// the stock ability data and the 7.42 patch notes give every rank nonzero damage. `bota` deals
/// the damage through `crates/bota_server/src/game/systems/doom_bringer.rs:331`.
#[test]
fn dota_bug_scorched_earth_damages_enemy_heroes_in_its_radius() {
    let (mut s, [doom, sven]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .level(7)
            .learn(Ab::SCORCHED_EARTH, 4)
            .passive(),
        Seat::dire(HeroId::SVEN).east(130).passive(),
    ])
    .build();
    s.hero(doom).cast(Ab::SCORCHED_EARTH).until_cast();
    s.advance(2.s());
    s.observe(doom)
        .ability(Ab::SCORCHED_EARTH)
        .cooldown
        .assert_gt(0.ms());

    // Dota 7.42a is wrong to omit the damage pulses on an enemy hero inside Scorched Earth.
    s.observe_damage(sven)
        .by_ability(Ab::SCORCHED_EARTH)
        .expect_dota_bug(
            "dota-742a-scorched-earth-enemy-damage",
            "Scorched Earth must damage the enemy hero standing in its radius",
        )
        .assert_gt(0);
}
