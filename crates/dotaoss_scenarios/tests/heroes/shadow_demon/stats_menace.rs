//! Base stats, level growth, talents L10L/L15R, and Menace innate (`shadow_demon_menace`)
//! tests for Shadow Demon (`npc_dota_hero_shadow_demon`).

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, EffectId as Ef, HeroId, StatusFlags, TalentSlot,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer};

use super::fx;

#[test]
fn shadow_demon_base_stats_l1_to_l30_l10l_str_and_l15r_ms() {
    // Base stats (INT primary): STR 23 + 2.6, AGI 18 + 2.2, INT 22 + 3.6;
    // base armor 0 (+AGI/6), base dmg 29..33 (avg 31 + INT), HP 200 (+20/STR), Mana 75 (+12/INT), MS 290.
    // L1:  STR 23 -> HP 660,  INT 22  -> Mana 339, AGI 18 -> armor 3.0, avg dmg 53, MS 290.
    // L10: STR 46.4 -> 46 -> HP 1120 (+8 STR L10L -> 54 -> HP 1280), INT 54 -> Mana 723, avg dmg 85.
    // L15: +20 MS L15R -> MS 310.
    // L30 (with L10L+L15R): STR 98 + 8 = 106 -> HP 2320, INT 126 -> Mana 1587, avg dmg 157, MS 310.
    let (mut s, [sd, _]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_DEMON).level(1),
        Seat::dire(HeroId::LINA).level(1).east(600),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.observe(sd).max_hp.assert_eq(660);
    s.observe(sd).max_mana.assert_eq(339);
    s.observe(sd).armor.assert_eq(fx(3));
    s.observe(sd).move_speed.assert_eq(fx(290));
    s.observe(sd).attack_damage.assert_eq(53);

    s.hero(sd).level(10);
    s.advance(100.ms());
    s.observe(sd).max_hp.assert_eq(1120);
    s.observe(sd).max_mana.assert_eq(723);
    s.observe(sd).attack_damage.assert_eq(85);
    s.hero(sd).talent(TalentSlot::of::<0>());
    s.advance(100.ms());
    s.observe(sd).max_hp.assert_eq(1280);

    s.hero(sd).level(15).talent(TalentSlot::of::<3>());
    s.advance(100.ms());
    s.observe(sd).move_speed.assert_eq(fx(310));

    s.hero(sd).level(30);
    s.advance(100.ms());
    s.observe(sd).max_hp.assert_eq(2320);
    s.observe(sd).max_mana.assert_eq(1587);
    s.observe(sd).attack_damage.assert_eq(157);
    s.observe(sd).move_speed.assert_eq(fx(310));
}

#[test]
fn shadow_demon_menace_innate_level_is_1_at_spawn() {
    // In-test controls passing in both engines; live Dota 7029 reports innate level 1 vs dotaoss 0.
    let (mut s, [sd, _]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_DEMON).level(1),
        Seat::dire(HeroId::LINA).level(1).east(600),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.observe(sd).max_hp.assert_eq(660);
    s.observe(sd).ability(Ab::DISRUPTION).level.assert_eq(0);
    s.observe(sd)
        .ability(Ab::SHADOW_DEMON_MENACE)
        .level
        .assert_eq(1);
}

#[test]
fn menace_innate_stacking_damage_amp_duration_and_break() {
    // Menace innate: each attack adds 1 stack of +(1.9 + 0.1*lvl)% incoming damage amp (8s, breakable).
    // At L21: 1.9 + 2.1 = 4.0% per stack -> 3 attacks = +12% incoming damage amp!
    // L1 Lina (0.285 MR -> 0.715 mult):
    //   Baseline Dagon 1 (400 Magical): 400 * 0.715 = 286.
    //   With 3 Menace stacks (+12%): 286 * 1.12 = 320!
    //   Expires after 8s; under Break, attacks apply 0 Menace stacks!
    let (mut s, [sd, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_DEMON).level(21).items([
            "item_dagon",
            "item_hyperstone",
            "item_energy_booster",
        ]),
        Seat::dire(HeroId::LINA).level(1).east(300).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Baseline Dagon 1 without Menace: ~286.
    let mk0 = s.checkpoint();
    s.hero(sd).use_item_on("item_dagon", foe).until_hit();
    s.observe_damage_since(mk0, foe).assert_in(Interval::data(
        "Baseline Dagon 1 without Menace (~286)",
        280..=292,
    ));

    // 2. 3 attacks at L21 (+4%/stack = +12%) -> Dagon 1 increases to ~320!
    for _ in 0..3 {
        s.hero(sd).attack(foe).until_hit_on(foe);
        s.hero(sd).stop();
    }
    s.observe(foe)
        .has_effect(Ef::SHADOW_DEMON_MENACE)
        .assert_true();
    s.hero(sd).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());
    let mk3 = s.checkpoint();
    s.hero(sd).use_item_on("item_dagon", foe).until_hit();
    s.observe_damage_since(mk3, foe).assert_in(Interval::data(
        "L21 3x Menace (+12%) Dagon 1 (~320)",
        312..=328,
    ));

    // 3. Menace expires after 8s, and Break prevents applying new Menace stacks!
    s.advance(8.5.s());
    s.observe(foe)
        .has_effect(Ef::SHADOW_DEMON_MENACE)
        .assert_false();

    s.hero(foe).control(sd, ControlKind::Break, 4.s());
    s.advance(100.ms());
    s.hero(sd).attack(foe).until_hit_on(foe);
    s.hero(sd).stop();
    s.observe(foe)
        .has_effect(Ef::SHADOW_DEMON_MENACE)
        .assert_false();
    s.wait_status_end(sd, StatusFlags::BROKEN);
}

#[test]
fn menace_debuff_is_basic_dispellable() {
    // Live Dota 7029: Basic dispel removes `modifier_shadow_demon_menace_crushed` completely so
    // Dagon 1 reverts from 320 back to 286.
    let (mut s, [sd, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_DEMON).level(21).items([
            "item_dagon",
            "item_hyperstone",
            "item_energy_booster",
        ]),
        Seat::dire(HeroId::LINA).level(1).east(300).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    for _ in 0..3 {
        s.hero(sd).attack(foe).until_hit_on(foe);
        s.hero(sd).stop();
    }
    // In-test control passing in both engines: Menace is active after 3 attacks.
    s.observe(foe)
        .has_effect(Ef::SHADOW_DEMON_MENACE)
        .assert_true();

    // Basic dispel removes Menace in live Dota 7029.
    s.dispel(foe, false, false);
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::SHADOW_DEMON_MENACE)
        .assert_false();
    let mk = s.checkpoint();
    s.hero(sd).use_item_on("item_dagon", foe).until_hit();
    s.observe_damage_since(mk, foe).assert_in(Interval::data(
        "After Basic dispel removes Menace, Dagon 1 reverts to 286",
        286..=286,
    ));
}

#[test]
#[ignore = "pv3 RED: Shadow Demon Menace innate applies before the attacking hit resolves on live 7029 (act 1st hit=744 vs Break control 710); dotaoss SOFT applies post-hit (1st hit=709)"]
fn menace_first_attack_amplifies_its_own_hit() {
    // Live Dota 7029: check whether Shadow Demon's Menace innate (+4.9%/stack at L30) applies
    // before the attacking hit resolves (amplifying hit 1 from ~708 to ~743) or only after hit 1.
    let (mut s, [sd, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_DEMON)
            .level(30)
            .items(["item_rapier", "item_rapier"]),
        Seat::dire(HeroId::LINA).level(1).east(300).items([
            "item_heart",
            "item_heart",
            "item_heart",
        ]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: under Break, Menace does not apply -> 1st hit deals base ~708 (698..=718).
    s.hero(foe).control(sd, ControlKind::Break, 3.s());
    s.advance(100.ms());
    let mk_ctrl = s.checkpoint();
    s.hero(sd).attack(foe).until_hit_on(foe);
    s.hero(sd).stop();
    s.observe_damage_since(mk_ctrl, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Control: L30 SD + 2x Rapier under Break deals ~708 on 1st hit",
            698..=718,
        ));
    s.wait_status_end(sd, StatusFlags::BROKEN);

    // Probe: unbroken 1st attack with Menace (+4.9% at L30) -> ~743 if pre-hit, ~708 if post-hit.
    s.advance(100.ms());
    let mk_probe = s.checkpoint();
    s.hero(sd).attack(foe).until_hit_on(foe);
    s.hero(sd).stop();
    s.observe(foe)
        .has_effect(Ef::SHADOW_DEMON_MENACE)
        .assert_true();
    s.observe_damage_since(mk_probe, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Probe: unbroken 1st attack amplifies itself by +4.9% Menace (~743)",
            730..=756,
        ));
}
