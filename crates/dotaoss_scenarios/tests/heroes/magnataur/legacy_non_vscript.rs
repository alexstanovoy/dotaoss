//! Non-VScript legacy tests for Magnus (`reset_hero()` demo teardown helpers).
//! Kept intact so zero legacy coverage is lost; `reset_hero()` is a `dotaoss`-specific demo reset
//! primitive without a VScript oracle equivalent.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, StatusFlags as Sf, Vec2};
use dotaoss_scenarios::helpers::{arena_passive, passive_vs_pudge, rad};
use dotaoss_testkit::{DurationExt, Seat};

#[test]
fn skewer_reset_hero_teardown_releases_dragged_victim() {
    let (mut s, [magnus, foe]) = arena_passive([
        rad(HeroId::MAGNATAUR, 18, &[(Ab::SKEWER, 4)]).east(-300),
        Seat::dire(HeroId::PUDGE).east(-150),
    ]);
    let origin = s.view(magnus).pos;
    s.hero(magnus)
        .cast_on(Ab::SKEWER, origin + Vec2::from_ints(900, 0))
        .until_effect(foe, Ef::MAGNATAUR_SKEWER_IMPACT);
    let hp = s.view(foe).hp;
    s.hero(magnus).reset_hero();
    s.expect_no_effect(foe, Ef::MAGNATAUR_SKEWER_IMPACT);
    s.expect_no_status(foe, Sf::STUNNED);
    s.advance(0.5.s());
    assert!(s.view(foe).hp >= hp);
    s.expect_no_effect(foe, Ef::MAGNATAUR_SKEWER_SLOW);
}

#[test]
fn horn_toss_reset_hero_teardown_releases_airborne_victim() {
    let (mut s, [magnus, foe]) =
        passive_vs_pudge(HeroId::MAGNATAUR, 18, &[(Ab::REVERSE_POLARITY, 1)], 180);
    s.hero(magnus)
        .scepter()
        .cast(Ab::HORN_TOSS)
        .until_effect(foe, Ef::MAGNATAUR_HORN_TOSS);
    s.expect_status(foe, Sf::STUNNED);
    let hp = s.view(foe).hp;

    s.hero(magnus).reset_hero();
    s.expect_no_effect(foe, Ef::MAGNATAUR_HORN_TOSS);
    s.expect_no_status(foe, Sf::STUNNED);
    s.advance(1.s());
    assert!(s.view(foe).hp >= hp);
    s.expect_no_effect(foe, Ef::MAGNATAUR_HORN_TOSS_SLOW);
}
