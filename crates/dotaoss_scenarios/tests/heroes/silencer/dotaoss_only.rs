//! What the client is told of Silencer beside live Dota 7.42a build 7029: a view is no `observe()`
//! property, so each value here was read off live by script and is quoted where it is compared.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId};
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer, arena_east};

/// The rows of `effect` on a hero, in order: its full length in ticks and its count.
fn rows(s: &TestServer, seat: SeatHandle, effect: Ef) -> Vec<(Option<u32>, Option<u32>)> {
    s.view(seat)
        .effects
        .iter()
        .filter(|row| row.id == effect)
        .map(|row| (row.ticks_total.map(|t| t.count()), row.stacks))
        .collect()
}

#[test]
#[ignore = "pv3 RED: every second a silence holds Arcane Curse up is added to its full length, which its icon counts from: after 5 s of silence live Dota 7029 tells the 150 ticks it was last renewed for, dotaoss 330"]
fn an_arcane_curse_paused_by_a_silence_is_told_no_longer_than_it_was_put_on_for() {
    let (mut s, [silencer, axe]) = TestServer::arena([
        Seat::rad(HeroId::SILENCER)
            .level(12)
            .learn(Ab::ARCANE_CURSE, 4)
            .item("item_orchid"),
        Seat::dire(HeroId::AXE)
            .east(400)
            .item("item_heart")
            .item("item_heart"),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    s.hero(silencer)
        .cast_on(Ab::ARCANE_CURSE, arena_east(400))
        .until_cast();
    s.advance(1300.ms());
    s.hero(silencer)
        .use_item_on("item_orchid", axe)
        .until_cast();
    s.advance(6.s());
    // Control: the 5 s of silence have held it up, or its 6 s would be over.
    s.observe(axe).silenced.assert_false();
    s.observe(axe).has_effect(Ef::ARCANE_CURSE).assert_true();
    assert_eq!(rows(&s, axe, Ef::ARCANE_CURSE), [(Some(150), None)]);
}

#[test]
#[ignore = "pv3 RED: every hit of Glaives of Wisdom puts an icon of its own on Silencer, live Dota 7029 one that counts: after two hits live tells one row of 10 for 40 s, dotaoss two rows"]
fn stolen_intelligence_is_one_icon_with_a_count() {
    let (mut s, [silencer, axe]) = TestServer::arena([
        Seat::rad(HeroId::SILENCER)
            .level(12)
            .learn(Ab::GLAIVES_OF_WISDOM, 4),
        Seat::dire(HeroId::AXE)
            .east(400)
            .item("item_heart")
            .item("item_heart"),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    for _ in 0..2 {
        s.hero(silencer)
            .cast_on(Ab::GLAIVES_OF_WISDOM, axe)
            .until_hit_on(axe);
    }
    s.hero(silencer).stop();
    s.advance(100.ms());
    s.observe(axe)
        .has_effect(Ef::GLAIVES_INT_DEBUFF)
        .assert_true();
    assert_eq!(
        rows(&s, silencer, Ef::GLAIVES_INT_BUFF),
        [(Some(1200), Some(10))]
    );
}
