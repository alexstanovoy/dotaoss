//! What the client is told about Slardar: cast range and passive modifier stacks. `observe()`
//! does not see them, so every value below was read off live Dota 7029.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: Corrosive Haze told reach omits Aether Lens cast range bonus (live GetEffectiveCastRange=1100; dotaoss view range=Some(900))"]
fn corrosive_haze_reach_includes_an_aether_lens() {
    // Live Dota 7029: slardar_amplify_damage GetEffectiveCastRange is 900 bare, 1100 with Aether Lens.
    let (mut s, [slardar, _]) = TestServer::arena([
        Seat::rad(HeroId::SLARDAR)
            .level(6)
            .learn(Ab::CORROSIVE_HAZE, 1),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .passive()
    .build();
    let reach = |s: &TestServer| s.view(slardar).ability(Ab::CORROSIVE_HAZE).range();
    assert_eq!(reach(&s), Some(900));
    s.hero(slardar).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(reach(&s), Some(1100));
}

#[test]
fn bash_counter_starts_at_zero_and_increments_on_hits() {
    let (mut s, [slardar, foe]) = TestServer::arena([
        Seat::rad(HeroId::SLARDAR)
            .level(7)
            .learn(Ab::BASH_OF_THE_DEEP, 4),
        Seat::dire(HeroId::AXE).east(120).item("item_heart"),
    ])
    .passive()
    .facing_each_other()
    .build();
    assert_eq!(
        s.view(slardar)
            .effect(Ef::SLARDAR_BASH_COUNTER)
            .unwrap()
            .stacks,
        Some(0)
    );
    s.hero(slardar).attack(foe).until_hit_on(foe);
    s.hero(slardar).stop();
    assert_eq!(
        s.view(slardar)
            .effect(Ef::SLARDAR_BASH_COUNTER)
            .unwrap()
            .stacks,
        Some(1)
    );
}
