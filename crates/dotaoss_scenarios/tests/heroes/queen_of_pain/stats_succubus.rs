//! Base stats, per-level growth, stat talents (L10L +7 STR, L15L +35 dmg), and Succubus innate (proximity spell lifesteal, Break, innate L1) (build 7029).

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use super::fx;

#[test]
fn qop_base_stats_level_1_l2_l30_and_stat_talents() {
    // Build 7029: INT primary, STR 20 (+2.4), AGI 20 (+2.5), INT 25 (+3.7),
    // armor 0 (+20/6 = 10/3), dmg 26..32 (+25 INT = 51..57 -> avg 54), MS 290,
    // HP 200 + 20*20 = 600, Mana 75 + 25*12 = 375!
    let (mut s, [qop, _]) = TestServer::arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .level(1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(900).held().no_auto_attack(),
    ])
    .build();

    s.observe(qop).max_hp.assert_eq(600);
    s.observe(qop).max_mana.assert_eq(375);
    s.observe(qop).move_speed.assert_eq(fx(290));
    s.observe(qop).attack_damage.assert_eq(54);
    s.observe(qop)
        .armor
        .assert_ratio(10, 3, "L1 QoP armor 20/6");

    // L2: STR 22.4 (640 HP), INT 28.7 (411 mana, 57 avg dmg).
    s.hero(qop).level(2);
    s.observe(qop).max_hp.assert_eq(640);
    s.observe(qop).max_mana.assert_eq(411);
    s.observe(qop).attack_damage.assert_eq(57);

    // L6 & L11 exact STR/AGI/mana growth.
    s.hero(qop).level(6);
    s.observe(qop).max_hp.assert_eq(840);
    s.hero(qop).level(11);
    s.observe(qop).max_hp.assert_eq(1080);
    s.observe(qop).max_mana.assert_eq(819);
    s.observe(qop)
        .armor
        .assert_ratio(15, 2, "L11 QoP armor 45/6");

    // L21 exact STR/AGI/mana growth (note: both live Dota float32 and dotaoss Q16.16 give 127 dmg at L21).
    s.hero(qop).level(21);
    s.observe(qop).max_hp.assert_eq(1560);
    s.observe(qop).max_mana.assert_eq(1263);
    s.observe(qop)
        .armor
        .assert_ratio(35, 3, "L21 QoP armor 70/6");

    // L30: STR 20 + 29*2.4 = 89.6 (1980 HP), INT 25 + 29*3.7 = 132.3 (1659 mana, 161 avg dmg).
    s.hero(qop).level(30);
    s.observe(qop).max_hp.assert_eq(1980);
    s.observe(qop).max_mana.assert_eq(1659);
    s.observe(qop).attack_damage.assert_eq(161);

    // L10L (+7 STR -> +140 HP = 2120) and L15L (+35 attack damage -> 196)!
    s.hero(qop).talent("special_bonus_strength_7");
    s.observe(qop).max_hp.assert_eq(2120);
    s.hero(qop).talent("special_bonus_attack_damage_35");
    s.observe(qop).attack_damage.assert_eq(196);
}

#[test]
#[ignore = "pv3 RED: Succubus innate starts at ability level 0 instead of 1 at L1"]
fn qop_succubus_innate_starts_at_level_1() {
    // Live Dota 7029: innate queenofpain_succubus starts at ability level 1 at L1 (control: base HP 600,
    // mana 375, attack_damage 54 match in both engines).
    // dotaoss: leaves ability_level.queenofpain_succubus == 0 at L1!
    let (s, [qop, _]) = TestServer::arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .level(1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(900).held().no_auto_attack(),
    ])
    .build();

    s.observe(qop).max_hp.assert_eq(600);
    s.observe(qop).max_mana.assert_eq(375);
    s.observe(qop).attack_damage.assert_eq(54);
    s.observe(qop).ability(Ab::SUCCUBUS).level.assert_eq(1);
}

#[test]
#[ignore = "pv3 RED: Q16.16 INT growth truncation gives 90 attack_damage instead of 91 at L11"]
fn qop_exact_integer_int_growth_at_l11() {
    // Live Dota 7029: at L11, INT = 25 + 10*3.7 = 62.0 -> max_mana = 819 (control: passes in both)
    // and attack_damage = 29 + 62 = 91!
    // dotaoss: Q16.16 `3.7` truncation gives 90 attack_damage at L11!
    // (Note: at L21 live Dota 7029's own float32 `20*3.7f` also truncates to 127 dmg, so excluded here.)
    let (mut s, [qop, _]) = TestServer::arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .level(1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(900).held().no_auto_attack(),
    ])
    .build();

    s.observe(qop).attack_damage.assert_eq(54);
    s.hero(qop).level(11);
    s.observe(qop).max_mana.assert_eq(819);
    // Exact: the oracle's whole-point slack would also accept dotaoss's 90.
    s.observe(qop).attack_damage.assert_in(Interval::exact(91));
}

#[test]
fn succubus_proximity_spell_lifesteal_close_vs_far_and_break() {
    // Build 7029 Succubus innate: 17% spell lifesteal at <= 150u, 3% at >= 800u, 0% when Broken!
    let (mut s, [qop, foe]) = TestServer::arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .level(18)
            .skills(&[(Ab::SONIC_WAVE, 3)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(150)
            .level(25)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Close (150u): high proximity spell lifesteal (~95 HP over 2.2s)!
    s.set_hp(qop, 400);
    let hp_close = s.observe(qop).hp;
    s.hero(qop)
        .cast_on(Ab::SONIC_WAVE, arena_east(150))
        .until_cast();
    s.advance(2.2.s());
    (s.observe(qop).hp - hp_close).assert_in(Interval::data(
        "Succubus close (150u) Sonic Wave heal",
        68..=120,
    ));

    // 2. Far (850u): 3% spell lifesteal (~36 HP over 2.5s)!
    s.hero(foe).at(arena_east(850)).hold().set_pools(100, 100);
    s.hero(qop).refresh_hero(true, true);
    s.set_hp(qop, 400);
    let hp_far = s.observe(qop).hp;
    s.hero(qop)
        .cast_on(Ab::SONIC_WAVE, arena_east(600))
        .until_cast();
    s.advance(2.5.s());
    (s.observe(qop).hp - hp_far).assert_in(Interval::data(
        "Succubus far (850u) 3% Sonic Wave heal",
        22..=48,
    ));

    // 3. Broken at close range (150u): 0% spell lifesteal (only ~17 base regen)!
    s.hero(foe).at(arena_east(150)).hold().set_pools(100, 100);
    s.hero(qop).refresh_hero(true, true);
    s.set_hp(qop, 400);
    s.hero(qop).break_passives(3.s());
    let hp_brk = s.observe(qop).hp;
    s.hero(qop)
        .cast_on(Ab::SONIC_WAVE, arena_east(150))
        .until_cast();
    s.advance(2.2.s());
    (s.observe(qop).hp - hp_brk).assert_in(Interval::data(
        "Broken Succubus 0 lifesteal (base regen only)",
        8..=22,
    ));
}
