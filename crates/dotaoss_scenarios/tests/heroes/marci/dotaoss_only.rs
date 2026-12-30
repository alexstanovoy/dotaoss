//! What Marci's client is told, read off live Dota 7.42a (build 7029) with `GetStackCount`
//! and `FindAllModifiers`.

use dotaoss_core::effect_def;
use dotaoss_proto::{
    AbilityId as Ab, BarrierKind, DamageKind, EffectId as Ef, HeroId, Inflictor, ItemId,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east};

/// Live's `modifier_marci_unleash_flurry` counts the blows left of the five.
#[test]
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

#[test]
fn unleash_fury_count_steps_down_as_marci_attacks() {
    let (mut s, [marci, foe]) = TestServer::arena([
        Seat::rad(HeroId::MARCI)
            .level(18)
            .learn(Ab::MARCI_UNLEASH, 3)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(120)
            .level(18)
            .items([ItemId::HEART; 4])
            .passive(),
    ])
    .build();

    s.hero(marci).cast(Ab::MARCI_UNLEASH).until_cast();
    s.advance(100.ms());
    assert_eq!(
        s.view(marci).effect_stacks(Ef::MARCI_UNLEASH_FLURRY),
        Some(5)
    );

    // Step through each blow of the 5-hit flurry and verify the told stack count falls 5->4->3->2->1->None.
    for expected_after in [4u32, 3, 2, 1] {
        s.hero(marci).attack(foe).until_hit_on(foe);
        s.hero(marci).stop();
        assert_eq!(
            s.view(marci).effect_stacks(Ef::MARCI_UNLEASH_FLURRY),
            Some(expected_after),
            "expected Unleash Fury stack count to step down to {expected_after}"
        );
    }
    // Final (5th) blow completes the flurry and starts the flurry cooldown.
    s.hero(marci).attack(foe).until_hit_on(foe);
    s.hero(marci).stop();
    assert!(!s.view(marci).has_effect(Ef::MARCI_UNLEASH_FLURRY));
    assert!(s.view(marci).has_effect(Ef::MARCI_UNLEASH_FLURRY_CD));
}

/// Live Dota 7029 puts only `modifier_marci_bodyguarded` on a guarded ally; no
/// `modifier_marci_bodyguard_barrier` exists in the client.
#[test]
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

#[test]
fn marci_bodyguard_shared_barrier_drains_replenishes_and_projects_on_both_bearers() {
    let (mut s, [marci, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::MARCI)
            .level(18)
            .learn(Ab::MARCI_BODYGUARD, 4),
        Seat::rad(HeroId::SVEN).east(120),
        Seat::dire(HeroId::LION)
            .east(300)
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .passive()
    .build();

    s.hero(marci)
        .cast_on(Ab::MARCI_BODYGUARD, ally)
        .until_effect(ally, Ef::MARCI_BODYGUARDED);

    // Both Marci and her guarded ally project the exact shared 300/300 All-damage barrier.
    for unit in [marci, ally] {
        let barriers = &s.view(unit).barriers;
        assert_eq!(barriers.len(), 1);
        assert_eq!(barriers[0].kind, BarrierKind::All);
        assert_eq!((barriers[0].remaining, barriers[0].maximum), (300, 300));
        assert_eq!(
            barriers[0].inflictor,
            Some(Inflictor::Ability(Ab::MARCI_BODYGUARD))
        );
    }

    // 200 Pure hit on Marci drains the shared pool to 100/300 on BOTH Marci and ally.
    s.hero(foe).hit(marci, 200, DamageKind::Pure);
    for unit in [marci, ally] {
        let barriers = &s.view(unit).barriers;
        assert_eq!(barriers.len(), 1);
        assert_eq!((barriers[0].remaining, barriers[0].maximum), (100, 300));
    }

    // 60 Pure hit on ally drains the same pool to 40/300 on both views with 0 HP lost.
    let m_ally = s.checkpoint();
    s.hero(foe).hit(ally, 60, DamageKind::Pure);
    s.observe_damage_since(m_ally, ally).total().assert_eq(0);
    for unit in [marci, ally] {
        let barriers = &s.view(unit).barriers;
        assert_eq!(barriers.len(), 1);
        assert_eq!((barriers[0].remaining, barriers[0].maximum), (40, 300));
    }

    // Marci attacking an enemy hero replenishes the shared barrier identically on both views.
    s.hero(marci).at(arena_east(210));
    s.hero(marci).attack(foe).until_hit_on(foe);
    s.hero(marci).stop();
    let rem_marci = s.view(marci).barriers[0].remaining;
    let rem_ally = s.view(ally).barriers[0].remaining;
    assert_eq!(rem_marci, rem_ally);
    assert!(rem_marci > 40 && rem_marci <= 300);

    // Breaking the remaining shared barrier clears it from both views.
    s.hero(foe).hit(ally, 350, DamageKind::Pure);
    assert!(s.view(marci).barriers.is_empty());
    assert!(s.view(ally).barriers.is_empty());
}
