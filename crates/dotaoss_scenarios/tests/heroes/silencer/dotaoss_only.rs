//! What the client is told of Silencer beside live Dota 7.42a build 7029: a view is no `observe()`
//! property, so each value here was read off live by script and is quoted where it is compared.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId};
use dotaoss_scenarios::Build as _;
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
    let held = rows(&s, axe, Ef::ARCANE_CURSE);
    assert_eq!(held.len(), 1, "one Arcane Curse row, got {held:?}");
    assert_eq!(held[0].1, None, "Arcane Curse has no stack count");
    let total = held[0].0.expect("timed Arcane Curse row");
    assert!(
        (150..=180).contains(&total),
        "paused Arcane Curse length must stay within 150..=180 ticks, got {total}"
    );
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

#[test]
#[ignore = "pv3 RED: permanent Brain Drain loss on its victim uses an invented effect name: live \
            Dota 7029 puts modifier_silencer_brain_drain_permanent_debuff on the victim, \
            dotaoss puts modifier_silencer_brain_drain_loss"]
fn brain_drain_permanent_loss_goes_by_its_dota_name() {
    let (mut s, [silencer, victim]) = TestServer::arena([
        Seat::rad(HeroId::SILENCER).level(6),
        Seat::dire(HeroId::LION).east(300),
    ])
    .passive()
    .build();
    s.set_hp(victim, 10);
    s.hero(silencer)
        .attack(victim)
        .until_death_of(victim)
        .hold();
    s.advance(15.s()); // wait for L1 Lion to respawn so his standing UnitView is projected
    // Control: Brain Drain stole permanent INT onto Silencer.
    assert!(
        s.view(silencer)
            .effects
            .iter()
            .any(|row| row.id == Ef::BRAIN_DRAIN_GAIN && row.stacks == Some(1)),
        "control: Silencer gained 1 permanent Brain Drain stack"
    );
    let victim_keys: Vec<&'static str> = s
        .view(victim)
        .effects
        .iter()
        .filter_map(|row| row.id.key())
        .collect();
    assert!(
        victim_keys.contains(&"modifier_silencer_brain_drain_permanent_debuff"),
        "expected modifier_silencer_brain_drain_permanent_debuff on victim, got {victim_keys:?}"
    );
}

#[test]
#[ignore = "pv3 RED: Last Word's told reach leaves out Aether Lens: live Dota 7029 reads 1100, \
            dotaoss reads 900"]
fn last_word_reach_includes_an_aether_lens() {
    let reach = |sil: Seat| {
        let (s, [sil, _]) = TestServer::arena([
            sil.level(7).learn(Ab::LAST_WORD, 4),
            Seat::dire(HeroId::SVEN).east(900),
        ])
        .passive()
        .build();
        s.view(sil).ability_range(Ab::LAST_WORD)
    };
    assert_eq!(reach(Seat::rad(HeroId::SILENCER)), 900);
    assert_eq!(
        reach(Seat::rad(HeroId::SILENCER).item("item_aether_lens")),
        1100
    );
}

#[test]
#[ignore = "pv3 RED: Glaives of Wisdom's told reach leaves out Dragon Lance: live Dota 7029 reads \
            730 (600 + 130, unaffected by Aether Lens), dotaoss reads 600"]
fn glaives_of_wisdom_reach_includes_dragon_lance() {
    let reach = |sil: Seat| {
        let (s, [sil, _]) = TestServer::arena([
            sil.level(7).learn(Ab::GLAIVES_OF_WISDOM, 4),
            Seat::dire(HeroId::SVEN).east(900),
        ])
        .passive()
        .build();
        s.view(sil).ability_range(Ab::GLAIVES_OF_WISDOM)
    };
    assert_eq!(reach(Seat::rad(HeroId::SILENCER)), 600);
    assert_eq!(
        reach(Seat::rad(HeroId::SILENCER).item("item_dragon_lance")),
        730
    );
}
