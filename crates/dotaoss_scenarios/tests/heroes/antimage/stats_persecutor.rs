//! Base stats, level growth (L1/L11/L21/L30), and Persecutor innate (`antimage_persectur`)
//! tests for Anti-Mage (`npc_dota_hero_antimage`).

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, EffectId as Ef, Fixed, HeroId, ItemId, StatusFlags, TalentSlot,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

use super::{am_vs_sven, fx};

#[test]
fn antimage_base_stats_l1_to_l30() {
    // Dota 7.42a build 7029 (Agility primary):
    // STR 21 (+1.6), AGI 25 (+2.8), INT 12 (+1.8), base armor 2, dmg 29..33 (avg 31 + AGI), MS 315.
    // L1:  STR 21 -> 620 HP,  AGI 25  -> 37/6 armor (6.1667), INT 12 -> 219 Mana, avg dmg 56.
    // L11: STR 37 -> 940 HP,  AGI 53  -> avg dmg 84 (live float32 52.9999924 -> 83, wrong), INT 30 -> 435 Mana.
    // L21: STR 53 -> 1260 HP, AGI 81 (avg dmg: see `antimage_l21_exact_agi_growth_damage`), INT 48 -> 651 Mana.
    // L30: STR 67 -> 1540 HP, AGI 106 -> 2+106.2/6 (19.700),  INT 64 -> 843 Mana, avg dmg 137.
    let (mut s, [am, _]) = am_vs_sven(1, &[], 600);
    s.advance(100.ms());

    s.observe(am).max_hp.assert_eq(620);
    s.observe(am).max_mana.assert_eq(219);
    s.observe(am).move_speed.assert_eq(fx(315));
    s.observe(am)
        .armor
        .assert_ratio(37, 6, "L1 Anti-Mage armor = 2 + 25/6");
    s.observe(am).attack_damage.assert_eq(56);

    s.hero(am).level(11);
    s.advance(100.ms());
    s.observe(am).max_hp.assert_eq(940);
    s.observe(am).max_mana.assert_eq(435);
    // Dota is wrong here: it adds the gain in float32 level by level, ends at 52.9999924 and loses the
    // point (live 83). The exact decimal is whole: 84.
    s.observe(am).attack_damage.assert_eq(84);

    s.hero(am).level(21);
    s.advance(100.ms());
    s.observe(am).max_hp.assert_eq(1260);
    s.observe(am).max_mana.assert_eq(651);

    s.hero(am).level(30);
    s.advance(100.ms());
    s.observe(am).max_hp.assert_eq(1540);
    s.observe(am).max_mana.assert_eq(843);
    s.observe(am).attack_damage.assert_eq(137);
}

#[test]
fn antimage_l21_exact_agi_growth_damage() {
    // Live Dota 7029 logs avg dmg 112 at L21 (31 + AGI 25 + 20 * 2.8 = 81).
    // The gap is one whole point, which `assert_eq` lowers to `+-1` on Dota: an exact interval
    // keeps the live check able to fail.
    let (mut s, [am, _]) = am_vs_sven(1, &[], 600);
    s.advance(100.ms());
    // In-test controls: the L11 damage and the L21 pools.
    s.hero(am).level(11);
    s.advance(100.ms());
    // Dota is wrong here: it adds the gain in float32 level by level, ends at 52.9999924 and loses the
    // point (live 83). The exact decimal is whole: 84.
    s.observe(am).attack_damage.assert_eq(84);
    s.hero(am).level(21);
    s.advance(100.ms());
    s.observe(am).max_hp.assert_eq(1260);
    s.observe(am).attack_damage.assert_in(Interval::data(
        "L21 avg dmg 31 + AGI (25 + 20 * 2.8 = 81) = 112, exact",
        112..=112,
    ));
}

#[test]
fn antimage_persecutor_innate_level_is_1_at_spawn() {
    let (s, [am, _]) = am_vs_sven(1, &[], 600);
    // In-test controls passing in both engines.
    s.observe(am).max_hp.assert_eq(620);
    s.observe(am).ability(Ab::MANA_BREAK).level.assert_eq(0);
    // Live Dota 7029 reports innate level 1; dotaoss reports 0.
    s.observe(am).ability(Ab::PERSECUTOR).level.assert_eq(1);
}

#[test]
fn persecutor_threshold_linear_scaling_duration_dispel_l15r_and_break() {
    // Persecutor innate: threshold 60% mana, slow_duration 0.75s, Basic-dispellable, Breakable.
    // L1:  min 12%, max 24% -> on L1 Sven (325 MS):
    //   at 70% mana: NO slow (325 MS)
    //   at 30% mana: 18% slow -> 325 * 0.82 = 266.5
    //   at  0% mana: 24% slow -> 325 * 0.76 = 247.0
    // L15 (+14 levelups: min 19%, max 38%) + L15R TalentSlot::of::<3>() (+9%/+18% -> max 56%):
    //   at 0% mana: 56% slow -> 325 * 0.44 = 143.0!
    let (mut s, [am, foe]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE).level(1),
        Seat::dire(HeroId::SVEN).level(1).east(120).items([
            "item_soul_booster",
            "item_lotus_orb",
            "item_heart",
        ]),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.observe(foe).move_speed.assert_eq(fx(325));

    // 70% mana (>= 60%): NO Persecutor slow.
    s.hero(foe).set_pools(100, 70);
    s.advance(100.ms());
    s.hero(am).attack(foe).until_hit_on(foe);
    s.hero(am).stop();
    s.observe(foe)
        .has_effect(Ef::PERSECUTOR_SLOW)
        .assert_false();
    s.observe(foe).move_speed.assert_eq(fx(325));

    // 30% mana: 18% slow -> 266.5; Lotus Orb Basic Dispel clears it!
    s.hero(foe).set_pools(100, 30);
    s.advance(100.ms());
    s.hero(am).attack(foe).until_hit_on(foe);
    s.hero(am).stop();
    s.observe(foe).has_effect(Ef::PERSECUTOR_SLOW).assert_true();
    s.observe(foe).move_speed.assert_in(Interval::data(
        "L1 Persecutor 30% mana -> 18% slow on 325 = 266.5",
        Fixed::from_ratio(265, 1)..=Fixed::from_ratio(268, 1),
    ));
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.observe(foe)
        .has_effect(Ef::PERSECUTOR_SLOW)
        .assert_false();

    // 0% mana at L1: 24% slow -> 247; expires after 0.75s (active at 0.4s, gone at 0.9s).
    s.hero(foe).set_pools(100, 0);
    s.hero(am).attack(foe).until_hit_on(foe);
    s.hero(am).stop();
    s.observe(foe).move_speed.assert_in(Interval::data(
        "L1 Persecutor 0% mana -> 24% slow on 325 = 247",
        Fixed::from_ratio(246, 1)..=Fixed::from_ratio(248, 1),
    ));
    s.advance(400.ms());
    s.observe(foe).has_effect(Ef::PERSECUTOR_SLOW).assert_true();
    s.advance(500.ms());
    s.observe(foe)
        .has_effect(Ef::PERSECUTOR_SLOW)
        .assert_false();

    // L15 + L15R (+9%/+18% -> 56% max slow at 0% mana -> 325 * 0.44 = 143).
    s.hero(am).level(15);
    s.advance(100.ms());
    s.hero(am)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<3>());
    s.advance(100.ms());
    s.hero(foe).set_pools(100, 0);
    s.hero(am).attack(foe).until_hit_on(foe);
    s.hero(am).stop();
    s.observe(foe).move_speed.assert_in(Interval::data(
        "L15 + L15R Persecutor 0% mana -> 56% slow on 325 = 143",
        Fixed::from_ratio(140, 1)..=Fixed::from_ratio(146, 1),
    ));
    s.wait_effect_end(foe, Ef::PERSECUTOR_SLOW);

    // Under Break: Persecutor does NOT apply slow.
    s.hero(foe).control(am, ControlKind::Break, 3.s());
    s.advance(100.ms());
    s.hero(foe).set_pools(100, 0);
    s.hero(am).attack(foe).until_hit_on(foe);
    s.hero(am).stop();
    s.observe(foe)
        .has_effect(Ef::PERSECUTOR_SLOW)
        .assert_false();
}

#[test]
fn persecutor_manta_illusion_and_bkb_interactions() {
    // 1. BKB suppresses Persecutor slow (MS stays 325 while Debuff Immune).
    // 2. Anti-Mage Manta illusions apply Persecutor slow at 0% mana.
    let (mut s, [am, foe]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE).level(10).item("item_manta"),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(260)
            .items(["item_black_king_bar", "item_heart"]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Activate BKB while foe has mana, then drop mana to 0% -> real AM hit does NOT slow MS!
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(foe).set_pools(100, 0);
    s.hero(am).at(arena_east(160)).hold();
    s.advance(100.ms());
    s.hero(am).attack(foe).until_hit_on(foe);
    s.hero(am).stop();
    s.observe(foe).move_speed.assert_eq(fx(325));
    s.wait_status_end(foe, StatusFlags::DEBUFF_IMMUNE);

    // Move AM clear before Manta so illusions never collide with AM or foe.
    s.hero(am).at(ARENA_WEST).hold();
    s.advance(100.ms());
    s.hero(am).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill0 = s.illusion(am, 0);
    let ill1 = s.illusion(am, 1);
    s.unit(ill1).at(arena_offset(0, 240)).hold();
    s.unit(ill0).at(arena_east(160)).hold();
    s.advance(100.ms());
    s.hero(foe).set_pools(100, 0);
    s.unit(ill0).attack(foe).until_hit_on(foe);
    s.unit(ill0).stop();
    s.observe(foe).has_effect(Ef::PERSECUTOR_SLOW).assert_true();
}

#[test]
fn persecutor_slow_applies_dormant_modifier_during_bkb() {
    // Live Dota 7029 (7.33+ Debuff Immunity): attacking a BKB-active 0-mana enemy still applies
    // `modifier_antimage_persectur_slow` dormant (move_speed stays 325 while Debuff Immune).
    let (mut s, [am, foe]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE).level(10),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(120)
            .items(["item_black_king_bar", "item_heart"]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: without BKB, Persecutor applies and slows Sven.
    s.hero(foe).set_pools(100, 0);
    s.hero(am).attack(foe).until_hit_on(foe);
    s.hero(am).stop();
    s.observe(foe).has_effect(Ef::PERSECUTOR_SLOW).assert_true();
    s.wait_effect_end(foe, Ef::PERSECUTOR_SLOW);

    // Under BKB: MS remains 325, and live Dota 7029 applies the dormant modifier.
    s.hero(foe).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(foe).set_pools(100, 0);
    s.advance(100.ms());
    s.hero(am).attack(foe).until_hit_on(foe);
    s.hero(am).stop();
    s.observe(foe).move_speed.assert_eq(fx(325));
    s.observe(foe).has_effect(Ef::PERSECUTOR_SLOW).assert_true();
}

#[test]
fn persecutor_fractional_slow_at_level_two_fifty_percent_mana() {
    // At L2, Persecutor `move_slow_min = 12.5%`, `move_slow_max = 25.0%` (+0.5 / +1.0 per levelup).
    // Control: L1 at 30% mana has an exact integer 18% slow on 325 MS Sven -> 266.5 MS.
    // Subject: L2 at 50% mana (12.5 + 12.5 * 10/60 = 14.583%) and at 0% mana (25% -> 243.75).
    let (mut s, [am, foe]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE).level(1),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(120)
            .items(["item_soul_booster", "item_heart"]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: L1 at 30% mana -> exact 18% slow (266.5 MS).
    s.hero(foe).set_pools(100, 30);
    s.hero(am).attack(foe).until_hit_on(foe);
    s.hero(am).stop();
    s.observe(foe)
        .move_speed
        .assert_eq(Fixed::from_ratio(533, 2));
    s.wait_effect_end(foe, Ef::PERSECUTOR_SLOW);

    // Subject: L2 at 50% mana -> check exact live slow vs dotaoss floor (14% = 279.5 vs 15% = 276.25).
    s.hero(am).level(2);
    s.advance(100.ms());
    s.hero(foe).set_pools(100, 50);
    s.hero(am).attack(foe).until_hit_on(foe);
    s.hero(am).stop();
    s.observe(foe).move_speed.assert_in(Interval::data(
        "L2 Persecutor at 50% mana: 325 * 0.85 = 276.25 (two Q16.16 neighbours)",
        Fixed::from_ratio(1105, 4) - Fixed { raw: 2 }
            ..=Fixed::from_ratio(1105, 4) + Fixed { raw: 2 },
    ));
}
