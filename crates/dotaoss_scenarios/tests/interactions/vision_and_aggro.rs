//! Fog-of-war attack/cast reveal radius and AI-only summon order resistance.

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east};

/// Attacking from fog reveals a 200-unit circle around the attacker.
/// An ally standing 185 units from Sniper is revealed to the struck enemy, while an ally 230 units
/// away stays hidden.
#[test]
#[ignore = "pv3 RED: attack-from-fog reveal radius is 150 u instead of 200 u; live ally at 185 u visible true, ours SOFT false"]
fn attacking_from_fog_reveals_allies_within_200_units() {
    let (mut s, [sniper, ally_near, ally_far, foe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER)
            .east(0)
            .facing(arena_east(950))
            .level(20)
            .learn(Ab::TAKE_AIM, 4)
            .item("item_dragon_lance"),
        Seat::rad(HeroId::AXE)
            .offset(0, 185)
            .facing(arena_east(950))
            .level(1),
        Seat::rad(HeroId::SVEN)
            .offset(0, -230)
            .facing(arena_east(950))
            .level(1),
        Seat::dire(HeroId::AXE)
            .east(950)
            .facing(arena_east(-950))
            .level(20),
    ])
    .passive()
    .with_fog()
    .night()
    .build();
    s.advance(5.s());
    // Baseline: Sniper's 1100 night vision sees the enemy at 950u, while the enemy's 800 night
    // vision sees none of Radiant.
    s.observe_visible(foe, sniper).assert_false();
    s.observe_visible(foe, ally_near).assert_false();
    s.observe_visible(foe, ally_far).assert_false();

    s.hero(sniper).attack(foe);
    s.advance(500.ms());
    // Control: the attacker itself is revealed and the 230u ally stays outside the 200u circle.
    s.observe_visible(foe, sniper).assert_true();
    s.observe_visible(foe, ally_far).assert_false();
    // Guarded property: the 185u ally lies inside Dota's 200u fog-reveal radius.
    s.observe_visible(foe, ally_near).assert_true();
}

/// Casting a unit-targeted item from fog reveals the same 200-unit circle around the caster.
#[test]
#[ignore = "pv3 RED: cast-from-fog reveal radius is 150 u instead of 200 u; live ally at 185 u visible true, ours SOFT false"]
fn casting_unit_target_item_from_fog_reveals_allies_within_200_units() {
    let (mut s, [sniper, ally_near, ally_far, foe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER)
            .east(0)
            .facing(arena_east(850))
            .level(20)
            .items(["item_dagon_5", "item_aether_lens"]),
        Seat::rad(HeroId::AXE)
            .offset(0, 185)
            .facing(arena_east(850))
            .level(1),
        Seat::rad(HeroId::SVEN)
            .offset(0, -230)
            .facing(arena_east(850))
            .level(1),
        Seat::dire(HeroId::AXE)
            .east(850)
            .facing(arena_east(-850))
            .level(20),
    ])
    .passive()
    .with_fog()
    .night()
    .build();
    s.advance(5.s());
    s.observe_visible(foe, sniper).assert_false();
    s.observe_visible(foe, ally_near).assert_false();
    s.observe_visible(foe, ally_far).assert_false();

    s.hero(sniper)
        .use_item_on("item_dagon_5", foe)
        .until_damage_on(foe);
    s.advance(100.ms());
    s.observe_visible(foe, sniper).assert_true();
    s.observe_visible(foe, ally_far).assert_false();
    s.observe_visible(foe, ally_near).assert_true();
}
