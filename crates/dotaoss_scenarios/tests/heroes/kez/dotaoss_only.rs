//! What the client is told about Kez: reach, ability bar, modifier names, and bleed stack count
//! (read off live Dota 7.42a build 7029).

use dotaoss_core::effect_def;
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east};

#[test]
#[ignore = "pv3 RED: Grappling Claw's told reach stays at its first rank's: live 650/750/850/950 by rank, dotaoss 650 at every rank"]
fn grappling_claw_reach_grows_with_its_rank() {
    let (mut s, [kez]) = TestServer::arena([Seat::rad(HeroId::KEZ).level(20)]).build();
    let mut told = Vec::new();
    for _ in 0..4 {
        s.hero(kez).learn(Ab::GRAPPLING_CLAW, 1);
        s.advance(100.ms());
        told.push(s.view(kez).ability(Ab::GRAPPLING_CLAW).range());
    }
    assert_eq!(told[0], Some(650), "rank 1 is told right");
    assert_eq!(told, [650, 750, 850, 950].map(Some));
}

#[test]
#[ignore = "pv3 RED: Kez stance and flutter swap buffs use invented modifier keys (live: modifier_kez_sai, modifier_kez_switch_weapons_flutter_katana, modifier_kez_switch_weapons_flutter_sai; dotaoss: modifier_kez_sai_stance, modifier_kez_switch_weapons_katana_bonus, modifier_kez_switch_weapons_sai_bonus)"]
fn kez_switch_weapons_flutter_modifiers_have_the_names_of_dota() {
    let (mut s, [kez, _]) = TestServer::arena([
        Seat::rad(HeroId::KEZ).level(6),
        Seat::dire(HeroId::SVEN).east(600),
    ])
    .passive()
    .build();
    // Control: switching discipline applies KEZ_SAI_SWAP in the simulation.
    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    s.advance(100.ms());
    assert!(s.view(kez).has_effect(Ef::KEZ_SAI_SWAP));
    // Live Dota 7029: `modifier_kez_sai`, `modifier_kez_switch_weapons_flutter_katana`,
    // `modifier_kez_switch_weapons_flutter_sai`.
    let told = [Ef::KEZ_SAI_STANCE, Ef::KEZ_KATANA_SWAP, Ef::KEZ_SAI_SWAP]
        .map(|id| effect_def(id).map(|d| d.key));
    assert_eq!(
        told,
        [
            Some("modifier_kez_sai"),
            Some("modifier_kez_switch_weapons_flutter_katana"),
            Some("modifier_kez_switch_weapons_flutter_sai"),
        ]
    );
}

#[test]
#[ignore = "pv3 RED: Grappling Claw slow and Kazurai Katana bleed use invented modifier keys (live: modifier_kez_grappling_claw_slow, modifier_kez_katana_bleed; dotaoss: modifier_kez_grappling_claw_debuff, modifier_kez_kazurai_katana_bleed)"]
fn kez_grappling_claw_slow_and_kazurai_bleed_have_the_names_of_dota() {
    let (mut s, [kez, foe]) = TestServer::arena([
        Seat::rad(HeroId::KEZ)
            .level(20)
            .skills(&[(Ab::GRAPPLING_CLAW, 4), (Ab::KAZURAI_KATANA, 4)])
            .item(ItemId::RAPIER),
        Seat::dire(HeroId::SVEN).east(250).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(kez).cast_on(Ab::GRAPPLING_CLAW, foe).until_cast();
    s.advance(400.ms());
    // Control: both debuffs are active on the target after Grappling Claw hits.
    assert!(s.view(foe).has_effect(Ef::GRAPPLING_CLAW_SLOW));
    assert!(s.view(foe).has_effect(Ef::KAZURAI_BLEED));
    // Live Dota 7029: `modifier_kez_grappling_claw_slow` and `modifier_kez_katana_bleed`.
    assert_eq!(
        [
            effect_def(Ef::GRAPPLING_CLAW_SLOW).map(|d| d.key),
            effect_def(Ef::KAZURAI_BLEED).map(|d| d.key),
        ],
        [
            Some("modifier_kez_grappling_claw_slow"),
            Some("modifier_kez_katana_bleed"),
        ]
    );
}

#[test]
#[ignore = "pv3 RED: Kazurai Katana bleed debuff reports no stack count for its accumulated bleed DPS (live: 474 after 1 Rapier hit; dotaoss: None)"]
fn kez_kazurai_bleed_tells_its_dps_stack_count() {
    let (mut s, [kez, foe]) = TestServer::arena([
        Seat::rad(HeroId::KEZ)
            .level(20)
            .skills(&[(Ab::KAZURAI_KATANA, 4)])
            .item(ItemId::RAPIER)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(120)
            .item(ItemId::HEART)
            .passive(),
    ])
    .build();
    s.hero(kez).attack(foe).until_hit_on(foe);
    s.hero(kez).hold();
    s.advance(100.ms());
    // Control: Kazurai Katana bleed debuff is active on foe.
    assert!(s.view(foe).has_effect(Ef::KAZURAI_BLEED));
    // Live Dota 7029: `modifier_kez_katana_bleed` reports the accumulated bleed DPS as its stack
    // count (`GetStackCount` = 474 after 1 L20 Rapier hit on Sven).
    let stacks = s.view(foe).effect_stacks(Ef::KAZURAI_BLEED);
    assert!(
        stacks.is_some_and(|n| n > 0),
        "expected positive bleed DPS stack count, got {stacks:?}"
    );
}

#[test]
fn kez_shodo_sai_parry_cancel_replaces_shodo_sai_on_the_bar() {
    let (mut s, [kez, _]) = TestServer::arena([
        Seat::rad(HeroId::KEZ).level(20).skills(&[
            (Ab::ECHO_SLASH, 4),
            (Ab::GRAPPLING_CLAW, 4),
            (Ab::KAZURAI_KATANA, 4),
            (Ab::RAPTOR_DANCE, 3),
        ]),
        Seat::dire(HeroId::SVEN).east(300),
    ])
    .passive()
    .build();
    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    s.advance(100.ms());
    let bar = |s: &TestServer| -> Vec<Ab> {
        s.view(kez)
            .abilities
            .iter()
            .filter(|a| a.visible())
            .map(|a| a.id)
            .collect()
    };
    let expected = |third| {
        vec![
            Ab::FALCON_RUSH,
            Ab::TALON_TOSS,
            third,
            Ab::SWITCH_DISCIPLINE,
            Ab::RAVENS_VEIL,
        ]
    };
    // Control: Sai stance bar shows Shodo Sai in slot 2 before parry.
    assert_eq!(bar(&s), expected(Ab::SHODO_SAI));

    s.hero(kez)
        .cast_on(Ab::SHODO_SAI, arena_east(200))
        .until_cast();
    s.advance(100.ms());
    // Live Dota 7029 during parry: `[kez_falcon_rush, kez_talon_toss, kez_shodo_sai_parry_cancel,
    // kez_switch_weapons, kez_ravens_veil]` with `kez_shodo_sai` hidden.
    assert_eq!(bar(&s), expected(Ab::SHODO_SAI_PARRY_CANCEL));
}

#[test]
#[ignore = "pv3 RED: Raptor Dance active buff uses an invented modifier key (live: modifier_kez_raptor_dance_immune; dotaoss: modifier_kez_raptor_dance)"]
fn kez_raptor_dance_buff_has_the_name_of_dota() {
    let (mut s, [kez, _]) = TestServer::arena([
        Seat::rad(HeroId::KEZ).level(18).learn(Ab::RAPTOR_DANCE, 3),
        Seat::dire(HeroId::SVEN).east(200),
    ])
    .passive()
    .build();
    s.hero(kez).cast(Ab::RAPTOR_DANCE).until_cast();
    s.advance(200.ms());
    // Control: the Raptor Dance buff is active during slashes.
    assert!(s.view(kez).has_effect(Ef::RAPTOR_DANCE));
    // Live Dota 7029: `modifier_kez_raptor_dance_immune`.
    assert_eq!(
        effect_def(Ef::RAPTOR_DANCE).map(|d| d.key),
        Some("modifier_kez_raptor_dance_immune")
    );
}
