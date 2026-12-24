//! What the client is told about Sniper: the clock of his mark and the reach of his casts.

use dotaoss_scenarios::helpers::prelude::*;

use super::me;

#[test]
#[ignore = "pv3 RED: Assassinate's mark tells a clock of 12 s: live 4.0 s"]
fn assassinates_mark_tells_its_four_seconds() {
    let (mut s, [sniper, foe]) = duel(
        me().level(12).learn(Ab::ASSASSINATE, 1),
        Seat::dire(Hero::LION).east(1500),
    );
    s.hero(sniper).cast_on(Ab::ASSASSINATE, foe);
    s.wait_effect(foe, Ef::ASSASSINATE_TARGET);
    s.advance(500.ms());
    let mark = s.view(foe).effect(Ef::ASSASSINATE_TARGET).expect("marked");
    assert!(mark.stacks.is_none(), "the mark is not counted");
    let clock = s.view(foe).effect_duration(Ef::ASSASSINATE_TARGET);
    assert_eq!(clock, Some(4.s()));
}

#[test]
#[ignore = "pv3 RED: a cast range bonus is missing from the told reach: live 800 with an Aether Lens, dotaoss 600"]
fn concussive_grenade_reach_includes_an_aether_lens() {
    let (mut s, [sniper]) = arena_of([me().level(12).shard()]);
    let reach = |s: &TestServer| s.view(sniper).ability(Ab::CONCUSSIVE_GRENADE).range;
    assert_eq!(reach(&s), Some(600));
    s.hero(sniper).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(reach(&s), Some(800));
}
