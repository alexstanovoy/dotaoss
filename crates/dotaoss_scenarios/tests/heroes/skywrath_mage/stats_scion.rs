//! Skywrath Mage base stats, growth, and Shield of the Scion innate tests (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset};

use super::fx;

#[test]
fn skywrath_base_stats_level_1_l2_and_l30() {
    // Build 7029: INT primary, STR 22 (+2.0), AGI 13 (+0.8), INT 25 (+4.1),
    // armor -2 (+13/6 = 1/6), dmg 16..26 (+25 INT = 41..51 -> avg 46), MS 325,
    // HP 200 + 22*20 = 640, Mana 75 + 25*12 = 375!
    let (mut s, [sky, _]) = TestServer::arena([
        Seat::rad(HeroId::SKYWRATH_MAGE)
            .level(1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(900).held().no_auto_attack(),
    ])
    .build();

    s.observe(sky).max_hp.assert_eq(640);
    s.observe(sky).max_mana.assert_eq(375);
    s.observe(sky).move_speed.assert_eq(fx(325));
    s.observe(sky).attack_damage.assert_eq(46);
    s.observe(sky)
        .armor
        .assert_ratio(1, 6, "L1 Skywrath armor -2 + 13/6 = 1/6");

    // L2 (+1): STR 24 (680 HP), INT 29.1 (423 mana, dmg 50).
    s.hero(sky).level(2);
    s.observe(sky).max_hp.assert_eq(680);
    s.observe(sky).max_mana.assert_eq(423);
    s.observe(sky).attack_damage.assert_eq(50);

    // L30 (+29, no attribute bonus spent): STR 80 (1800 HP), INT 143.9 (1791 mana, dmg 164).
    s.hero(sky).level(30);
    s.observe(sky).max_hp.assert_eq(1800);
    s.observe(sky).max_mana.assert_eq(1791);
    s.observe(sky).attack_damage.assert_eq(164);
}

#[test]
#[ignore = "pv3 RED: shield_of_the_scion innate starts at ability level 0 instead of 1 at L1"]
fn skywrath_shield_of_the_scion_innate_starts_at_level_1() {
    let (s, [sky, _]) = TestServer::arena([
        Seat::rad(HeroId::SKYWRATH_MAGE)
            .level(1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(900).held().no_auto_attack(),
    ])
    .build();

    // Control: base stats live at L1.
    s.observe(sky).max_hp.assert_eq(640);
    s.observe(sky).attack_damage.assert_eq(46);
    // Shield of the Scion innate starts at ability level 1 at hero L1.
    s.observe(sky)
        .ability(Ab::SHIELD_OF_THE_SCION)
        .level
        .assert_eq(1);
}

#[test]
#[ignore = "pv3 RED: Q16.16 AGI growth truncation gives 0.83331/1.49996/2.83328 armor at L6/L11/L21"]
fn skywrath_exact_integer_agi_growth_at_l6_l11_and_l21() {
    // Live Dota 7029: AGI 13 + 0.8/lvl hits exact integers 17/21/29 at L6/L11/L21 -> armor 5/6, 3/2, 17/6.
    // dotaoss: Q16.16 `0.8` truncation gives 0.83331, 1.49996, 2.83328.
    // (Note: L11/L21 INT 4.1f also truncates to 86/127 dmg on live Dota 7029, so excluded here.)
    let (mut s, [sky, _]) = TestServer::arena([
        Seat::rad(HeroId::SKYWRATH_MAGE)
            .level(1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(900).held().no_auto_attack(),
    ])
    .build();

    // Control: L1 exact armor & stats match in both engines.
    s.observe(sky)
        .armor
        .assert_ratio(1, 6, "Control: L1 Skywrath armor 1/6");

    // L6: AGI 13 + 5*0.8 = 17 exact -> armor -2 + 17/6 = 5/6.
    s.hero(sky).level(6);
    s.observe(sky).max_hp.assert_eq(840);
    s.observe(sky)
        .armor
        .assert_ratio(5, 6, "L6 Skywrath armor 5/6");

    // L11: AGI 13 + 10*0.8 = 21 exact -> armor 3/2; max_mana 867 matches in both.
    s.hero(sky).level(11);
    s.observe(sky).max_hp.assert_eq(1040);
    s.observe(sky).max_mana.assert_eq(867);
    s.observe(sky)
        .armor
        .assert_ratio(3, 2, "L11 Skywrath armor 3/2");

    // L21: AGI 13 + 20*0.8 = 29 exact -> armor 17/6; max_mana 1359 matches in both.
    s.hero(sky).level(21);
    s.observe(sky).max_hp.assert_eq(1440);
    s.observe(sky).max_mana.assert_eq(1359);
    s.observe(sky)
        .armor
        .assert_ratio(17, 6, "L21 Skywrath armor 17/6");
}

#[test]
fn shield_of_the_scion_barrier_int_stacks_independent_timers_dagon_break_and_l10r() {
    let (mut s, [sky, foe, breaker]) = TestServer::arena([
        Seat::rad(HeroId::SKYWRATH_MAGE)
            .level(10)
            .learn(Ab::ARCANE_BOLT, 4)
            .items([ItemId::DAGON])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(350)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART, ItemId::DAGON])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::VIPER)
            .at(arena_offset(200, 220))
            .level(6)
            .learn(Ab::VIPER_STRIKE, 1)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // L10 Skywrath + Dagon 1 (+6 all stats, +350 mana): INT = 67.9 -> max_mana = 1229, atk_dmg = 88.
    s.observe(sky).max_mana.assert_eq(1229);
    s.observe(sky).attack_damage.assert_eq(88);

    // Negative control: Dagon item damage does NOT trigger Shield of the Scion!
    s.hero(sky).use_item_on(ItemId::DAGON, foe).until_cast();
    s.advance(150.ms());
    s.observe(sky).max_mana.assert_eq(1229);
    s.observe(sky).attack_damage.assert_eq(88);
    s.observe(sky)
        .has_effect(Ef::SHIELD_OF_THE_SCION_BARRIER)
        .assert_false();

    // Positive: Arcane Bolt grants +1 INT (+12 max_mana -> 1241, +1 atk_dmg -> 89) AND ~28.5 magical barrier (10s).
    s.hero(sky).cast_on(Ab::ARCANE_BOLT, foe).until_cast();
    s.advance(950.ms()); // 350u / 500 u/s = 0.7s flight + 0.1s cast
    s.observe(sky).max_mana.assert_eq(1241);
    s.observe(sky).attack_damage.assert_eq(89);
    s.observe(sky)
        .has_effect(Ef::SHIELD_OF_THE_SCION_BARRIER)
        .assert_true();

    // Enemy Dagon (400 Magical) on Skywrath: absorbed by 1 Scion barrier (~237 dmg vs ~266 unshielded)!
    let m_bar = s.checkpoint();
    s.hero(foe).use_item_on(ItemId::DAGON, sky).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_bar, sky)
        .total()
        .assert_in(Interval::data(
            "Dagon absorbed by 1 Scion barrier (~237)",
            225..=248,
        ));
    // Barrier is depleted: refreshed 2nd Dagon takes full unshielded Magical damage (~266)!
    s.hero(foe).refresh_hero(true, true);
    s.hero(sky).set_pools(100, 100);
    let m_unsh = s.checkpoint();
    s.hero(foe).use_item_on(ItemId::DAGON, sky).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_unsh, sky)
        .total()
        .assert_in(Interval::data(
            "Depleted Scion barrier takes full Dagon (~266)",
            255..=280,
        ));
    s.hero(sky).set_pools(100, 100);

    // 4s later, second Arcane Bolt grants stack #2 (+2 INT -> 1253 mana, 90 dmg) AND tests independent 25s INT timer!
    s.advance(4.0.s());
    s.hero(sky)
        .talent("special_bonus_unique_skywrath_scion_shield_barrier") // L10R +5 barrier!
        .refresh_hero(true, true)
        .cast_on(Ab::ARCANE_BOLT, foe)
        .until_cast();
    s.advance(950.ms());
    s.observe(sky).max_mana.assert_eq(1253);
    s.observe(sky).attack_damage.assert_eq(90);

    // Break (Viper Strike) disables gaining a 3rd Scion INT stack on Arcane Bolt!
    s.hero(breaker).cast_on(Ab::VIPER_STRIKE, sky).until_cast();
    s.wait_effect(sky, Ef::VIPER_STRIKE_SLOW);
    s.observe(sky).broken.assert_true();
    s.hero(sky)
        .refresh_hero(true, true)
        .cast_on(Ab::ARCANE_BOLT, foe)
        .until_cast();
    s.advance(950.ms());
    s.observe(sky).max_mana.assert_eq(1253);
    s.wait_effect_end(sky, Ef::VIPER_STRIKE_SLOW);
    s.hero(sky).set_pools(100, 100);

    // Advance until t ~ 26.5s after bolt #1 (stack #1 expired at 25s, stack #2 still alive until ~30s -> 1241 mana!).
    s.advance(16.0.s());
    s.observe(sky).max_mana.assert_eq(1241);
    s.observe(sky).attack_damage.assert_eq(89);
    // Advance 5.0s more: stack #2 expires -> back to base 1229 mana / 88 dmg!
    s.advance(5.0.s());
    s.observe(sky).max_mana.assert_eq(1229);
    s.observe(sky).attack_damage.assert_eq(88);
}

#[test]
fn shield_of_the_scion_mystic_flare_stack_count_probe() {
    // 20 Mystic Flare pulses grant +20 INT stacks (+240 max_mana, +20 atk_dmg) in both engines.
    let (mut s, [sky, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SKYWRATH_MAGE)
            .level(18)
            .learn(Ab::MYSTIC_FLARE, 3)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(350)
            .level(25)
            .items([ItemId::HEART; 3])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // L18 Skywrath: INT = 25 + 17*4.1 = 94.7 -> max_mana = 75 + 94*12 = 1203, atk_dmg = 115.
    s.observe(sky).max_mana.assert_eq(1203);
    s.observe(sky).attack_damage.assert_eq(115);

    s.hero(sky)
        .cast_on(Ab::MYSTIC_FLARE, arena_east(350))
        .until_cast();
    s.advance(2.35.s());

    // 20 Mystic Flare pulses -> +20 INT (+240 max_mana = 1443, +20 atk_dmg = 135) in dotaoss; probe live Dota 7029!
    s.observe(sky).max_mana.assert_eq(1443);
    s.observe(sky).attack_damage.assert_eq(135);
}
