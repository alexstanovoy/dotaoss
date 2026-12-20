//! Riki base stats, growth, innate Backstab, and Cloak and Dagger tests (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset, item};

use super::fx;

#[test]
fn riki_base_stats_level_1_l2_and_l30() {
    // Build 7029: AGI primary, STR 18 (+2.0), AGI 26 (+2.4), INT 14 (+1.3),
    // armor 0 (+26/6 = 13/3), dmg 22..26 (+26 AGI = 48..52 -> avg 50), MS 315,
    // HP 200 + 18*20 = 560, Mana 75 + 14*12 = 243!
    let (mut s, [riki, _]) = TestServer::arena([
        Seat::rad(HeroId::RIKI).level(1).held().no_auto_attack(),
        Seat::dire(HeroId::LION).east(900).held().no_auto_attack(),
    ])
    .build();

    s.observe(riki).max_hp.assert_eq(560);
    s.observe(riki).max_mana.assert_eq(243);
    s.observe(riki).move_speed.assert_eq(fx(315));
    s.observe(riki).attack_damage.assert_eq(50);
    s.observe(riki)
        .armor
        .assert_ratio(13, 3, "L1 Riki armor 26/6");

    // L2 (+1): STR 20 (600 HP), AGI 28.4 (dmg 52), INT 15.3 (255 mana).
    s.hero(riki).level(2);
    s.observe(riki).max_hp.assert_eq(600);
    s.observe(riki).max_mana.assert_eq(255);
    s.observe(riki).attack_damage.assert_eq(52);

    // L30 (+29, no attribute bonus spent): STR 76 (1720 HP), AGI 95.6 (dmg 119), INT 51.7 (687 mana).
    s.hero(riki).level(30);
    s.observe(riki).max_hp.assert_eq(1720);
    s.observe(riki).max_mana.assert_eq(687);
    s.observe(riki).attack_damage.assert_eq(119);
}

#[test]
#[ignore = "pv3 RED: riki_innate_backstab starts at ability level 0 instead of 1 at L1"]
fn riki_innate_backstab_starts_at_level_1() {
    let (s, [riki, _]) = TestServer::arena([
        Seat::rad(HeroId::RIKI).level(1).held().no_auto_attack(),
        Seat::dire(HeroId::LION).east(900).held().no_auto_attack(),
    ])
    .build();

    // Control: base stats live at L1.
    s.observe(riki).max_hp.assert_eq(560);
    s.observe(riki).attack_damage.assert_eq(50);
    // Innate Backstab must start at ability level 1 at hero L1.
    s.observe(riki)
        .ability(Ab::RIKI_INNATE_BACKSTAB)
        .level
        .assert_eq(1);
}

#[test]
#[ignore = "pv3 RED: Q16.16 AGI growth truncation gives 61/73/97 dmg and 8.33331/12.33331 armor at L6/L11/L21"]
fn riki_exact_integer_growth_at_l6_l11_and_l21() {
    let (mut s, [riki, _]) = TestServer::arena([
        Seat::rad(HeroId::RIKI).level(1).held().no_auto_attack(),
        Seat::dire(HeroId::LION).east(900).held().no_auto_attack(),
    ])
    .build();

    // Control: L1 exact stats match in both engines.
    s.observe(riki).attack_damage.assert_eq(50);

    // L6: STR 28 (760), AGI 26 + 5*2.4 = 38 exact -> dmg 62, armor 38/6 = 19/3.
    s.hero(riki).level(6);
    s.observe(riki).max_hp.assert_eq(760);
    // Exact: the oracle's whole-point slack would also accept dotaoss's 61.
    s.observe(riki).attack_damage.assert_in(Interval::exact(62));
    s.observe(riki)
        .armor
        .assert_ratio(19, 3, "L6 Riki armor 38/6");

    // L11: STR 38 (960), AGI 26 + 10*2.4 = 50 exact -> dmg 74, armor 50/6 = 25/3; INT 27 -> mana 399.
    s.hero(riki).level(11);
    s.observe(riki).max_hp.assert_eq(960);
    s.observe(riki).max_mana.assert_eq(399);
    s.observe(riki).attack_damage.assert_in(Interval::exact(74));
    s.observe(riki)
        .armor
        .assert_ratio(25, 3, "L11 Riki armor 50/6");

    // L21: STR 58 (1360), AGI 26 + 20*2.4 = 74 exact -> dmg 98, armor 74/6 = 37/3; INT 40 -> mana 555.
    s.hero(riki).level(21);
    s.observe(riki).max_hp.assert_eq(1360);
    s.observe(riki).max_mana.assert_eq(555);
    s.observe(riki).attack_damage.assert_in(Interval::exact(98));
    s.observe(riki)
        .armor
        .assert_ratio(37, 3, "L21 Riki armor 74/6");
}

#[test]
fn riki_innate_backstab_angle_scaling_l20r_potency_break_and_illusions() {
    let (mut s, [riki, foe, breaker]) = TestServer::arena([
        Seat::rad(HeroId::RIKI)
            .level(1)
            .items([ItemId::DIFFUSAL_BLADE, ItemId::MANTA])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(200)
            .level(1)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::VIPER)
            .at(arena_offset(200, 220))
            .level(6)
            .learn(Ab::VIPER_STRIKE, 1)
            .items([item("item_gem")])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Permanently face Lion East (facing +X): West (east(100)) is behind, East (east(300)) is front.
    s.hero(foe).at(arena_east(200)).move_to(arena_east(360));
    s.advance(250.ms());
    s.hero(foe).at(arena_east(200)).hold();

    // L1 + Diffusal (+15 AGI) + Manta (+26 AGI) => AGI = 26 + 41 = 67.
    // Lion L1 armor = 18 / 6 = 3 -> phys mult = 1 / 1.18; damage reads as the ceiling of the loss.
    // Backstab L1: 0.60 * 67 = 40.2 -> ceil(34.07) = 35. Diffusal burn: 40 front, 44 (+10%) behind.
    s.hero(riki).at(arena_east(100)).hold();
    s.set_mana(foe, 200);
    let m_b1 = s.checkpoint();
    s.hero(riki).attack(foe).until_hit_on(foe);
    s.hero(riki).hold();
    s.advance(100.ms());
    s.observe_damage_since(m_b1, foe)
        .by(Ab::RIKI_INNATE_BACKSTAB)
        .assert_in(Interval::data(
            "L1 behind Backstab (67 AGI): live Dota 7029 35, dotaoss 34 until RED riki_backstab_bonus_keeps_its_fraction",
            34..=35,
        ));
    s.observe(foe).mana.assert_in(Interval::data(
        "L1 behind Diffusal +10% burn (200-44=156)",
        154..=159,
    ));

    // Front (East of East-facing Lion): 0 Backstab damage, unboosted 40 mana burn (200-40=160).
    s.hero(riki).at(arena_east(300)).hold();
    s.set_mana(foe, 200);
    let m_f1 = s.checkpoint();
    s.hero(riki).attack(foe).until_hit_on(foe);
    s.hero(riki).hold();
    s.advance(100.ms());
    s.observe_damage_since(m_f1, foe)
        .by(Ab::RIKI_INNATE_BACKSTAB)
        .assert_eq(0);
    s.observe(foe).mana.assert_in(Interval::data(
        "L1 front Diffusal base 40 burn (200-40=160)",
        158..=163,
    ));

    // Break (Viper Strike) disables Backstab damage AND bonus potency.
    s.hero(riki).at(arena_east(100)).hold();
    s.hero(breaker).cast_on(Ab::VIPER_STRIKE, riki).until_cast();
    s.wait_effect(riki, Ef::VIPER_STRIKE_SLOW);
    s.observe(riki).broken.assert_true();
    s.set_mana(foe, 200);
    let m_brk = s.checkpoint();
    s.hero(riki).attack(foe).until_hit_on(foe);
    s.hero(riki).hold();
    s.advance(100.ms());
    s.observe_damage_since(m_brk, foe)
        .by(Ab::RIKI_INNATE_BACKSTAB)
        .assert_eq(0);
    s.observe(foe).mana.assert_in(Interval::data(
        "Broken Diffusal base 40 burn (200-40=160)",
        158..=163,
    ));

    // Wait Viper Strike Break off and heal Riki back up.
    s.wait_effect_end(riki, Ef::VIPER_STRIKE_SLOW);
    s.hero(riki).set_pools(100, 100);

    // L15: potency steps up to +20% (48 mana burn -> 152), AGI = 100.6, mult = 1.30:
    // ceil(130.78 / 1.18) = 111 (flooring to 130 also gives 111).
    s.hero(riki).level(15).at(arena_east(100)).hold();
    s.set_mana(foe, 200);
    s.advance(100.ms());
    let m_15 = s.checkpoint();
    s.hero(riki).attack(foe).until_hit_on(foe);
    s.hero(riki).hold();
    s.advance(100.ms());
    s.observe_damage_since(m_15, foe)
        .by(Ab::RIKI_INNATE_BACKSTAB)
        .assert_in(Interval::exact(111));
    s.observe(foe).mana.assert_in(Interval::data(
        "L15 behind Diffusal +20% burn (200-48=152)",
        150..=155,
    ));

    // L20 + L20R special_bonus_unique_riki_1 (+0.3 Backstab mult): AGI = 112.6, mult = 1.85:
    // ceil(208.31 / 1.18) = 177.
    s.hero(riki).level(20);
    s.advance(100.ms());
    s.hero(riki).talent("special_bonus_unique_riki_1");
    s.advance(100.ms());
    let m_20 = s.checkpoint();
    s.hero(riki).attack(foe).until_hit_on(foe);
    s.hero(riki).hold();
    s.advance(100.ms());
    s.observe_damage_since(m_20, foe)
        .by(Ab::RIKI_INNATE_BACKSTAB)
        .assert_in(Interval::exact(177));

    // L30: potency steps up to +30% (52 mana burn -> 148); AGI = 136.6, mult = 2.35:
    // ceil(321.01 / 1.18) = 273.
    s.hero(riki).level(30);
    s.set_mana(foe, 200);
    s.advance(100.ms());
    let m_30 = s.checkpoint();
    s.hero(riki).attack(foe).until_hit_on(foe);
    s.hero(riki).hold();
    s.advance(100.ms());
    s.observe(foe).mana.assert_in(Interval::data(
        "L30 behind Diffusal +30% burn (200-52=148)",
        146..=151,
    ));
    s.observe_damage_since(m_30, foe)
        .by(Ab::RIKI_INNATE_BACKSTAB)
        .assert_in(Interval::exact(273));

    // Manta illusions deal 0 Backstab damage even from behind!
    s.hero(riki).at(arena_east(100)).hold();
    s.hero(riki).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill0 = s.illusion(riki, 0);
    let ill1 = s.illusion(riki, 1);
    s.unit(ill0).hold();
    s.unit(ill1).hold();
    s.hero(riki).at(arena_east(-300)).hold();
    s.hero(foe).set_pools(100, 100);
    let m_ill = s.checkpoint();
    s.unit(ill0).attack(foe);
    s.unit(ill1).attack(foe);
    s.advance(2.0.s());
    s.unit(ill0).hold();
    s.unit(ill1).hold();
    s.observe_damage_since(m_ill, foe)
        .by(Ab::RIKI_INNATE_BACKSTAB)
        .assert_eq(0);
    s.observe_damage_since(m_ill, foe)
        .total()
        .assert_in(Interval::data("Manta illusions attack foe", 20..=800));
}

#[test]
#[ignore = "pv3 RED: Backstab floors its Agility bonus before armor, so L1 Riki with 67 AGI deals ceil(40 / 1.18) = 34 to a 3-armor Lion instead of live Dota 7029's ceil(40.2 / 1.18) = 35"]
fn riki_backstab_bonus_keeps_its_fraction() {
    let (mut s, [riki, foe]) = TestServer::arena([
        Seat::rad(HeroId::RIKI)
            .level(1)
            .items([ItemId::MANTA])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(200)
            .level(1)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Face Lion East (+X), so Riki at east(100) attacks it from behind.
    s.hero(foe).at(arena_east(200)).move_to(arena_east(360));
    s.advance(250.ms());
    s.hero(foe).at(arena_east(200)).hold();
    s.hero(riki).at(arena_east(100)).hold();

    // Control: Manta alone gives 52 AGI -> 0.60 * 52 = 31.2; flooring to 31 changes nothing
    // through Lion's 3 armor: ceil(31.2 / 1.18) = ceil(31 / 1.18) = 27 in both engines.
    let m_manta = s.checkpoint();
    s.hero(riki).attack(foe).until_hit_on(foe);
    s.hero(riki).hold();
    s.advance(100.ms());
    s.observe_damage_since(m_manta, foe)
        .by(Ab::RIKI_INNATE_BACKSTAB)
        .assert_in(Interval::exact(27));

    // Diffusal adds 15 AGI -> 67 AGI -> 0.60 * 67 = 40.2: ceil(40.2 / 1.18) = 35 on live Dota 7029,
    // while the floored 40 gives ceil(40 / 1.18) = 34.
    s.hero(riki).item(ItemId::DIFFUSAL_BLADE);
    s.advance(100.ms());
    let m_diffusal = s.checkpoint();
    s.hero(riki).attack(foe).until_hit_on(foe);
    s.hero(riki).hold();
    s.advance(100.ms());
    s.observe_damage_since(m_diffusal, foe)
        .by(Ab::RIKI_INNATE_BACKSTAB)
        .assert_in(Interval::exact(35));
}

#[test]
fn cloak_and_dagger_fade_ranks_l10l_invis_ms_smoke_break_and_tp() {
    let (mut s, [riki, foe, breaker]) = TestServer::arena([
        Seat::rad(HeroId::RIKI)
            .level(18)
            .skills(&[(Ab::SMOKE_SCREEN, 1), (Ab::CLOAK_AND_DAGGER, 1)])
            .items([ItemId::TOWN_PORTAL_SCROLL])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(120)
            .level(1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::VIPER)
            .at(arena_offset(200, 220))
            .level(6)
            .learn(Ab::VIPER_STRIKE, 1)
            .items([item("item_gem")])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // R1 fade delay = 4.0s: attack breaks invis, still visible at 3.3s, invisible by 4.5s.
    s.advance(4.5.s());
    s.observe(riki).invisible.assert_true();
    s.hero(riki).attack(foe).until_hit_on(foe);
    s.hero(riki).hold();
    s.observe(riki).invisible.assert_false();
    s.advance(3.3.s());
    s.observe(riki).invisible.assert_false();
    s.advance(1.2.s());
    s.observe(riki).invisible.assert_true();

    // R2 fade delay = 3.0s: attack breaks invis, still visible at 2.3s, invisible by 3.5s.
    s.hero(foe).set_pools(100, 100);
    s.hero(riki).learn(Ab::CLOAK_AND_DAGGER, 1);
    s.advance(100.ms());
    s.hero(riki).attack(foe).until_hit_on(foe);
    s.hero(riki).hold();
    s.observe(riki).invisible.assert_false();
    s.advance(2.3.s());
    s.observe(riki).invisible.assert_false();
    s.advance(1.2.s());
    s.observe(riki).invisible.assert_true();

    // R3 fade delay = 2.0s: attack breaks invis, still visible at 1.4s, invisible by 2.4s.
    s.hero(foe).set_pools(100, 100);
    s.hero(riki).learn(Ab::CLOAK_AND_DAGGER, 1);
    s.advance(100.ms());
    s.hero(riki).attack(foe).until_hit_on(foe);
    s.hero(riki).hold();
    s.observe(riki).invisible.assert_false();
    s.advance(1.4.s());
    s.observe(riki).invisible.assert_false();
    s.advance(1.0.s());
    s.observe(riki).invisible.assert_true();

    // L10L special_bonus_unique_riki_8 (+10% invis MS): 315 * 1.1 = 346.5.
    s.hero(riki).talent("special_bonus_unique_riki_8");
    s.advance(100.ms());
    s.observe(riki)
        .move_speed
        .assert_eq(Fixed::from_ratio(3465, 10));

    // Casting Smoke Screen preserves Cloak and Dagger invisibility.
    s.hero(riki)
        .cast_on(Ab::SMOKE_SCREEN, arena_east(-300))
        .until_cast();
    s.advance(200.ms());
    s.observe(riki).invisible.assert_true();

    // Break (Viper Strike) reveals already-invisible Riki and prevents re-fading until Break ends!
    s.hero(breaker).cast_on(Ab::VIPER_STRIKE, riki).until_cast();
    s.wait_effect(riki, Ef::VIPER_STRIKE_SLOW);
    s.advance(500.ms());
    s.observe(riki).broken.assert_true();
    s.observe(riki).invisible.assert_false();
    s.advance(2.4.s()); // past R3 2.0s fade delay, still inside 5s Viper Strike Break!
    s.observe(riki).broken.assert_true();
    s.observe(riki).invisible.assert_false();
    s.wait_effect_end(riki, Ef::VIPER_STRIKE_SLOW);
    s.hero(riki).set_pools(100, 100);
    s.advance(2.5.s());
    s.observe(riki).invisible.assert_true();
    s.observe(riki)
        .move_speed
        .assert_eq(Fixed::from_ratio(3465, 10));

    // TP Scroll channel while invisible preserves Cloak and Dagger invisibility.
    s.hero(riki).refresh_hero(true, true);
    s.hero(riki)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, arena_offset(-11488, -2722));
    s.advance(600.ms());
    s.observe(riki).invisible.assert_true();
    s.hero(riki).hold();
    s.advance(2.5.s());
}

#[test]
#[ignore = "pv3 RED: Cloak and Dagger grants +300 kill bonus XP from legacy KV instead of +0 on live Dota 7029"]
fn cloak_and_dagger_does_not_grant_removed_kill_bonus_xp() {
    // Live Dota 7029: solo kill on L1 Lion grants 101 XP with R0 Cloak (control) AND 101 XP with
    // R3 Cloak (+0 bonus; the old bonus_xp_kill KV key is inert in 7.42a).
    // dotaoss: grants 100 XP at R0 and 400 XP (+300 bonus) at R3!
    let (mut s, [riki, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::RIKI).level(18).held().no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(120)
            .level(1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(260)
            .level(1)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Control: solo kill L1 Lion WITHOUT Cloak and Dagger learned (R0 -> ~100/101 XP).
    s.hero(foe1).set_pools(10, 100);
    s.advance(100.ms());
    let xp0 = s.observe(riki).xp;
    s.hero(riki).attack(foe1);
    s.advance(1.0.s());
    s.hero(riki).hold();
    s.observe(foe1).alive.assert_false();
    (s.observe(riki).xp - xp0).assert_in(Interval::data(
        "Control R0 solo L1 kill XP: live Dota 7029 101, dotaoss 100",
        100..=101,
    ));

    // With R3 Cloak and Dagger: live Dota 7029 still grants only base kill XP (101, +0 bonus)!
    s.hero(riki)
        .learn(Ab::CLOAK_AND_DAGGER, 3)
        .at(arena_east(140))
        .hold();
    s.hero(foe2).set_pools(10, 100);
    s.advance(100.ms());
    let xp1 = s.observe(riki).xp;
    s.hero(riki).attack(foe2);
    s.advance(1.0.s());
    s.hero(riki).hold();
    s.observe(foe2).alive.assert_false();
    (s.observe(riki).xp - xp1).assert_in(Interval::data(
        "R3 Cloak solo L1 kill XP has no +300 bonus (101 on live Dota 7029)",
        100..=101,
    ));
}
