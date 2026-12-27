//! What Marci's client is told, read off live Dota 7.42a (build 7029) with `GetStackCount`
//! and `FindAllModifiers`.

use dotaoss_core::effect_def;
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, Inflictor};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

/// Live's `modifier_marci_unleash_flurry` counts the blows left of the five.
#[test]
#[ignore = "pv3 RED: Unleash's fury tells no count of the blows left: live reads 5 as it starts, dotaoss none"]
fn unleash_fury_counts_the_blows_left() {
    let (mut s, [marci, _]) = TestServer::arena([
        Seat::rad(HeroId::MARCI)
            .level(18)
            .learn(Ab::MARCI_UNLEASH, 3),
        Seat::dire(HeroId::PUDGE).east(400),
    ])
    .passive()
    .build();
    s.hero(marci).cast(Ab::MARCI_UNLEASH).until_cast();
    s.advance(400.ms());
    // Control: the fury itself is on her.
    assert!(s.view(marci).has_effect(Ef::MARCI_UNLEASH_FLURRY));
    assert_eq!(
        s.view(marci).effect_stacks(Ef::MARCI_UNLEASH_FLURRY),
        Some(5)
    );
}

/// Live Dota 7029 puts only `modifier_marci_bodyguarded` on a guarded ally; no
/// `modifier_marci_bodyguard_barrier` exists in the client.
#[test]
#[ignore = "pv3 RED: Bodyguard lays an invented modifier_marci_bodyguard_barrier alongside modifier_marci_bodyguarded (live [\"modifier_marci_bodyguarded\"]; dotaoss [\"modifier_marci_bodyguard_barrier\", \"modifier_marci_bodyguarded\"])"]
fn bodyguard_lays_a_single_live_modifier_without_invented_barrier_key() {
    let (mut s, [marci, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::MARCI)
            .level(10)
            .learn(Ab::MARCI_BODYGUARD, 4),
        Seat::rad(HeroId::SVEN).east(120),
        Seat::dire(HeroId::PUDGE).east(900),
    ])
    .passive()
    .build();
    s.hero(marci)
        .cast_on(Ab::MARCI_BODYGUARD, ally)
        .until_effect(ally, Ef::MARCI_BODYGUARDED);
    // Control: the guarded effect is on the ally.
    assert!(s.view(ally).has_effect(Ef::MARCI_BODYGUARDED));
    let keys: Vec<&str> = s
        .view(ally)
        .as_view()
        .effects
        .iter()
        .filter(|e| e.inflictor == Some(Inflictor::Ability(Ab::MARCI_BODYGUARD)))
        .filter_map(|e| effect_def(e.id).map(|d| d.key))
        .collect();
    assert_eq!(keys, ["modifier_marci_bodyguarded"]);
}
