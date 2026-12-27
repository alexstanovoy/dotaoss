//! Base stats (L1–30) and Innate Weave (`dazzle_innate_weave`) scenarios for Dazzle.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use super::{dazzle_passive_vs_axe, dazzle_vs_axe, fx, use_bkb};

#[test]
fn dazzle_base_stats_levels_1_to_30() {
    // Dazzle 7.42a build 7029 (Universal):
    // STR 19 (+2.3), AGI 20 (+1.7), INT 23 (+3.5), base armor 0, base dmg 19..25 (avg 22),
    // base HP 200 (20/STR), base mana 75 (12/INT), MS 305, range 575.
    // Live Dota 7029 computes Universal avg attack damage as `22 + floor(floor(STR+AGI+INT) * 0.45)`.
    let (mut s, [dazzle, _foe]) = dazzle_passive_vs_axe(1, &[], 500);
    s.observe(dazzle).move_speed.assert_eq(fx(305));
    s.observe(dazzle)
        .ability(Ab::THROUGH_THE_REALM)
        .level
        .assert_eq(0);

    for lvl in 1u8..=30 {
        if lvl > 1 {
            s.hero(dazzle).level(lvl);
            s.advance(100.ms());
        }
        let n = i32::from(lvl - 1);
        let sf = (190 + n * 23) / 10;
        let inf = (230 + n * 35) / 10;
        let exp_hp = 200 + sf * 20;
        let exp_mana = 75 + inf * 12;
        let sum_floor = (620 + n * 75) / 10;
        let exp_live_dmg = 22 + (sum_floor * 45) / 100;
        let armor_num = 200 + 17 * n;
        let exp_armor_raw = (i64::from(armor_num) * 65536 / 60) as i32;
        let lo_armor = Fixed {
            raw: exp_armor_raw - 4,
        };
        let hi_armor = Fixed {
            raw: exp_armor_raw + 4,
        };
        s.observe(dazzle)
            .max_hp
            .assert_in(Interval::data("L1-30 STR max_hp", exp_hp..=exp_hp));
        s.observe(dazzle)
            .max_mana
            .assert_in(Interval::data("L1-30 INT max_mana", exp_mana..=exp_mana));
        s.observe(dazzle).attack_damage.assert_in(Interval::data(
            "L1-30 Universal avg attack_damage",
            exp_live_dmg..=exp_live_dmg,
        ));
        s.observe(dazzle)
            .armor
            .assert_in(Interval::data("L1-30 AGI armor", lo_armor..=hi_armor));
    }
}

#[test]
fn dazzle_universal_attack_damage_floors_attribute_sum_at_l4_l12_l20_l28() {
    // Positive controls (equal in both engines): L3=56, L5=63.
    // L4=59, L12=86, L20=113, L28=140 on live Dota 7029.
    let (mut s, [dazzle, _foe]) = dazzle_passive_vs_axe(3, &[], 500);
    s.observe(dazzle)
        .attack_damage
        .assert_in(Interval::data("Control L3 Universal avg dmg", 56..=56));

    s.hero(dazzle).level(4);
    s.advance(100.ms());
    s.observe(dazzle).attack_damage.assert_in(Interval::data(
        "L4 Universal avg dmg (floor(84.5)*0.45)",
        59..=59,
    ));

    s.hero(dazzle).level(5);
    s.advance(100.ms());
    s.observe(dazzle)
        .attack_damage
        .assert_in(Interval::data("Control L5 Universal avg dmg", 63..=63));

    for (lvl, exp) in [(12u8, 86i32), (20, 113), (28, 140)] {
        s.hero(dazzle).level(lvl);
        s.advance(100.ms());
        s.observe(dazzle)
            .attack_damage
            .assert_in(Interval::data("L12/L20/L28 Universal avg dmg", exp..=exp));
    }
}

#[test]
fn dazzle_innate_weave_level_is_1_at_spawn() {
    // Positive controls (equal in both engines): L1 max_hp = 580, ungranted Shard `dazzle_through_the_realm` level = 0.
    // Failing contract: live Dota 7029 reports ability_level.dazzle_innate_weave == 1 vs 0 in dotaoss.
    let (s, [dazzle, _foe]) = dazzle_passive_vs_axe(1, &[], 500);
    s.observe(dazzle).max_hp.assert_eq(580);
    s.observe(dazzle)
        .ability(Ab::THROUGH_THE_REALM)
        .level
        .assert_eq(0);
    s.observe(dazzle)
        .ability(Ab::INNATE_WEAVE)
        .level
        .assert_eq(1);
}

#[test]
fn dazzle_innate_weave_armor_scaling_stacking_and_duration_levels_1_10_20_30() {
    // Weave: armor_change = 1.0 + 0.1 * hero_level (L1: 1.1, L10: 2.0, L20: 3.0, L30: 4.0),
    // duration = 6.9 + 0.1 * hero_level (L1: 7.0s, L30: 9.9s).
    // Baseline L1 armors (7.42a build 7029): Sven = 3.0, Axe = 3.0.
    let (mut s, [dazzle, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::DAZZLE)
            .level(1)
            .skills(&[(Ab::POISON_TOUCH, 1), (Ab::SHALLOW_GRAVE, 1)]),
        Seat::rad(HeroId::SVEN).east(-150).level(1),
        Seat::dire(HeroId::AXE).east(350).level(1),
    ])
    .passive()
    .build();

    s.observe(ally).armor.assert_eq(fx(3));
    s.observe(foe).armor.assert_eq(fx(3));

    // L1: Shallow Grave on Sven (+1.1 -> 4.1); Poison Touch on Axe (-1.1 -> 1.9).
    s.hero(dazzle)
        .cast_on(Ab::SHALLOW_GRAVE, ally)
        .until_effect(ally, Ef::INNATE_WEAVE_ARMOR);
    s.observe(ally).armor.assert_eq(Fixed::from_ratio(41, 10));

    s.hero(dazzle)
        .cast_on(Ab::POISON_TOUCH, foe)
        .until_effect(foe, Ef::INNATE_WEAVE_ARMOR);
    let exp_19 = Fixed::from_ratio(19, 10);
    s.observe(foe).armor.assert_in(Interval::data(
        "L1 Weave -1.1 armor on 3.0 Axe (1.9)",
        Fixed {
            raw: exp_19.raw - 2,
        }..=Fixed {
            raw: exp_19.raw + 2,
        },
    ));

    // Duration at L1 = 7.0s: alive at 6.6s, expired by 7.4s.
    s.advance(6.6.s());
    s.observe(foe)
        .has_effect(Ef::INNATE_WEAVE_ARMOR)
        .assert_true();
    s.advance(0.8.s());
    s.observe(foe)
        .has_effect(Ef::INNATE_WEAVE_ARMOR)
        .assert_false();
    s.observe(ally)
        .has_effect(Ef::INNATE_WEAVE_ARMOR)
        .assert_false();

    // L10: +2.0 / stack; 2 stacks on Sven via Shallow Grave + Shadow Wave = 3.0 + 4.0 = 7.0.
    s.hero(dazzle)
        .level(10)
        .learn(Ab::SHADOW_WAVE, 1)
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(dazzle)
        .cast_on(Ab::SHALLOW_GRAVE, ally)
        .until_effect(ally, Ef::INNATE_WEAVE_ARMOR);
    s.observe(ally).armor.assert_eq(fx(5));
    s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, ally).until_cast();
    s.advance(100.ms());
    s.observe(ally).armor.assert_eq(fx(7));

    // L20: -3.0 on Axe (3.0 -> 0.0); L30: -4.0 on Axe (3.0 -> -1.0), duration 9.9s.
    s.hero(dazzle).level(20).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(dazzle)
        .cast_on(Ab::POISON_TOUCH, foe)
        .until_effect(foe, Ef::INNATE_WEAVE_ARMOR);
    s.observe(foe).armor.assert_eq(fx(0));

    s.advance(9.5.s());
    s.observe(foe)
        .has_effect(Ef::INNATE_WEAVE_ARMOR)
        .assert_false();

    s.hero(dazzle).level(30).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(dazzle)
        .cast_on(Ab::POISON_TOUCH, foe)
        .until_effect(foe, Ef::INNATE_WEAVE_ARMOR);
    s.observe(foe).armor.assert_eq(fx(-1));

    // L30 duration = 9.9s: alive at 9.5s, gone by 10.3s.
    s.advance(9.5.s());
    s.observe(foe)
        .has_effect(Ef::INNATE_WEAVE_ARMOR)
        .assert_true();
    s.advance(0.8.s());
    s.observe(foe)
        .has_effect(Ef::INNATE_WEAVE_ARMOR)
        .assert_false();
}

#[test]
fn dazzle_innate_weave_undispellable_by_basic_and_strong_dispel() {
    // Weave survives Basic dispel (Manta) and Strong dispel (Press the Attack); enemy Manta illusion does not inherit Weave.
    // L1 Axe (3.0 base armor) + Manta (+26 AGI = +4.3333 armor) -> 7.3333 (22/3); L10 Weave (-2.0) -> 5.3333 (16/3).
    let (mut s, [dazzle, foe, lc]) = TestServer::arena([
        Seat::rad(HeroId::DAZZLE)
            .level(10)
            .skills(&[(Ab::POISON_TOUCH, 1)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(200)
            .level(1)
            .item(ItemId::MANTA)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LEGION_COMMANDER)
            .east(400)
            .level(7)
            .skills(&[(Ab::PRESS_THE_ATTACK, 4)])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.observe(foe).armor.assert_eq(Fixed::from_ratio(22, 3));
    s.hero(dazzle)
        .cast_on(Ab::POISON_TOUCH, foe)
        .until_effect(foe, Ef::INNATE_WEAVE_ARMOR);
    s.observe(foe).armor.assert_eq(Fixed::from_ratio(16, 3));

    // Basic dispel (Manta) removes Poison Touch but NOT Weave; enemy Manta illusion does NOT inherit Weave.
    s.hero(foe).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let illu0 = s.illusion(foe, 0);
    let illu1 = s.illusion(foe, 1);
    s.unit(illu0).stop();
    s.unit(illu1).stop();
    s.advance(100.ms());
    s.observe(foe).has_effect(Ef::POISON_TOUCH).assert_false();
    s.observe(foe)
        .has_effect(Ef::INNATE_WEAVE_ARMOR)
        .assert_true();
    s.observe(illu0)
        .has_effect(Ef::INNATE_WEAVE_ARMOR)
        .assert_false();

    // Strong dispel (Press the Attack) also does NOT remove Weave.
    s.hero(lc).cast_on(Ab::PRESS_THE_ATTACK, foe).until_cast();
    s.advance(200.ms());
    s.observe(foe)
        .has_effect(Ef::INNATE_WEAVE_ARMOR)
        .assert_true();
}

#[test]
fn dazzle_innate_weave_disabled_by_silver_edge_break() {
    // Weave has IsBreakable=1: under Silver Edge Break, Shallow Grave adds +0 armor (L10 Dazzle stays 353/60 = 5.8833);
    // once Break expires (5.0s), Shallow Grave grants +2.0 Weave armor (473/60 = 7.8833).
    let (mut s, [dazzle, foe]) = dazzle_vs_axe(10, &[(Ab::SHALLOW_GRAVE, 1)], 120);
    s.hero(foe).item(ItemId::SILVER_EDGE);
    s.advance(100.ms());

    s.hero(foe).use_item(ItemId::SILVER_EDGE).until_cast();
    s.wait_for_effect(foe, Ef::SILVER_EDGE_INVIS, 0.8.s());
    s.hero(foe).attack(dazzle).until_hit_on(dazzle);
    s.hero(foe).stop();
    s.observe(dazzle).broken.assert_true();

    s.hero(dazzle)
        .cast_on(Ab::SHALLOW_GRAVE, dazzle)
        .until_effect(dazzle, Ef::SHALLOW_GRAVE);
    let d_arm = (353i64 * 65536 / 60) as i32;
    s.observe(dazzle).armor.assert_in(Interval::data(
        "L10 Dazzle base armor unchanged under Break (353/60)",
        Fixed { raw: d_arm - 4 }..=Fixed { raw: d_arm + 4 },
    ));

    // Positive control after Break expires (5.0s): Shallow Grave grants +2.0 Weave armor.
    s.advance(5.5.s());
    s.observe(dazzle).broken.assert_false();
    s.hero(dazzle)
        .refresh_hero(true, true)
        .cast_on(Ab::SHALLOW_GRAVE, dazzle)
        .until_effect(dazzle, Ef::SHALLOW_GRAVE);
    let d_arm_plus2 = (473i64 * 65536 / 60) as i32;
    s.observe(dazzle).armor.assert_in(Interval::data(
        "L10 Dazzle gains +2.0 Weave armor once Break expires (473/60)",
        Fixed {
            raw: d_arm_plus2 - 4,
        }..=Fixed {
            raw: d_arm_plus2 + 4,
        },
    ));
}

#[test]
fn dazzle_innate_weave_shadow_wave_bkb_and_overlap_probe() {
    // Probes two subtle Weave contracts via Shadow Wave (L10 Dazzle = -2.0/stack; L1 Axe = 3.0):
    // 1) Overlapping Shadow Wave (Dazzle at 0, Axe at +100, Sven at +200 -> both within 185u of Axe): 1 or 2 stacks?
    // 2) Shadow Wave onto BKB'd enemy: does Weave apply through BKB?
    let (mut s, [dazzle, foe, ally]) = TestServer::arena([
        Seat::rad(HeroId::DAZZLE)
            .level(10)
            .skills(&[(Ab::SHADOW_WAVE, 4)]),
        Seat::dire(HeroId::AXE).east(100).level(1),
        Seat::rad(HeroId::SVEN).east(200).level(1),
    ])
    .passive()
    .build();

    // 1. Overlapping Shadow Wave: 2 stacks = 3.0 - 4.0 = -1.0; 1 stack = 1.0.
    s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, ally).until_cast();
    s.advance(200.ms());
    s.observe(foe).armor.assert_eq(fx(-1));

    // Wait for Weave (7.9s) to expire, move Sven out of range, BKB Axe, cast Shadow Wave on Dazzle.
    s.advance(8.5.s());
    s.observe(foe)
        .has_effect(Ef::INNATE_WEAVE_ARMOR)
        .assert_false();
    s.hero(dazzle).refresh_hero(true, true);
    s.hero(ally).at(arena_east(600));
    s.advance(100.ms());

    use_bkb(&mut s, foe);
    s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, dazzle).until_cast();
    s.advance(200.ms());
    s.observe(foe)
        .has_effect(Ef::INNATE_WEAVE_ARMOR)
        .assert_true();
    // Probe whether Weave armor reduction takes effect during BKB (1.0 if active, 3.0 if suppressed by BKB!).
    s.observe(foe).armor.assert_eq(fx(3));
}

#[test]
fn dazzle_manta_illusion_receives_shadow_wave_weave() {
    // Verified on live Dota 7029 and dotaoss: Manta illusion receives Weave modifier from Shadow Wave,
    // while bonus armor does not apply to illusions (stays at base AGI armor 613/60 = 10.2167).
    let (mut s, [dazzle, _foe]) = dazzle_vs_axe(10, &[(Ab::SHADOW_WAVE, 4)], 600);
    s.hero(dazzle)
        .item(ItemId::MANTA)
        .use_item(ItemId::MANTA)
        .until_cast();
    s.advance(200.ms());
    let illu = s.illusion(dazzle, 0);
    s.unit(illu).stop();
    s.advance(100.ms());
    let base_arm = (613i64 * 65536 / 60) as i32;
    let arm_iv = Interval::data(
        "L10 Dazzle Manta illusion base AGI armor (613/60)",
        Fixed { raw: base_arm - 4 }..=Fixed { raw: base_arm + 4 },
    );
    s.observe(illu).armor.assert_in(arm_iv.clone());
    s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, illu).until_cast();
    s.advance(150.ms());
    s.observe(illu)
        .has_effect(Ef::INNATE_WEAVE_ARMOR)
        .assert_true();
    s.observe(illu).armor.assert_in(arm_iv);
}

#[test]
#[ignore = "pv3 RED: Innate Weave refreshes all stacks together instead of expiring each stack independently: armor at t=9.7s live 0.0 (1 stack), dotaoss -3.0 (2 stacks)"]
fn dazzle_innate_weave_stacks_expire_independently() {
    // L20 Dazzle: Weave = -3.0 armor per stack, duration = 6.9 + 0.1*20 = 8.9s.
    // L1 Axe base armor = 3.0.
    // Stack 1 at t=0.0s -> 0.0 armor; Stack 2 at t=4.0s -> -3.0 armor.
    // At t=9.7s (9.7s > 8.9s since Stack 1, 5.7s < 8.9s since Stack 2):
    // Stack 1 has expired independently while Stack 2 remains -> armor = 0.0 (not -3.0).
    let (mut s, [dazzle, foe]) = dazzle_passive_vs_axe(20, &[(Ab::SHADOW_WAVE, 1)], 120);
    s.hero(foe).item(ItemId::HEART);
    s.advance(100.ms());
    s.observe(foe).armor.assert_eq(fx(3));

    s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, dazzle).until_cast();
    s.advance(100.ms());
    s.observe(foe).armor.assert_eq(fx(0));

    s.advance(4.0.s());
    s.hero(dazzle)
        .refresh_hero(true, true)
        .cast_on(Ab::SHADOW_WAVE, dazzle)
        .until_cast();
    s.advance(100.ms());
    // Control: both stacks are active together at t=4.2s (-6.0 armor -> -3.0).
    s.observe(foe).armor.assert_eq(fx(-3));

    // Advance 5.5s (t=9.7s): Stack 1 (8.9s) has expired independently; Stack 2 remains (-3.0 -> 0.0).
    s.advance(5.5.s());
    s.observe(foe)
        .has_effect(Ef::INNATE_WEAVE_ARMOR)
        .assert_true();
    s.observe(foe).armor.assert_eq(fx(0));
}
