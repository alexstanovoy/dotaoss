//! What the client is told of Slark beside live Dota 7.42a build 7029: a view is no `observe()`
//! property, so each value here was read off live by script and is quoted where it is compared.

use dotaoss_proto::{EffectId as Ef, HeroId};
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer};

fn rows(s: &TestServer, seat: SeatHandle, effect: Ef) -> Vec<Option<u32>> {
    s.view(seat)
        .effects
        .iter()
        .filter(|row| row.id == effect)
        .map(|row| row.stacks)
        .collect()
}

#[test]
#[ignore = "pv3 RED: every hit of Essence Shift puts an icon of its own on its victim, live Dota 7029 one that counts: after two hits live tells a count of 2, dotaoss two rows without one"]
fn essence_shift_is_one_icon_with_a_count_on_its_victim() {
    let (mut s, [slark, axe]) = TestServer::arena([
        Seat::rad(HeroId::SLARK).level(12),
        Seat::dire(HeroId::AXE).level(12).east(130),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    s.hero(slark).attack(axe).until_hit_on(axe);
    s.hero(slark).attack(axe).until_hit_on(axe);
    s.hero(slark).stop();
    s.advance(100.ms());
    s.observe(axe)
        .has_effect(Ef::ESSENCE_SHIFT_DEBUFF)
        .assert_true();
    assert_eq!(rows(&s, axe, Ef::ESSENCE_SHIFT_DEBUFF), [Some(2)]);
}

#[test]
#[ignore = "pv3 RED: the agility Essence Shift gives is not told as the one icon of live Dota 7029: after two hits live tells modifier_slark_essence_shift with a count of 2, dotaoss its rows one by one"]
fn the_agility_essence_shift_gives_is_one_icon_with_a_count_on_slark() {
    let (mut s, [slark, axe]) = TestServer::arena([
        Seat::rad(HeroId::SLARK).level(12),
        Seat::dire(HeroId::AXE).level(12).east(130),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    s.hero(slark).attack(axe).until_hit_on(axe);
    s.hero(slark).attack(axe).until_hit_on(axe);
    s.hero(slark).stop();
    s.advance(100.ms());
    s.observe(axe)
        .has_effect(Ef::ESSENCE_SHIFT_DEBUFF)
        .assert_true();
    let shifts: Vec<_> = s
        .view(slark)
        .effects
        .iter()
        .filter_map(|row| Some((dotaoss_core::effect_def(row.id)?.key, row.stacks)))
        .filter(|(key, _)| key.contains("essence_shift"))
        .collect();
    assert_eq!(shifts, [("modifier_slark_essence_shift", Some(2))]);
}
