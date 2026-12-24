//! What the client is told of Mirana beside live Dota 7.42a build 7029: a view is no `observe()`
//! property, so each value here was read off live by script and is quoted where it is compared.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId};
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: the end of the fade cuts the full length told of Moonlight Shadow, which its icon counts from: with 390 ticks left live Dota 7029 tells 540, dotaoss 495"]
fn moonlight_shadow_keeps_its_full_length_once_the_fade_is_over() {
    let (mut s, [mirana, axe]) = TestServer::arena([
        Seat::rad(HeroId::MIRANA)
            .level(18)
            .learn(Ab::MOONLIGHT_SHADOW, 3),
        Seat::dire(HeroId::AXE).east(3000),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    s.hero(mirana).cast(Ab::MOONLIGHT_SHADOW).until_cast();
    let clock = |s: &TestServer| {
        let shadow = s.view(mirana).effect(Ef::MOONLIGHT_SHADOW).unwrap();
        (
            shadow.ticks_left.unwrap().count(),
            shadow.ticks_total.unwrap().count(),
        )
    };
    s.advance(1.s());
    s.observe(mirana).invisible.assert_false();
    // Control: while it fades in.
    assert_eq!(clock(&s), (510, 540));
    s.advance(4.s());
    s.observe(mirana).invisible.assert_true();
    s.observe(axe).alive.assert_true();
    assert_eq!(clock(&s), (390, 540));
}
