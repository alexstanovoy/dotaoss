//! What the client is told of Outworld Destroyer beside live Dota 7.42a build 7029: a view is no `observe()`
//! property, so each value here was read off live by script and is quoted where it is compared.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId};
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: the icons of the mana Astral Imprisonment moved do not say how much: live Dota 7029 counts 211 on both heroes, dotaoss nothing"]
fn astral_imprisonment_counts_the_mana_it_moved() {
    let (mut s, [od, lina]) = TestServer::arena([
        Seat::rad(HeroId::OBSIDIAN_DESTROYER)
            .level(12)
            .learn(Ab::ASTRAL_IMPRISONMENT, 4),
        Seat::dire(HeroId::LINA).level(10).east(400),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    s.hero(od)
        .cast_on(Ab::ASTRAL_IMPRISONMENT, lina)
        .until_cast();
    s.advance(200.ms());
    s.observe(od)
        .has_effect(Ef::ASTRAL_MANA_STEAL_BUFF)
        .assert_true();
    let held = |s: &TestServer, seat, effect| {
        let row = s.view(seat).effect(effect).unwrap();
        (row.ticks_total.map(|t| t.count()), row.stacks)
    };
    assert_eq!(
        held(&s, od, Ef::ASTRAL_MANA_STEAL_BUFF),
        (Some(1800), Some(211))
    );
    assert_eq!(
        held(&s, lina, Ef::ASTRAL_MANA_STEAL_DEBUFF),
        (Some(1800), Some(211))
    );
}

#[test]
#[ignore = "pv3 RED: the button of Arcane Orb tells no mana cost: at 500 mana live Dota 7029 tells 100, 20% of it, dotaoss 0"]
fn arcane_orb_tells_the_mana_its_next_cast_takes() {
    let (mut s, [od, lina]) = TestServer::arena([
        Seat::rad(HeroId::OBSIDIAN_DESTROYER)
            .level(12)
            .learn(Ab::ARCANE_ORB, 4),
        Seat::dire(HeroId::LINA).level(10).east(400),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.hero(od).set_vitals(None, Some(500));
    s.advance(33.ms());
    s.observe(lina).alive.assert_true();
    assert_eq!(s.view(od).ability(Ab::ARCANE_ORB).mana_cost, Some(100));
}
