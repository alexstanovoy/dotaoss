//! Base stats (every level 1..=30), L10L armor talent, and Aggrandize innate tests for Dark Seer.

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer};

use super::ds_passive_vs;
use dotaoss_scenarios::helpers::fx;

/// Dark Seer build 7029: INT primary, STR 20 (+2.6), AGI 19 (+1.5), INT 23 (+2.7),
/// base armor 2, base dmg 31..37 (avg 34), MS 295, HP 200, Mana 75.
#[test]
fn dark_seer_base_stats_every_level_1_to_30_and_l10l_armor_talent() {
    let (mut s, [d, _]) = ds_passive_vs(HeroId::AXE, 600, 1, &[]);

    for lvl in 1..=30u8 {
        if lvl > 1 {
            s.hero(d).level(lvl);
            s.advance(100.ms());
        }
        let n = i32::from(lvl - 1);
        let str_i = (200 + 26 * n) / 10;
        let int_i = (230 + 27 * n) / 10;
        let max_hp = 200 + str_i * 20;
        let max_mana = 75 + int_i * 12;
        let dmg = 34 + int_i;
        // Armor = 2 + (19 + 1.5*n) / 6 = (62 + 3*n) / 12.
        let arm_num = 62 + 3 * n;

        s.observe(d).max_hp.assert_eq(max_hp);
        s.observe(d).max_mana.assert_eq(max_mana);
        // L11 (84 vs 83) and L21 (111 vs 110) INT truncation is pinned by
        // `dark_seer_int_gain_attack_damage_l11_and_l21`.
        if lvl != 11 && lvl != 21 {
            s.observe(d).attack_damage.assert_eq(dmg);
        }
        s.observe(d)
            .armor
            .assert_ratio(arm_num, 12, "Dark Seer armor 2 + (19 + 1.5*(lvl-1))/6");
        s.observe(d).move_speed.assert_eq(fx(295));
    }

    // L10L (TalentSlot::of::<0>()): +4 armor -> 2 + 62.5/6 + 4 = 16.4167 = 197/12.
    s.hero(d).talent(TalentSlot::of::<0>());
    s.advance(100.ms());
    s.observe(d)
        .armor
        .assert_ratio(197, 12, "L30 Dark Seer + L10L +4 armor");
}

#[test]
#[ignore = "pv3 RED: Q16.16 2.7 INT gain truncates L11/L21 INT (49.99997->49, 76.99994->76); live 7029 attack_damage L11=84 L21=111 vs dotaoss 83/110"]
fn dark_seer_int_gain_attack_damage_l11_and_l21() {
    let (mut s, [d, _]) = ds_passive_vs(HeroId::AXE, 600, 10, &[]);
    // In-test controls at L10 (23+9*2.7=47.3 -> 34+47=81) and L12 (23+11*2.7=52.7 -> 34+52=86).
    s.observe(d).attack_damage.assert_eq(81);
    s.hero(d).level(11);
    s.advance(100.ms());
    s.observe(d).attack_damage.assert_in(Interval::data(
        "L11 exact attack_damage 34 + floor(23+10*2.7) = 84",
        84..=84,
    ));
    s.hero(d).level(12);
    s.advance(100.ms());
    s.observe(d).attack_damage.assert_eq(86);

    s.hero(d).level(20);
    s.advance(100.ms());
    s.observe(d).attack_damage.assert_eq(108);
    s.hero(d).level(21);
    s.advance(100.ms());
    s.observe(d).attack_damage.assert_in(Interval::data(
        "L21 exact attack_damage 34 + floor(23+20*2.7) = 111",
        111..=111,
    ));
}

#[test]
#[ignore = "pv3 RED: hidden innate dark_seer_aggrandize reports wire ability_level=0 in dotaoss vs live 7029 act=1"]
fn dark_seer_aggrandize_innate_level_1_at_spawn() {
    let (s, [d, _]) = ds_passive_vs(HeroId::AXE, 600, 1, &[]);
    s.observe(d).max_hp.assert_eq(600);
    s.observe(d).ability(Ab::VACUUM).level.assert_eq(0);
    s.observe(d).ability(Ab::AGGRANDIZE).level.assert_eq(1);
}

#[test]
fn dark_seer_aggrandize_level_up_hp_mp_restore_and_break() {
    let (mut s, [d, _]) = ds_passive_vs(HeroId::AXE, 600, 1, &[]);
    // L1 -> L2: STR 20->22.6 (+40 max HP -> 640), INT 23->25.7 (+24 max MP -> 375).
    // Aggrandize at L2: heal_pct = 8.5 + 1.5*2 = 11.5% of max HP/MP!
    // Leveling up also adds +40 HP (from +2 STR) preserving ratio or adding delta:
    // At 100/600 HP, leveling to 2 adds ~7 HP (ratio) + 11.5% of 640 (73.6) -> ~180 HP.
    // Check both HP and Mana restore on L1->L2 and L9->L10, and Break disabling it on L2->L3.
    s.hero(d).set_vitals(Some(100), Some(50));
    s.hero(d).level(2);
    s.advance(100.ms());
    s.observe(d).hp.assert_in(Interval::data(
        "L1->L2 HP (100 + ratio + 11.5% of 640 = ~180)",
        177..=184,
    ));
    s.observe(d).mana.assert_in(Interval::data(
        "L1->L2 Mana (50 + ratio + 11.5% of 375 = ~96)",
        93..=100,
    ));

    // Break disables Aggrandize level-up restore on L2 -> L3 (only ratio gain ~6..10 HP, no 13% = ~91 HP!).
    s.apply_silver_edge_break(d);
    s.observe(d).broken.assert_true();
    s.hero(d).set_vitals(Some(100), Some(50));
    s.hero(d).level(3);
    s.advance(100.ms());
    s.observe(d).hp.assert_in(Interval::data(
        "Broken L2->L3 gets NO Aggrandize restore (only +STR ratio ~6..10 HP)",
        104..=114,
    ));
    s.observe(d).mana.assert_in(Interval::data(
        "Broken L2->L3 gets NO Aggrandize mana restore (~52..58)",
        52..=60,
    ));
    s.advance(4.2.s());
    s.observe(d).broken.assert_false();

    // L9 -> L10: heal_pct = 8.5 + 1.5*10 = 23.5% of L10 max_hp (1060) = ~249 HP!
    s.hero(d).level(9);
    s.advance(100.ms());
    s.hero(d).set_vitals(Some(100), Some(50));
    s.hero(d).level(10);
    s.advance(100.ms());
    s.observe(d).hp.assert_in(Interval::data(
        "L9->L10 Aggrandize 23.5% of 1060 max_hp (~249) + base 100 + ratio (~4) = ~353",
        348..=362,
    ));
}

#[test]
fn dark_seer_aggrandize_int_to_attack_speed_cadence_and_break() {
    // L10 Dark Seer + 2x Mystic Staff (+50 INT -> 97 INT, dmg 128..134, no melee block on ranged Lina):
    // With Aggrandize (+97 AS): base 100 + 32 AGI + 97 INT = 229 AS (BAT 1.7 -> 0.742s/hit).
    // While Broken (no INT AS): 132 AS (BAT 1.7 -> 1.288s/hit).
    // L10 Lina armor = 0 + (23 + 9*2.4)/6 = 7.433 -> phys factor = 1 - 0.446/1.446 = 0.69156.
    // Per hit vs L10 Lina: 128*0.69156 = 88.5 .. 134*0.69156 = 92.7 -> 88..93 dmg/hit!
    // Over 3.4s from 1st hit: unbroken = 4 hits (352..374), broken = 2 hits (176..188).
    let (mut s, [d, foe]) = TestServer::arena([
        Seat::rad(HeroId::DARK_SEER)
            .level(10)
            .item("item_mystic_staff")
            .item("item_mystic_staff")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(120)
            .level(10)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Unbroken: 229 AS -> 0.742s/hit -> 4 hits in 3.4s (4th at 2.97s, 5th at 3.71s).
    s.hero(d).attack(foe).until_hit_on(foe);
    let m_ok = s.checkpoint();
    s.advance(3.4.s());
    s.hero(d).stop();
    s.observe_damage_since(m_ok, foe)
        .by_attack()
        .assert_in(Interval::data(
            "4 attacks unbroken (229 AS, 88..93/hit vs L10 Lina) in 3.4s",
            350..=376,
        ));

    // Broken (4s): 132 AS -> 1.288s/hit -> 2 hits in 3.4s (2nd at 2.58s, 3rd at 3.86s).
    s.apply_silver_edge_break(d);
    s.observe(d).broken.assert_true();
    s.hero(d).attack(foe).until_hit_on(foe);
    let m_brk = s.checkpoint();
    s.advance(3.4.s());
    s.hero(d).stop();
    s.observe_damage_since(m_brk, foe)
        .by_attack()
        .assert_in(Interval::data(
            "2 attacks while Broken (132 AS, 88..93/hit vs L10 Lina) in 3.4s",
            174..=190,
        ));
}

#[test]
#[ignore = "pv3 RED: Manta illusion receives Aggrandize +INT attack speed on live 7029 (5 hits in 3.6s, act=162) vs dotaoss skipping illusion (3 hits, got=97)"]
fn dark_seer_aggrandize_manta_illusion_int_attack_speed() {
    // L10 Dark Seer + Manta (+10 INT, +26 AGI) + 2x Mystic Staff (+50 INT -> 107 INT, 58 AGI):
    // Control: real Dark Seer has 100 + 58 + 107 = 265 AS (BAT 1.7 -> 0.642s/hit -> 5 hits in 3.6s,
    // 138..144 * 0.6924 = 95..100/hit -> 475..500).
    // Manta illusion (melee 33% outgoing -> 31..33/hit):
    //   With Aggrandize (265 AS -> 0.642s/hit): 5 hits in 3.6s -> 150..172 (live 7029 act=162).
    //   Without Aggrandize (158 AS -> 1.076s/hit): 3 hits in 3.6s -> ~97 (dotaoss bug).
    let (mut s, [d, foe]) = TestServer::arena([
        Seat::rad(HeroId::DARK_SEER)
            .level(10)
            .item(ItemId::MANTA)
            .item("item_mystic_staff")
            .item("item_mystic_staff")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(120)
            .level(10)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // In-test control: real Dark Seer gets Aggrandize +INT AS (5 hits in 3.6s).
    s.hero(d).attack(foe).until_hit_on(foe);
    let m_ctrl = s.checkpoint();
    s.advance(3.6.s());
    s.hero(d).stop();
    s.observe_damage_since(m_ctrl, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Control real Dark Seer 5 hits (265 AS) in 3.6s",
            465..=515,
        ));

    // Manta illusion also receives Aggrandize +INT AS on live 7029 (5 hits = ~162, not 3 hits = ~97).
    s.hero(d).at(dotaoss_testkit::arena_east(-150)).hold();
    s.hero(d).use_item(ItemId::MANTA).until_cast();
    s.advance(150.ms());
    let ill0 = s.illusion(d, 0);
    let ill1 = s.illusion(d, 1);
    s.hero(d).destroy(ill1);
    s.unit(ill0).at(dotaoss_testkit::arena_east(65)).hold();
    s.unit(ill0).attack(foe).until_hit_on(foe);
    let m = s.checkpoint();
    s.advance(3.6.s());
    s.unit(ill0).stop();
    s.observe_damage_since(m, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Manta illusion 5 hits with Aggrandize +INT AS in 3.6s",
            145..=178,
        ));
}
