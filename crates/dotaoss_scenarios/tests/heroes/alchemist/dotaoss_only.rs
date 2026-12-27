//! What the client is told about Alchemist: his bar, his Greed counter and the reach of his casts.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, Team};
use dotaoss_scenarios::Build as _;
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
        let shown = hero.abilities.iter().filter(|a| a.visible());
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
    assert_eq!(s.view(alch).ability(Ab::ACID_SPRAY).range(), Some(900));
    s.hero(alch).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(s.view(alch).ability(Ab::ACID_SPRAY).range(), Some(1100));
}

/// Live Dota 7.42a (`build 7029`): gifting Aghanim's Scepter places
/// `modifier_alchemist_scepter_bonus_damage` (stack count 1) on Alchemist, and its tooltip table
/// carries the bonus attack damage (+25) and spell amplification (+5%).
#[test]
#[ignore = "pv3 RED: Alchemist's Scepter gift buff uses invented key modifier_alchemist_scepter_synth with no effect_stat row: live shows modifier_alchemist_scepter_bonus_damage (st=1)"]
fn alchemist_scepter_bonus_damage_uses_its_dota_name_and_stat_row() {
    let (mut s, [alch, ally]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(10)
            .item("item_ultimate_scepter"),
        Seat::rad(HeroId::AXE).east(200),
    ])
    .passive()
    .build();
    s.hero(alch).use_item_on("item_ultimate_scepter", ally);
    s.advance(200.ms());
    // Control: Alchemist's Scepter buff is present with stack count 1.
    let synth = s
        .view(alch)
        .effect(Ef::ALCHEMIST_SCEPTER_SYNTH)
        .expect("scepter bonus buff present");
    assert_eq!(synth.stacks, Some(1));
    assert_eq!(
        synth.id.key(),
        Some("modifier_alchemist_scepter_bonus_damage")
    );
    let laying = dotaoss_core::Laying::unbonused(0).with_stacks(1);
    let stat = dotaoss_core::effect_stat(Ef::ALCHEMIST_SCEPTER_SYNTH, &laying);
    assert!(stat.is_some(), "effect_stat row missing for Scepter bonus");
}

/// Live Dota 7.42a (`build 7029`): `modifier_alchemist_corrosive_weaponry_debuff` slows movement
/// speed and reduces base attack damage per stack; `effect_stat` has no row for its tooltip.
#[test]
#[ignore = "pv3 RED: Corrosive Weaponry has no effect_stat row for its tooltip: live slows movement speed and base attack damage per stack, dotaoss effect_stat returns None"]
fn corrosive_weaponry_has_a_stat_row_for_its_tooltip() {
    let laying = dotaoss_core::Laying::unbonused(0).with_stacks(1);
    assert!(
        dotaoss_core::effect_stat(Ef::CORROSIVE_WEAPONRY, &laying).is_some(),
        "effect_stat row missing for modifier_alchemist_corrosive_weaponry_debuff"
    );
}

/// Live Dota 7.42a (`build 7029`): during the 0.35 s Chemical Rage transformation, Alchemist
/// wears `modifier_alchemist_chemical_rage_transform` (duration 0.35 s), not generic `modifier_stunned`.
#[test]
#[ignore = "pv3 RED: Chemical Rage 0.35 s transform lays generic modifier_stunned: live shows modifier_alchemist_chemical_rage_transform (dur 0.35 s)"]
fn chemical_rage_transform_uses_its_own_modifier_name() {
    let (mut s, [alch, _]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(6)
            .learn(Ab::CHEMICAL_RAGE, 1),
        Seat::dire(HeroId::AXE).east(900),
    ])
    .passive()
    .build();
    s.hero(alch).cast(Ab::CHEMICAL_RAGE).until_cast();
    s.advance(100.ms());
    let view = s.view(alch);
    // Control: Alchemist is stunned during the 0.35 s transformation.
    assert!(view.is_stunned());
    assert!(
        view.effects
            .iter()
            .any(|row| row.id.key() == Some("modifier_alchemist_chemical_rage_transform")),
        "expected modifier_alchemist_chemical_rage_transform, got {:?}",
        view.effects
            .iter()
            .filter_map(|row| row.id.key())
            .collect::<Vec<_>>()
    );
}
