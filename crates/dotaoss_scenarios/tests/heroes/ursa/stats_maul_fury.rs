//! Ursa base stats, growth, Maul innate, L10L mana regen, and Fury Swipes tests (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset, item};

use super::fx;

#[test]
fn ursa_base_stats_level_1_l2_l30_maul_l10l_and_break() {
    // Build 7029: AGI primary, STR 25 (+2.4), AGI 18 (+2.8), INT 16 (+1.5),
    // armor 1 (+18/6 = 4.0), dmg 24..28 (+18 AGI = 44) + Maul 1.75% of 700 HP (12) = 56, MS 310,
    // HP 200 + 25*20 = 700, Mana 75 + 16*12 = 267!
    let (mut s, [ursa, breaker]) = TestServer::arena([
        Seat::rad(HeroId::URSA).level(1).held().no_auto_attack(),
        Seat::dire(HeroId::VIPER)
            .at(arena_offset(200, 220))
            .level(6)
            .learn(Ab::VIPER_STRIKE, 1)
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.observe(ursa).max_hp.assert_eq(700);
    s.observe(ursa).max_mana.assert_eq(267);
    s.observe(ursa).move_speed.assert_eq(fx(310));
    s.observe(ursa).armor.assert_eq(fx(4));
    s.observe(ursa).attack_damage.assert_eq(56);

    // L2 (+1): STR 27.4 (740 HP), AGI 20.8 (46 + 12 Maul = 58 dmg), INT 17.5 (279 mana).
    s.hero(ursa).level(2);
    s.observe(ursa).max_hp.assert_eq(740);
    s.observe(ursa).max_mana.assert_eq(279);

    // L20: STR 25 + 19*2.4 = 70.6 (1600 HP -> Maul 1.75% = 28 dmg; at 50% HP = 800 -> Maul = 14 dmg -> -14 delta!).
    // AGI 18 + 19*2.8 = 71.2 (26 + 71 = 97 base; + 28 Maul = 125 full, 111 at 50% HP; +8 L15R = 133 full!).
    s.hero(ursa).level(20);
    s.observe(ursa).max_hp.assert_eq(1600);
    s.observe(ursa).attack_damage.assert_eq(125);
    s.hero(ursa).set_pools(50, 100);
    s.observe(ursa).attack_damage.assert_eq(111);
    s.hero(ursa).set_pools(100, 100);
    // L15R special_bonus_unique_ursa_maul_health (+0.5% -> 2.25% of 1600 = 36 -> 97 + 36 = 133!).
    s.hero(ursa).talent("special_bonus_unique_ursa_maul_health");
    s.observe(ursa).attack_damage.assert_eq(133);

    // Break (Viper Strike) disables Maul innate bonus damage (drops back to 97 base)!
    s.hero(breaker).cast_on(Ab::VIPER_STRIKE, ursa).until_cast();
    s.wait_effect(ursa, Ef::VIPER_STRIKE_SLOW);
    s.observe(ursa).broken.assert_true();
    s.observe(ursa).attack_damage.assert_eq(97);
    s.wait_effect_end(ursa, Ef::VIPER_STRIKE_SLOW);
    s.hero(ursa).set_pools(100, 100);
    s.observe(ursa).attack_damage.assert_eq(133);

    // L10L special_bonus_mp_regen_175 (+1.75 mana regen): measure 6.0s regen before vs after talent!
    s.set_mana(ursa, 100);
    s.advance(6.0.s());
    // L20 Ursa INT 44.5 -> base mana regen 2.225/s -> +13.35 over 6s (~113).
    s.observe(ursa)
        .mana
        .assert_in(Interval::data("L20 base 6s mana regen (~113)", 110..=118));
    s.hero(ursa).talent("special_bonus_mp_regen_175");
    s.set_mana(ursa, 100);
    s.advance(6.0.s());
    // With +1.75/s -> ~3.975/s -> +23.85 over 6s (~124)!
    s.observe(ursa).mana.assert_in(Interval::data(
        "L10L +1.75 mana regen over 6s (~124)",
        120..=129,
    ));

    // L30 (+29, no attr bonus): STR 94.6 (2080 HP), INT 59.5 (783 mana).
    s.hero(ursa).level(30);
    s.observe(ursa).max_hp.assert_eq(2080);
    s.observe(ursa).max_mana.assert_eq(783);
}

#[test]
fn ursa_maul_innate_starts_at_level_1() {
    let (s, [ursa, _]) = TestServer::arena([
        Seat::rad(HeroId::URSA).level(1).held().no_auto_attack(),
        Seat::dire(HeroId::LION).east(900).held().no_auto_attack(),
    ])
    .build();

    // Control: base stats live at L1.
    s.observe(ursa).max_hp.assert_eq(700);
    s.observe(ursa).attack_damage.assert_eq(56);
    // Maul innate starts at ability level 1 at hero L1.
    s.observe(ursa).ability(Ab::MAUL).level.assert_eq(1);
}

#[test]
fn ursa_exact_integer_growth_at_l6_l11_and_l21() {
    // STR 25 + 2.4/lvl -> exact 37/49/73 (HP 940/1180/1660) at L6/L11/L21.
    // AGI 18 + 2.8/lvl -> exact 32/46/74 (armor 19/3, 26/3, 40/3) at L6/L11/L21.
    let (mut s, [ursa, _]) = TestServer::arena([
        Seat::rad(HeroId::URSA).level(1).held().no_auto_attack(),
        Seat::dire(HeroId::LION).east(900).held().no_auto_attack(),
    ])
    .build();

    // Control: L1 exact armor matches in both engines.
    s.observe(ursa).armor.assert_eq(fx(4));

    s.hero(ursa).level(6);
    s.observe(ursa).max_hp.assert_eq(940);
    s.observe(ursa)
        .armor
        .assert_ratio(19, 3, "L6 Ursa armor 1 + 32/6 = 19/3");

    s.hero(ursa).level(11);
    s.observe(ursa).max_hp.assert_eq(1180);
    s.observe(ursa).max_mana.assert_eq(447);
    s.observe(ursa)
        .armor
        .assert_ratio(26, 3, "L11 Ursa armor 1 + 46/6 = 26/3");

    s.hero(ursa).level(21);
    s.observe(ursa).max_hp.assert_eq(1660);
    s.observe(ursa).max_mana.assert_eq(627);
    s.observe(ursa)
        .armor
        .assert_ratio(40, 3, "L21 Ursa armor 1 + 74/6 = 40/3");
}

#[test]
fn fury_swipes_escalation_l10r_duration_l20l_bkb_undispellable_lifesteal_break_and_illusions() {
    let (mut s, [ursa, foe, foe2, abaddon, breaker]) = TestServer::arena([
        Seat::rad(HeroId::URSA)
            .level(20)
            .learn(Ab::FURY_SWIPES, 1)
            .items([ItemId::MORBID_MASK, ItemId::MANTA])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(120)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART, item("item_black_king_bar")])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .at(arena_offset(120, 140))
            .level(1)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::ABADDON)
            .east(420)
            .level(6)
            .learn(Ab::APHOTIC_SHIELD, 1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::VIPER)
            .at(arena_offset(240, 220))
            .level(6)
            .learn(Ab::VIPER_STRIKE, 1)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. R1 Fury Swipes (12/stack, 8s reset duration): hit 1 -> expires by 8.6s.
    s.hero(ursa).attack(foe).until_hit_on(foe);
    s.hero(ursa).hold();
    s.observe(foe).has_effect(Ef::FURY_SWIPES).assert_true();
    // Undispellable by Strong Dispel (Aphotic Shield)!
    s.hero(abaddon)
        .cast_on(Ab::APHOTIC_SHIELD, foe)
        .until_cast();
    s.advance(100.ms());
    s.observe(foe).has_effect(Ef::FURY_SWIPES).assert_true();
    // Wait R1 8s duration out: still active at 7.0s, expired at 8.8s!
    s.advance(6.8.s());
    s.observe(foe).has_effect(Ef::FURY_SWIPES).assert_true();
    s.advance(2.0.s());
    s.observe(foe).has_effect(Ef::FURY_SWIPES).assert_false();

    // 2. L10R special_bonus_unique_ursa_4 (+9s -> 17s at R1!): still active at 11.0s!
    s.hero(ursa).talent("special_bonus_unique_ursa_4");
    s.advance(100.ms());
    s.hero(ursa).attack(foe).until_hit_on(foe);
    s.hero(ursa).hold();
    s.advance(11.0.s());
    s.observe(foe).has_effect(Ef::FURY_SWIPES).assert_true();
    s.advance(7.0.s());
    s.observe(foe).has_effect(Ef::FURY_SWIPES).assert_false();

    // 3. R4 (36/stack) + L20L special_bonus_unique_ursa (+6 -> 42/stack): escalates per hit + pierces BKB + Morbid Mask lifesteals!
    s.hero(ursa)
        .learn(Ab::FURY_SWIPES, 3)
        .talent("special_bonus_unique_ursa")
        .set_pools(50, 100);
    s.hero(foe).set_pools(100, 100);
    s.hero(foe)
        .use_item(item("item_black_king_bar"))
        .until_cast();
    s.advance(100.ms());
    // Lion armor 3.0 -> phys mult = 1 / 1.18 = 0.8475.
    // L20 Ursa + Manta (+26 AGI, +10 STR=200 HP -> 1800 HP, Maul 31) -> avg base ~154!
    // Hit 1 (+42 = 196 * 0.8475 = ~166), Hit 2 (+84 = 238 * 0.8475 = ~202), Hit 3 (+126 = 280 * 0.8475 = ~237)!
    let hp_before = s.observe(ursa).hp;
    let m1 = s.checkpoint();
    s.hero(ursa).attack(foe).until_hit_on(foe);
    s.hero(ursa).hold();
    s.advance(100.ms());
    s.observe_damage_since(m1, foe)
        .total()
        .assert_in(Interval::data(
            "R4+L20L Fury Swipes hit 1 through BKB (~166)",
            148..=185,
        ));
    // Morbid Mask lifesteals on Fury Swipes hit!
    (s.observe(ursa).hp - hp_before).assert_in(Interval::data(
        "Morbid Mask lifesteal on hit 1 (~25..40)",
        15..=60,
    ));

    let m2 = s.checkpoint();
    s.hero(ursa).attack(foe).until_hit_on(foe);
    s.hero(ursa).hold();
    s.advance(100.ms());
    s.observe_damage_since(m2, foe)
        .total()
        .assert_in(Interval::data(
            "R4+L20L Fury Swipes hit 2 through BKB (~202)",
            184..=222,
        ));
    s.advance(8.5.s()); // BKB off

    // 4. Break (Viper Strike): does NOT add new stack on foe2 (0 stacks), BUT existing 2 stacks on foe STILL deal +84!
    s.hero(breaker).cast_on(Ab::VIPER_STRIKE, ursa).until_cast();
    s.wait_effect(ursa, Ef::VIPER_STRIKE_SLOW);
    s.observe(ursa).broken.assert_true();
    let m_brk_new = s.checkpoint();
    s.hero(ursa).attack(foe2).until_hit_on(foe2);
    s.hero(ursa).hold();
    s.advance(100.ms());
    s.observe(foe2).has_effect(Ef::FURY_SWIPES).assert_false();
    // Broken Ursa has no Maul (-31) and 0 Fury Swipes on foe2 -> ~123 * 0.8475 = ~104!
    s.observe_damage_since(m_brk_new, foe2)
        .total()
        .assert_in(Interval::data(
            "Broken Ursa hit on 0-stack foe2 (~104)",
            90..=120,
        ));
    // Same Broken Ursa hits 2-stack foe -> STILL deals +84 existing stacks (~207 * 0.8475 = ~175)!
    let m_brk_old = s.checkpoint();
    s.hero(ursa).attack(foe).until_hit_on(foe);
    s.hero(ursa).hold();
    s.advance(100.ms());
    s.observe_damage_since(m_brk_old, foe)
        .total()
        .assert_in(Interval::data(
            "Broken Ursa still deals existing 2 Fury Swipes stacks (~175)",
            155..=195,
        ));
    s.wait_effect_end(ursa, Ef::VIPER_STRIKE_SLOW);
    s.hero(ursa).set_pools(100, 100);

    // 5. Manta illusions do NOT apply Fury Swipes to fresh foe2!
    s.hero(ursa).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill0 = s.illusion(ursa, 0);
    let ill1 = s.illusion(ursa, 1);
    s.unit(ill0).hold();
    s.unit(ill1).hold();
    s.hero(ursa).at(arena_east(-300)).hold();
    let m_ill = s.checkpoint();
    s.unit(ill0).attack(foe2);
    s.advance(1.5.s());
    s.unit(ill0).hold();
    s.observe_damage_since(m_ill, foe2)
        .total()
        .assert_in(Interval::data("Control: Ursa illusion hits foe2", 15..=400));
    s.observe(foe2).has_effect(Ef::FURY_SWIPES).assert_false();
}

#[test]
#[ignore = "pv3 RED: the talent gives 1.7 instead of 1.75: mana after 40 s live 129, Rust 127"]
fn ursa_mana_regeneration_talent_gives_its_whole_1_75() {
    // Level 10 Ursa has 16 + 9 * 1.5 = 29.5 intelligence, 1.475 mana a second, and the talent
    // (`special_bonus_mp_regen_175`) adds 1.75: 3.225 a second, 129 in 40 seconds.
    let (mut s, [ursa, _]) = TestServer::arena([
        Seat::rad(HeroId::URSA).level(10).held().no_auto_attack(),
        Seat::dire(HeroId::LION).east(1500).held().no_auto_attack(),
    ])
    .build();
    // Control: 59 in 40 seconds without it.
    s.set_mana(ursa, 0);
    s.advance(40.s());
    s.observe(ursa)
        .mana
        .assert_in(Interval::data("40 s of 1.475, within one point", 58..=60));
    s.hero(ursa).talent("special_bonus_mp_regen_175");
    s.set_mana(ursa, 0);
    s.advance(40.s());
    s.observe(ursa)
        .mana
        .assert_in(Interval::data("40 s of 3.225, within one point", 128..=130));
}
