//! What the client is told about Alchemist: his bar, his Greed counter and the reach of his casts.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, Team};
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: the Throw button is told after Chemical Rage, not in the brew's slot: live [Acid Spray, Throw, Corrosive Weaponry, Chemical Rage], dotaoss [Acid Spray, Corrosive Weaponry, Chemical Rage, Throw]"]
fn concoction_throw_takes_the_brews_slot_on_the_bar() {
    let (mut s, [alch]) = TestServer::arena([Seat::rad(HeroId::ALCHEMIST)
        .level(10)
        .learn(Ab::UNSTABLE_CONCOCTION, 4)])
    .build();
    let bar = |s: &TestServer| -> Vec<Ab> {
        let hero = s.view(alch);
        let shown = hero.abilities.iter().filter(|a| a.visible);
        shown.map(|a| a.id).collect()
    };
    let [spray, weaponry, rage] = [Ab::ACID_SPRAY, Ab::CORROSIVE_WEAPONRY, Ab::CHEMICAL_RAGE];
    assert_eq!(bar(&s), [spray, Ab::UNSTABLE_CONCOCTION, weaponry, rage]);

    s.hero(alch).cast(Ab::UNSTABLE_CONCOCTION).until_cast();
    s.advance(500.ms());
    assert_eq!(
        bar(&s),
        [spray, Ab::UNSTABLE_CONCOCTION_THROW, weaponry, rage]
    );
}

#[test]
#[ignore = "pv3 RED: Goblin's Greed tells the clock of its oldest stack: live a count with no clock (duration -1), dotaoss 40 s running down"]
fn goblins_greed_is_a_count_without_a_clock() {
    let (mut s, [alch]) = TestServer::arena([Seat::rad(HeroId::ALCHEMIST).level(10)]).build();
    let creep = s.spawn_demo_melee_creep(alch, Team::Dire, dotaoss_testkit::arena_east(200));
    s.advance(100.ms());
    let before = s.view(alch).effect_stacks(Ef::GOBLINS_GREED);
    s.hero(alch)
        .hit(creep, 10_000, dotaoss_proto::DamageKind::Pure);
    s.advance(100.ms());
    let greed = s.view(alch).effect(Ef::GOBLINS_GREED).expect("one kill");
    assert_ne!(greed.stacks, before, "a kill is counted");
    assert_eq!(greed.ticks_total, None);
}

#[test]
#[ignore = "pv3 RED: a cast range bonus is missing from the told reach: live 1100 with an Aether Lens, dotaoss 900"]
fn acid_spray_reach_includes_an_aether_lens() {
    let (mut s, [alch]) = TestServer::arena([Seat::rad(HeroId::ALCHEMIST)
        .level(10)
        .learn(Ab::ACID_SPRAY, 1)])
    .build();
    assert_eq!(s.view(alch).ability(Ab::ACID_SPRAY).range, Some(900));
    s.hero(alch).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(s.view(alch).ability(Ab::ACID_SPRAY).range, Some(1100));
}
