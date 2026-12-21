//! Base stats, level 1–30 growth, and Outfight Them! innate tests for Legion Commander (7.42a build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, TalentSlot};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer};

use super::{fx, lc_passive_vs};

#[test]
fn legion_commander_base_stats_level_1_and_per_level_growth() {
    // Build 7029: STR primary, STR 25 (+2.8), AGI 18 (+1.7), INT 20 (+2.2),
    // base armor -1, base damage 33..=37 (avg 35 + 25 = 60), MS 325.
    // L1: HP = 200 + 25*20 = 700, Mana = 75 + 20*12 = 315, Armor = -1 + 18/6 = 2.0.
    let (mut s, [lc, _]) = lc_passive_vs(HeroId::LION, 600, 1, &[]);
    s.observe(lc).max_hp.assert_eq(700);
    s.observe(lc).max_mana.assert_eq(315);
    s.observe(lc).armor.assert_eq(fx(2));
    s.observe(lc).attack_damage.assert_eq(60);
    s.observe(lc).move_speed.assert_eq(fx(325));

    // L10 (+9): STR 50.2 -> 50 (1200 HP, avg 85), INT 39.8 -> 39 (543 Mana), AGI 33.3 -> armor 4.55.
    s.hero(lc).level(10);
    s.advance(100.ms());
    s.observe(lc).max_hp.assert_eq(1200);
    s.observe(lc).max_mana.assert_eq(543);
    s.observe(lc).attack_damage.assert_eq(85);
    s.observe(lc)
        .armor
        .assert_ratio(91, 20, "L10 LC armor -1 + 33.3/6 = 4.55");

    // L20 (+19): STR 78.2 -> 78 (1760 HP, avg 113), INT 61.8 -> 61 (807 Mana).
    s.hero(lc).level(20);
    s.advance(100.ms());
    s.observe(lc).max_hp.assert_eq(1760);
    s.observe(lc).max_mana.assert_eq(807);
    s.observe(lc).attack_damage.assert_eq(113);

    // L30 (+29): STR 106.2 -> 106 (2320 HP, avg 141), INT 83.8 -> 83 (1071 Mana).
    s.hero(lc).level(30);
    s.advance(100.ms());
    s.observe(lc).max_hp.assert_eq(2320);
    s.observe(lc).max_mana.assert_eq(1071);
    s.observe(lc).attack_damage.assert_eq(141);
}

#[test]
fn legion_commander_exact_l21_and_l26_mana_q16_precision() {
    // At L21 (+20 * 2.2 = 44.0 -> INT 64 -> Mana 843) and L26 (+25 * 2.2 = 55.0 -> INT 75 -> Mana 975),
    // Q16.16 truncation of 2.2 INT gain may drop INT by 1 (-12 Mana: 831 / 963).
    // Control at L1: exact 315 Mana in both engines.
    let (mut s, [lc, _]) = lc_passive_vs(HeroId::LION, 600, 1, &[]);
    s.observe(lc).max_mana.assert_eq(315);

    s.hero(lc).level(21);
    s.advance(100.ms());
    s.observe(lc)
        .max_mana
        .assert_in(Interval::data("L21 LC exact INT 64 -> 843 Mana", 843..=843));

    s.hero(lc).level(26);
    s.advance(100.ms());
    s.observe(lc)
        .max_mana
        .assert_in(Interval::data("L26 LC exact INT 75 -> 975 Mana", 975..=975));
}

#[test]
#[ignore = "pv3 RED: Q16.16 1.7 AGI gain truncates L20 armor to 7.38331 and L30 to 10.21664 in dotaoss vs live Dota 7029 7.383333 / 10.216667 (L1 control=2.0 in both)"]
fn legion_commander_exact_l20_and_l30_armor_q16_precision() {
    // AGI 18 + 1.7/lvl:
    // - L1 control: -1 + 18/6 = 2.0 (exact in both engines).
    // - L20 (+19 * 1.7 = 32.3 -> AGI 50.3): -1 + 50.3/6 = 7.383333... (raw ~483874).
    // - L30 (+29 * 1.7 = 49.3 -> AGI 67.3): -1 + 67.3/6 = 10.216667... (raw ~669559).
    let (mut s, [lc, _]) = lc_passive_vs(HeroId::LION, 600, 1, &[]);
    s.observe(lc).armor.assert_eq(fx(2));

    s.hero(lc).level(20);
    s.advance(100.ms());
    s.observe(lc).armor.assert_in(Interval::data(
        "L20 LC exact armor -1 + 50.3/6 = 7.383333 (live f32 within ±1 Q16 step)",
        Fixed::from_raw(483_874)..=Fixed::from_raw(483_876),
    ));

    s.hero(lc).level(30);
    s.advance(100.ms());
    s.observe(lc).armor.assert_in(Interval::data(
        "L30 LC exact armor -1 + 67.3/6 = 10.216667 (live f32 within ±1 Q16 step)",
        Fixed::from_raw(669_559)..=Fixed::from_raw(669_561),
    ));
}

#[test]
#[ignore = "pv3 RED: hidden innate legion_commander_outfight_them wire level is 0 in dotaoss vs 1 on live Dota 7029 (control overwhelming_odds=0)"]
fn legion_commander_outfight_them_innate_reports_level_1_at_spawn() {
    let (mut s, [lc, _]) = lc_passive_vs(HeroId::LION, 600, 1, &[]);
    s.advance(100.ms());
    s.observe(lc)
        .ability(Ab::OVERWHELMING_ODDS)
        .level
        .assert_eq(0);
    s.observe(lc).ability(Ab::OUTFIGHT_THEM).level.assert_eq(1);
}

#[test]
fn outfight_them_armor_stacking_ally_half_radius_l10l_and_break() {
    // Outfight Them!: +1.0 + 0.1/level armor for 6s when LC (100%) or an allied hero within 1200u (50%)
    // casts a Magic-Stick-proccing ability; buffs ONLY the casting hero; stacks independently;
    // does NOT trigger on plain attacks or outside 1200u; L10L (Slot 0) adds +1 armor; Break disables it!
    // L10 LC base armor = 4.55; L10 Outfight Them! = 1.0 + 1.0 = 2.0 (ally = 1.0).
    // L6 Sven base armor = 0 + (21 + 5*2.2)/6 = 32/6 = 5.3333; L1 Lion base armor = 3.0.
    let (mut s, [lc, sven_near, lion_idle, sven_far, foe]) = TestServer::arena([
        Seat::rad(HeroId::LEGION_COMMANDER)
            .level(10)
            .learn(Ab::OVERWHELMING_ODDS, 1)
            .learn(Ab::PRESS_THE_ATTACK, 1)
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN)
            .east(200)
            .level(6)
            .learn(Ab::GODS_STRENGTH, 1)
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::LION).east(350).held().no_auto_attack(),
        Seat::rad(HeroId::SVEN)
            .east(1350)
            .level(6)
            .learn(Ab::GODS_STRENGTH, 1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(100).held().no_auto_attack(),
    ])
    .build();

    // 1. Plain attack does NOT trigger Outfight Them!.
    s.hero(lc).attack(foe).until_hit_on(foe);
    s.hero(lc).stop();
    s.observe(lc)
        .has_effect(Ef::OUTFIGHT_THEM_BUFF)
        .assert_false();
    s.observe(lc)
        .armor
        .assert_ratio(91, 20, "Plain attack does not grant Outfight Them! armor");

    // 2. LC casts Overwhelming Odds -> +2.0 armor (4.55 -> 6.55), allies unaffected.
    s.hero(lc)
        .cast(Ab::OVERWHELMING_ODDS)
        .until_effect(lc, Ef::OUTFIGHT_THEM_BUFF);
    s.observe(lc)
        .armor
        .assert_ratio(131, 20, "1 stack L10 Outfight Them! 4.55 + 2.0 = 6.55");
    s.observe(sven_near)
        .has_effect(Ef::OUTFIGHT_THEM_BUFF)
        .assert_false();

    // 3. LC casts Press the Attack -> 2nd stack (+4.0 -> 8.55)!
    s.hero(lc).cast_on(Ab::PRESS_THE_ATTACK, lc).until_cast();
    s.advance(100.ms());
    s.observe(lc)
        .armor
        .assert_ratio(171, 20, "2 stacks L10 Outfight Them! 4.55 + 4.0 = 8.55");

    // 4. Nearby ally casts God's Strength (200u <= 1200u) -> +1.0 armor on Sven ONLY (not Lion, not LC).
    // L6 Sven AGI = 21 + 5*1.6 = 29 -> base armor = 29/6 = 4.8333 -> +1.0 = 5.8333!
    s.hero(sven_near)
        .cast(Ab::GODS_STRENGTH)
        .until_effect(sven_near, Ef::OUTFIGHT_THEM_BUFF);
    s.observe(sven_near).armor.assert_in(Interval::data(
        "L6 Sven base 4.833 + 1.0 (50% of L10 Outfight Them!) = 5.833",
        Fixed::from_raw(5 * 65536 + 50000)..=Fixed::from_raw(5 * 65536 + 58000),
    ));
    s.observe(lion_idle)
        .has_effect(Ef::OUTFIGHT_THEM_BUFF)
        .assert_false();
    s.observe(lc)
        .armor
        .assert_ratio(171, 20, "Ally cast does not add stack to LC");

    // 5. Far ally casts God's Strength (1350u > 1200u) -> NO Outfight Them! buff.
    s.hero(sven_far).cast(Ab::GODS_STRENGTH).until_cast();
    s.advance(100.ms());
    s.observe(sven_far)
        .has_effect(Ef::OUTFIGHT_THEM_BUFF)
        .assert_false();

    // 6. Wait 6.3s for all 6s stacks to expire -> armor returns to 4.55.
    s.advance(6.3.s());
    s.observe(lc)
        .has_effect(Ef::OUTFIGHT_THEM_BUFF)
        .assert_false();
    s.observe(lc)
        .armor
        .assert_ratio(91, 20, "Outfight Them! expires after 6s");

    // 7. Train L10L (TalentSlot::of::<0>() +1 armor -> +3.0 on LC), then verify Break disables it!
    s.hero(lc).talent(TalentSlot::of::<0>()).refresh();
    s.hero(lc)
        .cast(Ab::OVERWHELMING_ODDS)
        .until_effect(lc, Ef::OUTFIGHT_THEM_BUFF);
    s.observe(lc)
        .armor
        .assert_ratio(151, 20, "L10L +1 armor -> 4.55 + 3.0 = 7.55");

    s.advance(6.3.s());
    s.hero(lc).refresh();
    s.apply_silver_edge_break(lc);
    s.observe(lc).broken.assert_true();
    s.hero(lc).cast(Ab::OVERWHELMING_ODDS).until_cast();
    s.advance(100.ms());
    s.observe(lc)
        .has_effect(Ef::OUTFIGHT_THEM_BUFF)
        .assert_false();
}
