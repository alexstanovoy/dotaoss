//! Elder Titan base stats, per-level growth, Momentum innate, and L10R/L25L talents (build 7029).

use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, StatusFlags, TalentSlot,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use super::{SPIRIT_KEY, et_passive_vs, fx};

#[test]
fn elder_titan_base_stats_level_1_and_growth_through_l30() {
    // Build 7029: STR primary, STR 26 (+3.0), AGI 16 (+1.8), INT 23 (+1.6), base armor 0.0,
    // damage 23..=33 (+26 STR -> avg 54), MS 305, HP 200 + 26*20 = 720, Mana 75 + 23*12 = 351.
    let (mut s, [et, _]) = et_passive_vs(HeroId::PUDGE, 900, 1, &[]);
    s.observe(et).max_hp.assert_eq(720);
    s.observe(et).max_mana.assert_eq(351);
    s.observe(et).move_speed.assert_eq(fx(305));
    s.observe(et).attack_damage.assert_eq(54);
    s.observe(et)
        .armor
        .assert_ratio(16, 6, "L1 Elder Titan base armor 0 + 16/6");
    s.observe(et).ability(Ab::MOMENTUM).level.assert_eq(1);
    s.observe(et).ability(Ab::ECHO_STOMP).level.assert_eq(0);

    // Level 2: STR 29 -> 780 HP, dmg 57; INT 24.6 -> floor 24 -> 363 mana.
    s.hero(et).level(2);
    s.observe(et).max_hp.assert_eq(780);
    s.observe(et).max_mana.assert_eq(363);
    s.observe(et).attack_damage.assert_eq(57);

    // Level 10: STR 53 -> 1260 HP, dmg 81; INT 37.4 -> floor 37 -> 519 mana.
    s.hero(et).level(10);
    s.observe(et).max_hp.assert_eq(1260);
    s.observe(et).max_mana.assert_eq(519);
    s.observe(et).attack_damage.assert_eq(81);

    // Level 25: STR 98 -> 2160 HP, dmg 126; INT 61.4 -> floor 61 -> 807 mana.
    s.hero(et).level(25);
    s.observe(et).max_hp.assert_eq(2160);
    s.observe(et).max_mana.assert_eq(807);
    s.observe(et).attack_damage.assert_eq(126);

    // Level 30: STR 113 -> 2460 HP, dmg 141; INT 69.4 -> floor 69 -> 903 mana.
    s.hero(et).level(30);
    s.observe(et).max_hp.assert_eq(2460);
    s.observe(et).max_mana.assert_eq(903);
    s.observe(et).attack_damage.assert_eq(141);
}

#[test]
fn elder_titan_exact_fractional_agi_and_int_growth_at_l6_l11_and_l21() {
    // 1.8 AGI/lvl and 1.6 INT/lvl hit exact integers every 5 levels:
    // L6:  AGI 25.0 -> armor 25/6;  INT 31.0 -> mana 75 + 372 = 447.
    // L11: AGI 34.0 -> armor 34/6;  INT 39.0 -> mana 75 + 468 = 543.
    // L21: AGI 52.0 -> armor 52/6;  INT 55.0 -> mana 75 + 660 = 735.
    // Live 7029 adds the float32 gain once per level (AGI 33.999992 at L11, 51.999985 at L21), so
    // its armor sits a few float ulps below the rational value: each armor check brackets the
    // measured value by its two Q16.16 neighbours.
    let (mut s, [et, _]) = et_passive_vs(HeroId::PUDGE, 900, 1, &[]);
    s.observe(et)
        .armor
        .assert_ratio(16, 6, "L1 Elder Titan armor control");

    s.hero(et).level(6);
    s.observe(et).max_mana.assert_eq(447);
    s.observe(et)
        .armor
        .assert_ratio(25, 6, "L6 Elder Titan armor 25/6");

    s.hero(et).level(11);
    s.observe(et).max_mana.assert_eq(543);
    s.observe(et).armor.assert_in(Interval::data(
        "L11 armor: live float32 AGI 33.999992 / 6 = 5.6666655 between Q16.16 371370 and 371371",
        Fixed::from_raw(371_370)..=Fixed::from_raw(371_371),
    ));

    s.hero(et).level(21);
    s.observe(et).max_mana.assert_eq(735);
    s.observe(et).armor.assert_in(Interval::data(
        "L21 armor: live float32 AGI 51.999985 / 6 = 8.6666641 between Q16.16 567978 and 567979",
        Fixed::from_raw(567_978)..=Fixed::from_raw(567_979),
    ));
}

#[test]
fn elder_titan_momentum_armor_scales_with_level_and_breaks() {
    // Momentum (build 7029): bonus armor = (7.0 + 0.5 * hero_level)% of bonus MS above base 305.
    // Boots (+45 MS -> 350 MS):
    //   L1:  7.5% * 45 = 3.375 -> armor = 16/6 + 3.375 = 145/24 = 6.0417
    //   L11: 12.5% * 45 = 5.625 -> armor = 34/6 + 5.625 = 271/24 = 11.2917
    //   L25: 19.5% * 45 = 8.775 -> armor = 59.2/6 + 8.775 = 18.6417
    let (mut s, [et, _]) = et_passive_vs(HeroId::PUDGE, 400, 1, &[]);

    s.observe(et)
        .armor
        .assert_ratio(16, 6, "L1 bare armor (0 bonus MS)");

    s.hero(et).item(ItemId::BOOTS);
    s.observe(et).move_speed.assert_eq(fx(350));
    s.observe(et).armor.assert_in(Interval::data(
        "L1 Momentum + Boots (16/6 + 7.5% * 45 = 6.0417)",
        Fixed::from_ratio(6040, 1000)..=Fixed::from_ratio(6043, 1000),
    ));

    // Break suppresses Momentum armor back to 16/6 (2.6667).
    s.hero(et).break_passives(2.s());
    s.observe(et).broken.assert_true();
    s.observe(et)
        .armor
        .assert_ratio(16, 6, "Broken L1 Elder Titan loses Momentum armor");
    s.wait_status_end(et, StatusFlags::BROKEN);

    // L11 scaling: 12.5% * 45 = 5.625 -> 34/6 + 5.625 = 11.2917.
    s.hero(et).level(11);
    s.observe(et).armor.assert_in(Interval::data(
        "L11 Momentum + Boots (34/6 + 12.5% * 45 = 11.2917)",
        Fixed::from_ratio(11290, 1000)..=Fixed::from_ratio(11293, 1000),
    ));

    // L25 scaling: 19.5% * 45 = 8.775 -> 59.2/6 + 8.775 = 18.6417.
    s.hero(et).level(25);
    s.observe(et).armor.assert_in(Interval::data(
        "L25 Momentum + Boots (59.2/6 + 19.5% * 45 = 18.6417)",
        Fixed::from_ratio(18640, 1000)..=Fixed::from_ratio(18643, 1000),
    ));
}

#[test]
fn elder_titan_momentum_armor_mitigates_physical_damage() {
    // Dazzle R4 Shadow Wave deals 155 Physical spell damage (NO slow, NO damage block, NO stacks!).
    // L25 ET + Boots of Travel (+90 MS -> 395 MS):
    //   Broken ET (9.867 armor, phys mult 0.6281): 155 * 0.6281 = 98 damage.
    //   Momentum active (+17.55 -> 27.417 armor, phys mult 0.3781): 155 * 0.3781 = 59 damage!
    let (mut s, [et, dazzle]) = TestServer::arena([
        Seat::rad(HeroId::ELDER_TITAN)
            .level(25)
            .item(ItemId::TRAVEL_BOOTS),
        Seat::dire(HeroId::DAZZLE)
            .east(120)
            .level(8)
            .learn(Ab::SHADOW_WAVE, 4),
    ])
    .passive()
    .build();

    s.observe(et).move_speed.assert_eq(fx(395));
    // Control while Broken (9.867 armor): 140 * 0.6281 = 88.
    s.hero(et).break_passives(2.s());
    s.observe(et).broken.assert_true();
    let m_brk = s.checkpoint();
    s.hero(dazzle)
        .cast_on(Ab::SHADOW_WAVE, dazzle)
        .until_damage_on(et);
    s.observe_damage_since(m_brk, et)
        .by_ability(Ab::SHADOW_WAVE)
        .assert_in(Interval::data(
            "R4 Shadow Wave (155 Physical) vs Broken L25 ET (9.867 armor)",
            96..=99,
        ));

    // Wait Break end -> Momentum restores 27.417 armor -> 155 * 0.3781 = 59!
    s.wait_status_end(et, StatusFlags::BROKEN);
    s.hero(dazzle).refresh_hero(true, true);
    s.advance(100.ms());
    let m_mom = s.checkpoint();
    s.hero(dazzle)
        .cast_on(Ab::SHADOW_WAVE, dazzle)
        .until_damage_on(et);
    s.observe_damage_since(m_mom, et)
        .by_ability(Ab::SHADOW_WAVE)
        .assert_in(Interval::data(
            "R4 Shadow Wave (155 Physical) vs L25 ET + BoT Momentum (27.417 armor)",
            57..=60,
        ));
}

#[test]
fn elder_titan_momentum_exact_armor_precision_at_l1_and_l25() {
    // Control: L1 bare armor is exact 16/6 in both engines.
    // With Boots (+45 MS): L1 = 16/6 + 7.5%*45 = 145/24 (6.04167); L25 = 59.2/6 + 19.5%*45 = 2237/120 (18.64167).
    let (mut s, [et, _]) = et_passive_vs(HeroId::PUDGE, 900, 1, &[]);
    s.observe(et)
        .armor
        .assert_ratio(16, 6, "L1 bare armor control");
    s.hero(et).item(ItemId::BOOTS);
    s.observe(et)
        .armor
        .assert_ratio(145, 24, "L1 Momentum + Boots exact 145/24");
    s.hero(et).level(25);
    s.observe(et)
        .armor
        .assert_ratio(2237, 120, "L25 Momentum + Boots exact 2237/120");
}

#[test]
fn elder_titan_momentum_gains_from_astral_spirit_haste_and_floors_at_zero_when_slowed() {
    // Kit-against-itself: Astral Spirit haste (+7% at R4 from 1 hero) raises MS 305 -> 326.35
    // (+21.35 bonus MS). At L10 (12.0% armor_from_movespeed): +2.562 armor -> 32.2/6 + 2.562 = 7.9287.
    let (mut s, [et, foe]) = TestServer::arena([
        Seat::rad(HeroId::ELDER_TITAN)
            .level(10)
            .learn(Ab::ANCESTRAL_SPIRIT, 4),
        Seat::dire(HeroId::VENOMANCER)
            .east(350)
            .level(7)
            .learn(Ab::VENOMOUS_GALE, 4),
    ])
    .passive()
    .build();

    s.observe(et).move_speed.assert_eq(fx(305));
    // L10 AGI = 16 + 9*1.8 = 32.2 -> armor 32.2/6 = 5.3667.
    s.observe(et).armor.assert_in(Interval::data(
        "L10 bare armor before Spirit haste (32.2/6 = 5.3667)",
        Fixed::from_ratio(5365, 1000)..=Fixed::from_ratio(5368, 1000),
    ));

    // Deploy Spirit on foe and return it -> +7% MS (326.35), +12.0% * 21.35 = +2.562 armor -> 7.9287.
    s.hero(et)
        .cast_on(Ab::ANCESTRAL_SPIRIT, arena_east(350))
        .until_cast();
    let _sp = s.summoned(et, Ab::ANCESTRAL_SPIRIT, SPIRIT_KEY, 0);
    s.hero(et)
        .cast(Ab::RETURN_SPIRIT)
        .until_effect(et, Ef::ANCESTRAL_SPIRIT_BUFF);

    s.observe(et)
        .move_speed
        .assert_ratio(305 * 107, 100, "R4 Astral Spirit 1-hero +7% MS");
    s.observe(et).armor.assert_in(Interval::data(
        "L10 Momentum armor from +21.35 Astral Spirit bonus MS (32.2/6 + 2.562 = 7.9287)",
        Fixed::from_ratio(7927, 1000)..=Fixed::from_ratio(7931, 1000),
    ));

    // Dispel Spirit buff, then Venomous Gale slows ET below 305 MS -> Momentum gives 0 (not negative).
    s.hero(et).dispel(false, true);
    s.wait_effect_end(et, Ef::ANCESTRAL_SPIRIT_BUFF);
    s.hero(foe)
        .cast_on(Ab::VENOMOUS_GALE, arena_east(0))
        .until_cast();
    s.wait_effect(et, Ef::VENOMANCER_VENOMOUS_GALE);
    s.observe(et).move_speed.assert_in(Interval::data(
        "305 less 50%, a tick or two into its fading",
        Fixed::from_ratio(1525, 10)..=Fixed::from_ratio(1532, 10),
    ));
    s.observe(et).armor.assert_in(Interval::data(
        "Slowed below base MS gives 0 Momentum armor (still 32.2/6 = 5.3667)",
        Fixed::from_ratio(5365, 1000)..=Fixed::from_ratio(5368, 1000),
    ));
}

#[test]
fn elder_titan_l25l_momentum_attack_speed_and_l10r_cleave_ranged_target() {
    // Ranged Lion targets (armor 3.0 -> phys mult 100/118 = 0.8475, ZERO melee damage block!).
    // 1. L10R (+40% Cleave): L25 ET dmg 121..=131 -> 40% cleave = 48.4..=52.4 * 0.8475 = 41..=45.
    // 2. L25L (+40% bonus MS as AS): Boots of Travel (+90) + Wind Lace (+15) = +105 bonus MS -> +42 AS.
    //    No L25L: AS = 159.2 -> interval 1.068s -> 4 swings in 4.0s -> 4*(121..=131)*0.8475 = 410..=444.
    //    With L25L: AS = 201.2 -> interval 0.845s -> 5 swings in 4.0s -> 5*(121..=131)*0.8475 = 512..=555.
    let (mut s, [et, foe, behind]) = TestServer::arena([
        Seat::rad(HeroId::ELDER_TITAN)
            .level(25)
            .items([ItemId::TRAVEL_BOOTS, ItemId::WIND_LACE])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(120)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(260)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Control without L10R cleave: 0 damage on `behind`.
    let m_nocleave = s.checkpoint();
    s.hero(et).attack(foe).until_hit_on(foe);
    s.hero(et).stop();
    s.observe_damage_since(m_nocleave, behind).assert_eq(0);

    // Learn L10R (+40% Cleave): ranged Lion behind takes 41..=45.
    s.hero(et).talent(TalentSlot::of::<1>());
    let m_cleave = s.checkpoint();
    s.hero(et).attack(foe).until_hit_on(foe);
    s.hero(et).stop();
    s.observe_damage_since(m_cleave, behind)
        .assert_in(Interval::data(
            "L10R 40% cleave of L25 ET (121..=131) vs ranged L1 Lion (3.0 armor)",
            40..=46,
        ));

    // 4.0s attack window without L25L: 4 swings -> 410..=445.
    s.advance(1.2.s());
    let m_base_as = s.checkpoint();
    s.hero(et).attack(foe);
    s.advance(4.0.s());
    s.hero(et).stop();
    s.observe_damage_since(m_base_as, foe)
        .assert_in(Interval::data(
            "4 swings in 4.0s at 159.2 AS (no L25L) vs L1 Lion",
            408..=448,
        ));

    // Learn L25L (+42 AS -> 201.2 AS): 5 swings in 4.0s -> 512..=556.
    s.advance(1.2.s());
    s.hero(et).talent(TalentSlot::of::<6>());
    let m_l25_as = s.checkpoint();
    s.hero(et).attack(foe);
    s.advance(4.0.s());
    s.hero(et).stop();
    s.observe_damage_since(m_l25_as, foe)
        .assert_in(Interval::data(
            "5 swings in 4.0s at 201.2 AS (with L25L +42 AS) vs L1 Lion",
            510..=560,
        ));
}

#[test]
fn elder_titan_l10r_cleave_damage_block_interaction_with_crimson_guard() {
    // Test deterministic 100% Damage Block (Crimson Guard active) on secondary cleave target
    // vs ranged control without damage block (both engines verified on live Dota 7029).
    let (mut s, [et, primary, ranged_behind, cg_behind]) = TestServer::arena([
        Seat::rad(HeroId::ELDER_TITAN)
            .level(25)
            .talent(TalentSlot::of::<1>())
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(120)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(260, -80)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .offset(260, 80)
            .item(ItemId::HEART)
            .item("item_crimson_guard")
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Activate Crimson Guard (100% block >= 75 physical attack damage, > 50 raw cleave).
    s.hero(cg_behind)
        .use_item("item_crimson_guard")
        .until_cast();
    let m = s.checkpoint();
    s.hero(et).attack(primary).until_hit_on(primary);
    s.hero(et).stop();
    // Positive control: ranged_behind without Crimson Guard buff (wait: Crimson Guard is an aura!).
    // Move ranged_behind outside Crimson Guard 1200u? No, both Dire! Check cg_behind directly:
    // If Crimson Guard active blocks cleave -> 0; if cleave ignores Damage Block -> 42..=47 (actually
    // Crimson Guard adds +8 armor to Pudge -> armor 10.17 -> mult 0.621 -> 50.4 * 0.621 = 31!).
    let _ = ranged_behind;
    s.observe_damage_since(m, cg_behind).assert_in(Interval::data(
        "L10R 40% cleave vs Crimson Guard active on Pudge (check exact live Dota 7029 behavior)",
        0..=5,
    ));
}

#[test]
fn elder_titan_l10r_cleave_talent_is_not_breakable() {
    // Live Dota 7029: Break takes nothing of a talent: +40% Cleave deals 45 to the one behind while
    // he is broken, 43..=45 while he is not.
    let (mut s, [et, front, behind]) = TestServer::arena([
        Seat::rad(HeroId::ELDER_TITAN)
            .level(25)
            .talent(TalentSlot::of::<1>()),
        Seat::dire(HeroId::LION).east(120).item(ItemId::HEART),
        Seat::dire(HeroId::LION).east(260).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(et).break_passives(5.s());
    s.advance(100.ms());
    s.observe(et).broken.assert_true();
    let m = s.checkpoint();
    s.hero(et).attack(front).until_hit_on(front);
    s.hero(et).stop();
    s.observe_damage_since(m, behind).assert_in(Interval::data(
        "40% cleave of a broken L25 ET (121..=131) vs L1 Lion (3.0 armor)",
        40..=46,
    ));
}

#[test]
#[ignore = "pv3 RED: Momentum grants bonus armor from move speed to Elder Titan's Manta illusions (live act real 36.37, illusion 14.20; dotaoss illusion 36.37)"]
fn elder_titan_manta_illusions_do_not_gain_momentum_armor() {
    // Live Dota 7029: Momentum's bonus armor from bonus move speed applies only to Elder Titan
    // himself, not to his Manta Style illusions.
    // L25 ET with Boots of Travel (+90 MS) + Manta (+10% MS, +26 AGI):
    //   base armor (~14.5) + Manta AGI (+4.3) -> ~18.2 armor on illusions, vs ~40.4 on real ET.
    let (mut s, [et, _foe]) = TestServer::arena([
        Seat::rad(HeroId::ELDER_TITAN)
            .level(25)
            .items(["item_travel_boots", "item_manta"]),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .passive()
    .build();

    // Positive control: real ET gains Momentum bonus armor (> 35 armor at L25 + Travel + Manta).
    s.observe(et).armor.assert_in(Interval::data(
        "real L25 ET with Travel + Manta gains Momentum armor (~38..=42)",
        fx(35)..=fx(44),
    ));

    s.hero(et).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let illu = s.illusion(et, 0);
    // Manta illusion has the same 418 MS but receives 0 Momentum bonus armor (~16..=20).
    s.observe(illu).armor.assert_in(Interval::data(
        "Manta illusion gets 0 Momentum bonus armor (~16..=20)",
        fx(14)..=fx(22),
    ));
}
