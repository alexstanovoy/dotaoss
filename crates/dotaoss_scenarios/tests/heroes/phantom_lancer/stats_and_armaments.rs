//! Base stats (L1–30) and Illusory Armaments (Innate) scenarios for Phantom Lancer.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, offset};

use super::fx;

fn attr_tenths_at(base_tenths: i32, gain_tenths: i32, level: u8) -> i32 {
    (base_tenths + i32::from(level - 1) * gain_tenths) / 10
}

#[test]
fn pl_base_stats_levels_1_to_30() {
    // Phantom Lancer base stats (7.42a build 7029):
    // Primary: Agility. STR 21 (+2.2), AGI 26 (+3.2), INT 21 (+1.8),
    // Armor 0, Damage 26..36 (avg 31 + floor(AGI)), MS 285, HP 200, Mana 75.
    // L6/L11/L16/L21/L26 exact-integer STR/AGI boundary levels are tested separately.
    let (mut s, [pl, _axe]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_LANCER).level(1),
        Seat::dire(HeroId::AXE).east(800).level(1),
    ])
    .passive()
    .build();

    s.observe(pl).move_speed.assert_eq(fx(285));
    for lvl in 1u8..=30 {
        if lvl > 1 {
            s.hero(pl).level(lvl);
            s.advance(100.ms());
        }
        let str_i = attr_tenths_at(210, 22, lvl);
        let agi_i = attr_tenths_at(260, 32, lvl);
        let int_i = attr_tenths_at(210, 18, lvl);
        let boundary = matches!(lvl, 6 | 11 | 16 | 21 | 26);
        if !boundary {
            s.observe(pl).max_hp.assert_eq(200 + str_i * 20);
            s.observe(pl).attack_damage.assert_eq(31 + agi_i);
            s.observe(pl).max_mana.assert_eq(75 + int_i * 12);
        }
    }
}

#[test]
#[ignore = "pv3 RED: Q16.16 AGI growth (3.2) truncates avg attack_damage at L6/L11/L16 in dotaoss (72/88/104; live Dota 7029: 73/89/105)"]
fn pl_stats_exact_integers_at_l6_l11_l16_l21_l26() {
    // Probe exact-integer f32 STR (2.2), AGI (3.2), INT (1.8) boundary levels:
    // L6: STR=32 (max_hp 840), AGI=42 (dmg 73), INT f32=29.999998 (29 -> 423 vs exact 30 -> 435)
    // L11: STR=43 (max_hp 1060), AGI=58 (dmg 89), INT=38/39
    // L16: STR=54 (max_hp 1280), AGI=74 (dmg 105), INT=47/48
    // L21: STR=65 (max_hp 1500)
    // L26: STR=76 (max_hp 1720)
    let (mut s, [pl, _axe]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_LANCER).level(5),
        Seat::dire(HeroId::AXE).east(800).level(1),
    ])
    .passive()
    .build();

    // Control: L5 (STR 29.8 -> 29, max_hp 780; AGI 38.8 -> 38, dmg 69; INT 28.2 -> 28, mana 411).
    s.observe(pl).max_hp.assert_eq(780);
    s.observe(pl).attack_damage.assert_eq(69);
    s.observe(pl).max_mana.assert_eq(411);

    for (lvl, exp_hp, exp_dmg) in [
        (6u8, 840i32, Some(73i32)),
        (11, 1060, Some(89)),
        (16, 1280, Some(105)),
        (21, 1500, None),
        (26, 1720, None),
    ] {
        s.hero(pl).level(lvl);
        s.advance(100.ms());
        s.observe(pl).max_hp.assert_in(Interval::data(
            "Exact f32 integer STR max_hp",
            exp_hp..=exp_hp,
        ));
        if let Some(d) = exp_dmg {
            s.observe(pl).attack_damage.assert_in(Interval::data(
                "Exact f32 integer AGI avg attack_damage",
                d..=d,
            ));
        }
    }
}

#[test]
#[ignore = "pv3 RED: Illusory Armaments innate ability level at spawn is 0 in dotaoss (live Dota 7029: 1)"]
fn pl_illusory_armaments_innate_level_is_1_at_spawn() {
    let (s, [pl, _axe]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_LANCER).level(1),
        Seat::dire(HeroId::AXE).east(800).level(1),
    ])
    .passive()
    .build();
    s.observe(pl)
        .ability(Ab::ILLUSORY_ARMAMENTS)
        .level
        .assert_eq(1);
}

#[test]
fn pl_illusory_armaments_outgoing_floor_duration_l25l_and_unbreakable() {
    // Illusory Armaments (Innate, 7.42a build 7029):
    // 1. Raises illusion outgoing damage floor to (15 + 2 * floor(lvl/3))% of base damage
    //    for 3.0s (5.0s with L25L TalentSlot::of::<6>()) — at L25: 31% floor vs Spirit Lance's 15% base!
    // 2. Unbreakable: Silver Edge Break on PL does NOT prevent Illusory Armaments!
    // Use ranged L1 Lion (18 AGI -> 3.0 armor -> ~0.847 physical factor, 0 melee block):
    //   L25 PL bare base avg dmg = 31 + 102 = 133:
    //   31% boosted hit: ~133 * 0.31 * 0.847 = ~35; 15% expired hit: ~133 * 0.15 * 0.847 = ~17!
    let (mut s, [pl, foe]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_LANCER)
            .level(25)
            .learn(Ab::SPIRIT_LANCE, 4),
        Seat::dire(HeroId::LION)
            .east(450)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::SILVER_EDGE),
    ])
    .passive()
    .build();

    s.hero(pl).cast_on(Ab::SPIRIT_LANCE, foe).until_hit_on(foe);
    let ill0 = s.illusion(pl, 0);
    s.unit(ill0).stop();
    s.observe(ill0)
        .has_effect(Ef::ILLUSORY_ARMAMENTS_BUFF)
        .assert_true();

    // Attack inside 3.0s window -> boosted ~35 dmg!
    s.advance(0.4.s());
    let m_boost = s.checkpoint();
    s.unit(ill0).attack(foe).until_hit_on(foe);
    s.unit(ill0).stop();
    s.observe_damage_since(m_boost, foe)
        .total()
        .assert_in(Interval::data(
            "L25 Illusory Armaments 31% outgoing floor hit inside 3.0s (~35)",
            28..=43,
        ));

    // Wait past 3.0s expiry -> drops back to Spirit Lance 15% outgoing (~17)!
    s.advance(2.8.s());
    let m_post = s.checkpoint();
    s.unit(ill0).attack(foe).until_hit_on(foe);
    s.unit(ill0).stop();
    s.observe_damage_since(m_post, foe)
        .total()
        .assert_in(Interval::data(
            "Post-3.0s expired Spirit Lance 15% hit (~17)",
            12..=23,
        ));

    // Wait for ill0 (8.0s) to expire so it doesn't disguise PL from Lion!
    s.advance(5.2.s());
    // L25L TalentSlot::of::<6>(): +2s duration (3s -> 5s), AND unbreakable under Silver Edge!
    s.hero(pl)
        .talent(TalentSlot::of::<6>())
        .refresh_hero(true, true);
    s.hero(foe).at(offset(ARENA_WEST, 140, 0)).hold();
    s.advance(100.ms());
    s.hero(foe).use_item(ItemId::SILVER_EDGE).until_cast();
    s.wait_for_effect(foe, Ef::SILVER_EDGE_INVIS, 0.8.s());
    s.hero(foe).attack(pl).until_hit_on(pl);
    s.hero(foe).stop();
    s.observe(pl).broken.assert_true();

    s.hero(pl).cast_on(Ab::SPIRIT_LANCE, foe).until_hit_on(foe);
    let ill1 = s.illusion(pl, 0);
    s.unit(ill1).stop();
    // At t=3.5s (> 3.0s bare, < 5.0s L25L): STILL boosted (~35)!
    s.advance(3.4.s());
    let m_l25_in = s.checkpoint();
    s.unit(ill1).attack(foe).until_hit_on(foe);
    s.unit(ill1).stop();
    s.observe_damage_since(m_l25_in, foe)
        .total()
        .assert_in(Interval::data(
            "L25L 5s Illusory Armaments hit at t=3.5s under Break (~35)",
            28..=43,
        ));
    // At t=5.8s (> 5.0s L25L): expired back to ~17!
    s.advance(2.0.s());
    let m_l25_out = s.checkpoint();
    s.unit(ill1).attack(foe).until_hit_on(foe);
    s.unit(ill1).stop();
    s.observe_damage_since(m_l25_out, foe)
        .total()
        .assert_in(Interval::data(
            "L25L post-5.0s expired Spirit Lance 15% hit (~17)",
            12..=23,
        ));
}

#[test]
#[ignore = "pv3 RED: Illusory Armaments outgoing_floor includes Divine Rapier's +350 bonus damage in dotaoss (SOFT illusion hit 59) while live Dota 7029 applies it to base damage only (act 10/10/9 in 3 runs, = bare control 10/10/9)"]
fn pl_illusory_armaments_does_not_grant_rapier_bonus_damage() {
    // Positive control: L3 PL WITHOUT Rapier (base avg dmg 63, L3 outgoing_floor 17% -> ~10.7 raw -> ~9 on L1 Lion).
    // With Divine Rapier (+350 green bonus dmg), live Dota 7029 STILL deals ~9 dmg (Illusory Armaments
    // raises outgoing damage % floor on base damage only, NOT bonus damage!), whereas dotaoss computes
    // floor = (63 + 350) * 17% = 70 raw (~59 post-armor)!
    let (mut s, [pl, foe]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_LANCER)
            .level(3)
            .learn(Ab::SPIRIT_LANCE, 4),
        Seat::dire(HeroId::LION)
            .east(450)
            .level(1)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Control without Rapier: ~9 dmg!
    s.hero(pl).cast_on(Ab::SPIRIT_LANCE, foe).until_hit_on(foe);
    let ill0 = s.illusion(pl, 0);
    s.unit(ill0).stop();
    s.advance(0.4.s());
    let m_ctrl = s.checkpoint();
    s.unit(ill0).attack(foe).until_hit_on(foe);
    s.unit(ill0).stop();
    s.observe_damage_since(m_ctrl, foe)
        .total()
        .assert_in(Interval::data(
            "Control: L3 bare PL illusion hit (~9)",
            6..=14,
        ));

    // Wait for ill0 to expire, equip Divine Rapier (+350 bonus dmg), spawn fresh illusion & hit inside 3.0s!
    s.advance(8.2.s());
    s.hero(pl).item(ItemId::RAPIER).refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.advance(100.ms());
    s.hero(pl).cast_on(Ab::SPIRIT_LANCE, foe).until_hit_on(foe);
    let ill1 = s.illusion(pl, 0);
    s.unit(ill1).stop();
    s.advance(0.4.s());
    let m_rapier = s.checkpoint();
    s.unit(ill1).attack(foe).until_hit_on(foe);
    s.unit(ill1).stop();
    s.observe_damage_since(m_rapier, foe)
        .total()
        .assert_in(Interval::data(
            "L3 PL with Rapier illusion hit (live ~9 base-only vs dotaoss ~59)",
            6..=14,
        ));
}
