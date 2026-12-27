//! What the client is told about Broodmother: her brood's bar, her marks and the reach of her casts.

use dotaoss_proto::{AbilityId as Ab, DamageKind, EffectId as Ef, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::summons;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer};

use super::spawn_single_spiderling;

#[test]
#[ignore = "pv3 RED: a Spiderling's bar is empty: live [Poison Sting, Spawn Spiderite], dotaoss []"]
fn spiderling_shows_its_two_passives() {
    let (mut s, [brood]) = TestServer::arena([Seat::rad(HeroId::BROODMOTHER)
        .level(10)
        .learn(Ab::SPAWN_SPIDERLINGS, 1)
        .passive()])
    .build();
    assert_eq!(s.view(brood).ability(Ab::SPAWN_SPIDERLINGS).level, Some(1));
    let spiderling = spawn_single_spiderling(&mut s, brood, ARENA_WEST, 1, 0);
    s.advance(100.ms());
    let hatched = s.unit_view(spiderling);
    let shown = hatched.abilities.iter().filter(|a| a.visible());
    let keys: Vec<_> = shown.map(|a| a.id.key().unwrap_or_default()).collect();
    assert_eq!(
        keys,
        ["broodmother_poison_sting", "broodmother_spawn_spiderite"]
    );
}

#[test]
#[ignore = "pv3 RED: a second Spawn Spiderlings renews the first mark: live two marks side by side, dotaoss one"]
fn each_spawn_spiderlings_cast_lays_its_own_mark() {
    let (mut s, [brood, foe]) = TestServer::arena([
        Seat::rad(HeroId::BROODMOTHER)
            .level(18)
            .learn(Ab::SPAWN_SPIDERLINGS, 1)
            .passive(),
        Seat::dire(HeroId::LION)
            .east(500)
            .level(18)
            .items(["item_heart"; 2])
            .passive(),
    ])
    .build();
    let marks = |s: &TestServer| s.view(foe).effect_count(Ef::SPAWN_SPIDERLINGS);
    for marked in 1..=2 {
        s.hero(brood)
            .refresh_hero(true, true)
            .cast_on(Ab::SPAWN_SPIDERLINGS, foe)
            .until_cast();
        s.advance(1.s());
        assert_eq!(marks(&s), marked);
    }
}

#[test]
#[ignore = "pv3 RED: a cast range bonus is missing from the told reach: live 1100 with an Aether Lens, dotaoss 900"]
fn spawn_spiderlings_reach_includes_an_aether_lens() {
    let (mut s, [brood]) = TestServer::arena([Seat::rad(HeroId::BROODMOTHER)
        .level(10)
        .learn(Ab::SPAWN_SPIDERLINGS, 1)])
    .build();
    let reach = |s: &TestServer| s.view(brood).ability(Ab::SPAWN_SPIDERLINGS).range();
    assert_eq!(reach(&s), Some(900));
    s.hero(brood).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(reach(&s), Some(1100));
}

/// Two casts on one foe lay two marks, and both hatch when it dies.
#[test]
#[ignore = "pv3 RED: only one of two Spawn Spiderlings marks hatches: a foe killed under both leaves 8 Spiderlings live, 4 in dotaoss"]
fn a_foe_under_two_spawn_spiderlings_marks_hatches_both_broods() {
    let (mut s, [brood, once, twice]) = TestServer::arena([
        Seat::rad(HeroId::BROODMOTHER)
            .level(18)
            .learn(Ab::SPAWN_SPIDERLINGS, 1)
            .passive(),
        Seat::dire(HeroId::LION)
            .east(500)
            .level(18)
            .items(["item_heart"; 2])
            .passive(),
        Seat::dire(HeroId::LINA)
            .at(dotaoss_testkit::arena_offset(500, 400))
            .level(18)
            .items(["item_heart"; 2])
            .passive(),
    ])
    .build();
    let mut hatch = |foe, casts: u8| {
        for _ in 0..casts {
            s.hero(brood)
                .refresh_hero(true, true)
                .cast_on(Ab::SPAWN_SPIDERLINGS, foe)
                .until_cast();
            s.advance(1.s());
        }
        let before = summons(&s, brood, Ab::SPAWN_SPIDERLINGS).len();
        s.hero(brood).hit(foe, 20_000, DamageKind::Pure);
        s.advance(500.ms());
        summons(&s, brood, Ab::SPAWN_SPIDERLINGS).len() - before
    };
    assert_eq!(hatch(once, 1), 4);
    assert_eq!(hatch(twice, 2), 8);
}
