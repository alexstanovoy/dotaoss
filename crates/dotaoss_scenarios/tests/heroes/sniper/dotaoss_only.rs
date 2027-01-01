//! What the client is told about Sniper: the clock of his mark and the reach of his casts.

use dotaoss_scenarios::helpers::prelude::*;

use super::me;

#[test]
fn assassinates_mark_tells_its_four_seconds() {
    let (mut s, [sniper, foe]) = duel(
        me().level(12).learn(Ab::ASSASSINATE, 1),
        Seat::dire(Hero::LION).east(1500),
    );
    s.hero(sniper).cast_on(Ab::ASSASSINATE, foe);
    s.wait_until(2.s(), "Sniper sees Assassinate mark on foe", |s| {
        s.seen_hero(sniper, foe).has_effect(Ef::ASSASSINATE_TARGET)
    });
    s.advance(500.ms());
    assert!(
        !s.view(foe).has_effect(Ef::ASSASSINATE_TARGET),
        "victim must not see Sniper's caster-side Assassinate mark"
    );
    let mark = s
        .seen_hero(sniper, foe)
        .effect(Ef::ASSASSINATE_TARGET)
        .expect("marked");
    assert!(mark.stacks.is_none(), "the mark is not counted");
    let clock = s
        .seen_hero(sniper, foe)
        .effect_duration(Ef::ASSASSINATE_TARGET);
    assert_eq!(clock, Some(4.s()));
}

#[test]
fn concussive_grenade_reach_includes_an_aether_lens() {
    let (mut s, [sniper]) = arena_of([me().level(12).shard()]);
    let reach = |s: &TestServer| s.view(sniper).ability(Ab::CONCUSSIVE_GRENADE).range();
    assert_eq!(reach(&s), Some(600));
    s.hero(sniper).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(reach(&s), Some(800));
}

/// Live Dota 7.42a (`build 7029`): Concussive Grenade lays a single modifier
/// (`modifier_sniper_concussive_grenade_slow`, duration 3.0s) carrying both the slow and disarm;
/// no separate `modifier_disarmed` row is laid beside it.
#[test]
fn concussive_grenade_lays_only_its_own_debuff_without_extra_disarmed_row() {
    let (mut s, [sniper, foe]) = duel(
        me().level(12).shard(),
        Seat::dire(Hero::LION).east(400).item("item_heart"),
    );
    s.hero(sniper)
        .cast_on(Ab::CONCUSSIVE_GRENADE, arena_east(400))
        .until_cast();
    s.advance(500.ms());
    // Control: Concussive Grenade debuff is present and foe is disarmed.
    assert!(s.view(foe).has_effect(Ef::CONCUSSIVE_GRENADE_SLOW));
    s.observe(foe).disarmed.assert_true();
    // Live 7029 lays only `modifier_sniper_concussive_grenade_slow`, not a second `DISARMED` row.
    assert!(!s.view(foe).has_effect(Ef::DISARMED));
}
