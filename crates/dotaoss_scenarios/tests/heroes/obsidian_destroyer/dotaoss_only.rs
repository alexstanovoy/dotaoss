//! What the client is told of Outworld Destroyer beside live Dota 7.42a build 7029: a view is no `observe()`
//! property, so each value here was read off live by script and is quoted where it is compared.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: the icons of the mana Astral Imprisonment moved do not say how much: live Dota 7029 counts 211 on both heroes, dotaoss nothing"]
fn astral_imprisonment_counts_the_mana_it_moved() {
    let (mut s, [od, lina]) = TestServer::arena([
        Seat::rad(HeroId::OBSIDIAN_DESTROYER)
            .level(12)
            .learn(Ab::ASTRAL_IMPRISONMENT, 4),
        Seat::dire(HeroId::LINA).level(10).east(400),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    s.hero(od)
        .cast_on(Ab::ASTRAL_IMPRISONMENT, lina)
        .until_cast();
    s.advance(200.ms());
    s.observe(od)
        .has_effect(Ef::ASTRAL_MANA_STEAL_BUFF)
        .assert_true();
    let held = |s: &TestServer, seat, effect| {
        let row = s.view(seat).effect(effect).unwrap();
        (row.ticks_total.map(|t| t.count()), row.stacks)
    };
    assert_eq!(
        held(&s, od, Ef::ASTRAL_MANA_STEAL_BUFF),
        (Some(1800), Some(211))
    );
    assert_eq!(
        held(&s, lina, Ef::ASTRAL_MANA_STEAL_DEBUFF),
        (Some(1800), Some(211))
    );
}

#[test]
#[ignore = "pv3 RED: the button of Arcane Orb tells no mana cost: at 500 mana live Dota 7029 tells 100, 20% of it, dotaoss 0"]
fn arcane_orb_tells_the_mana_its_next_cast_takes() {
    let (mut s, [od, lina]) = TestServer::arena([
        Seat::rad(HeroId::OBSIDIAN_DESTROYER)
            .level(12)
            .learn(Ab::ARCANE_ORB, 4),
        Seat::dire(HeroId::LINA).level(10).east(400),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.hero(od).set_vitals(None, Some(500));
    s.advance(33.ms());
    s.observe(lina).alive.assert_true();
    assert_eq!(s.view(od).ability(Ab::ARCANE_ORB).mana_cost(), Some(100));
}

#[test]
#[ignore = "pv3 RED: Essence Flux restores mana before spending the spell's cost, clamping at full mana (live Dota 7029: 7/7 procs on full-mana Objurgation finish at max_mana=2118; dotaoss: 0/30 finish at max_mana=1607)"]
fn essence_flux_restores_mana_after_spending_the_spells_cost() {
    // Live Dota 7029 (20 full-mana Objurgation casts, max_mp 2118): Essence Flux procs AFTER
    // spending the 175 mana cost, so 7/7 procs finish at full mana (2118).
    // In dotaoss (`cast_settle.rs:108`), Essence Flux rolls BEFORE `spend_mana`, clamping to
    // max_mana and then deducting 175 mana, so 0/30 full-mana casts ever end at max_mana.
    let (mut s, [od, _foe]) = TestServer::arena([
        Seat::rad(HeroId::OBSIDIAN_DESTROYER)
            .level(18)
            .learn(Ab::OBJURGATION, 4),
        Seat::dire(HeroId::AXE).east(600),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    let max_mp = s.view(od).max_mana;

    // Control: starting 600 mana below max_mana, 30 casts of Objurgation trigger Essence Flux
    // at least once (mana jumps UP above starting mana).
    let mut restored_low = 0u32;
    for _ in 0..30 {
        s.hero(od)
            .refresh_hero(true, false)
            .set_vitals(None, Some(max_mp - 600));
        s.advance(33.ms());
        let before = s.view(od).mana;
        s.hero(od).cast(Ab::OBJURGATION).until_cast();
        if s.view(od).mana > before {
            restored_low += 1;
        }
    }
    assert!(
        restored_low > 0,
        "control: Essence Flux must proc at least once in 30 casts below max_mana"
    );

    // Subject: starting at FULL mana, at least one of 30 casts must finish at max_mana (proc
    // restores 40% after paying Objurgation's 175 mana cost).
    let mut ended_at_full = 0u32;
    for _ in 0..30 {
        s.hero(od).refresh_hero(true, true);
        s.advance(33.ms());
        s.hero(od).cast(Ab::OBJURGATION).until_cast();
        if s.view(od).mana == max_mp {
            ended_at_full += 1;
        }
    }
    assert!(
        ended_at_full > 0,
        "at least one of 30 full-mana Objurgation casts should finish at max_mana={max_mp} on Essence Flux proc"
    );
}

#[test]
#[ignore = "pv3 RED: Objurgation barrier modifier reports remaining barrier HP as stacks (live Dota 7029: GetStackCount=0 / None; dotaoss: Some(492))"]
fn objurgation_barrier_row_has_no_stack_count() {
    // Live Dota 7029: `modifier_obsidian_destroyer_equilibrium_barrier` reports GetStackCount() == 0
    // (None in EffectView), while `ModifierKind::Barrier` puts remaining HP into `stacks`.
    let (mut s, [od, _foe]) = TestServer::arena([
        Seat::rad(HeroId::OBSIDIAN_DESTROYER)
            .level(18)
            .learn(Ab::OBJURGATION, 4),
        Seat::dire(HeroId::AXE).east(600),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(od).cast(Ab::OBJURGATION).until_cast();
    s.advance(100.ms());
    let row = s
        .view(od)
        .effect(Ef::OBJURGATION_BARRIER)
        .expect("Objurgation barrier active");
    // Control: duration is 10 s (300 ticks).
    assert_eq!(row.ticks_total.map(|t| t.count()), Some(300));
    assert_eq!(row.stacks, None);
}

#[test]
#[ignore = "pv3 RED: Objurgation Scepter auto-trigger emits no cooldown modifier row (live Dota 7029: modifier_obsidian_destroyer_objurgation_cd dur=80s; dotaoss: none)"]
fn objurgation_scepter_trigger_shows_its_cooldown_modifier() {
    // Live Dota 7029: Scepter Objurgation auto-trigger adds `modifier_obsidian_destroyer_objurgation_cd`
    // (dur = 80.0s, st = 0) alongside the barrier.
    let (mut s, [od, foe]) = TestServer::arena([
        Seat::rad(HeroId::OBSIDIAN_DESTROYER)
            .level(18)
            .learn(Ab::OBJURGATION, 4)
            .scepter()
            .item(dotaoss_proto::ItemId::HEART),
        Seat::dire(HeroId::AXE).east(600),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(od).set_vitals(Some(500), None);
    s.advance(100.ms());
    s.hero(foe).hit(od, 300, dotaoss_proto::DamageKind::Pure);
    s.advance(150.ms());
    // Control: the Scepter barrier itself triggered.
    assert!(s.view(od).effect(Ef::OBJURGATION_BARRIER).is_some());
    let view = s.view(od);
    let cd_row = view.effects.iter().find(|row| {
        dotaoss_core::effect_def(row.id)
            .is_some_and(|def| def.key == "modifier_obsidian_destroyer_objurgation_cd")
    });
    assert!(
        cd_row.is_some(),
        "live Dota 7029 shows modifier_obsidian_destroyer_objurgation_cd (80 s) on Scepter trigger"
    );
}
