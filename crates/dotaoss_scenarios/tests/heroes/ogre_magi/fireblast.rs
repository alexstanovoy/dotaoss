//! Fireblast (Q) and Unrefined Fireblast (Scepter D) tests for Ogre Magi: ranks 1..=4 damage/
//! mana/CD/stun, L20L +125 damage, Scepter -1s CD, Kaya spell amp, BKB reduced damage + no stun,
//! Linken's, Lotus, strong dispel, Unrefined Fireblast 35% current mana (including low mana & 0 mana),
//! STR scaling damage, and negative orders (ally, no mana, silenced).

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

#[test]
fn fireblast_ranks_1_to_4_mana_cd_stun_l20l_scepter_kaya_bkb_linkens_lotus_and_dispel() {
    let (mut s, [ogre, foe]) = TestServer::arena([
        Seat::rad(HeroId::OGRE_MAGI).level(20).passive(),
        Seat::dire(HeroId::PUDGE)
            .east(350)
            .level(15)
            .item(ItemId::HEART)
            .item("item_black_king_bar")
            .passive(),
    ])
    .build();

    // L20 Ogre STR = 26 + 19*4 = 102 -> max_mana = 120 + 102*6 = 732.
    // L15 Pudge MR = 30.0% -> 0.70 mult: R1 100->70, R2 150->105, R3 200->140, R4 250->175.
    for (mana, cd_secs, dmg) in [
        (85, 14u64, 70),
        (95, 12, 105),
        (105, 10, 140),
        (115, 8, 175),
    ] {
        s.hero(ogre)
            .learn(Ab::FIREBLAST, 1)
            .refresh_hero(true, true);
        let m = s.checkpoint();
        s.hero(ogre).cast_on(Ab::FIREBLAST, foe).until_hit_on(foe);
        s.observe(ogre).mana.assert_in(Interval::data(
            "732 max_mana - Fireblast mana (+ up to 0.3s regen)",
            (732 - mana)..=(732 - mana + 2),
        ));
        s.observe(ogre)
            .ability(Ab::FIREBLAST)
            .cooldown
            .assert_in(Interval::data(
                "Fireblast rank CD",
                (cd_secs * 1000 - 300).ms()..=(cd_secs * 1000).ms(),
            ));
        s.observe_damage_since(m, foe)
            .by_ability(Ab::FIREBLAST)
            .assert_in(Interval::data(
                "Fireblast rank dmg vs L15 Pudge (30% MR)",
                (dmg - 1)..=(dmg + 1),
            ));
        s.observe(foe).stunned.assert_true();
        s.advance(950.ms());
        s.observe(foe).stunned.assert_true();
        s.advance(400.ms());
        s.observe(foe).stunned.assert_false();
    }

    // L20L (+125 dmg -> 375 * 0.70 = 262.5 -> 263) + Scepter (-1s CD: 8s -> 7s) + Kaya (+6% -> 278)!
    s.hero(ogre)
        .talent(TalentSlot::of::<4>())
        .scepter()
        .item("item_kaya")
        .refresh_hero(true, true);
    let m_tal = s.checkpoint();
    s.hero(ogre).cast_on(Ab::FIREBLAST, foe).until_hit_on(foe);
    s.observe(ogre)
        .ability(Ab::FIREBLAST)
        .cooldown
        .assert_in(Interval::data(
            "Scepter Refined Fireblast R4 CD = 7s",
            6.6.s()..=7.0.s(),
        ));
    s.observe_damage_since(m_tal, foe)
        .by_ability(Ab::FIREBLAST)
        .assert_in(Interval::data(
            "R4 + L20L + Kaya Fireblast (375 * 1.06 * 0.70 = 278)",
            276..=280,
        ));
    // Strong dispel removes Fireblast stun early.
    s.observe(foe).stunned.assert_true();
    s.dispel(foe, true, false);
    s.observe(foe).stunned.assert_false();

    // BKB: takes 40% reduced Magical damage (278 * 0.40 = 111), NOT stunned.
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.observe(foe).debuff_immune.assert_true();
    s.hero(ogre).refresh_hero(true, true);
    let m_bkb = s.checkpoint();
    s.hero(ogre).cast_on(Ab::FIREBLAST, foe).until_hit_on(foe);
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::FIREBLAST)
        .assert_in(Interval::data(
            "Fireblast vs BKB L15 Pudge (111)",
            109..=114,
        ));
    s.observe(foe).stunned.assert_false();
    s.advance(6.2.s());

    // Linken's absorbs Fireblast at cast; Lotus reflects back onto Ogre!
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.hero(ogre).refresh_hero(true, true);
    let m_lnk = s.checkpoint();
    s.hero(ogre).cast_on(Ab::FIREBLAST, foe).until_cast();
    s.advance(200.ms());
    s.observe_damage_since(m_lnk, foe)
        .by_ability(Ab::FIREBLAST)
        .assert_eq(0);
    s.observe(foe).stunned.assert_false();
    s.hero(foe)
        .drop_item(ItemId::LINKENS_SPHERE, arena_east(350));
    s.advance(200.ms());

    s.hero(foe).item("item_lotus_orb");
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    s.hero(ogre).refresh_hero(true, true);
    let m_lotus = s.checkpoint();
    s.hero(ogre).cast_on(Ab::FIREBLAST, foe).until_hit_on(foe);
    s.advance(150.ms());
    s.observe(ogre).stunned.assert_true();
    // Reflected R4 Fireblast on 0-INT Ogre (25% MR): 250 * 0.75 = 188 (no enemy L20L talent).
    s.observe_damage_since(m_lotus, ogre)
        .by_ability(Ab::FIREBLAST)
        .assert_in(Interval::data(
            "Reflected Fireblast damages Ogre",
            180..=290,
        ));
}

#[test]
fn unrefined_fireblast_scepter_str_damage_35pct_mana_low_mana_and_kaya() {
    let (mut s, [ogre, foe]) = TestServer::arena([
        Seat::rad(HeroId::OGRE_MAGI)
            .level(15)
            .scepter()
            .item("item_kaya")
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(350)
            .level(15)
            .item(ItemId::HEART)
            .passive(),
    ])
    .build();

    // L15 Ogre STR = 26 + 14*4 = 82 -> max_mana = 120 + 82*6 = 612.
    // Unrefined Fireblast dmg = 150 + 1.5*82 = 273; with Kaya (+6%) vs 30% MR = 273 * 1.06 * 0.70 = 203!
    // Mana cost = 35% of current mana (612 * 35% = 214 -> ~398 left).
    let m1 = s.checkpoint();
    s.hero(ogre)
        .cast_on(Ab::UNREFINED_FIREBLAST, foe)
        .until_hit_on(foe);
    s.observe(ogre).mana.assert_in(Interval::data(
        "612 - 35% (214) = 398 mana (+ up to 0.3s regen)",
        396..=402,
    ));
    s.observe(ogre)
        .ability(Ab::UNREFINED_FIREBLAST)
        .cooldown
        .assert_in(Interval::data(
            "Unrefined Fireblast 7s CD",
            6.6.s()..=7.0.s(),
        ));
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::UNREFINED_FIREBLAST)
        .assert_in(Interval::data(
            "Unrefined Fireblast (150 + 1.5*82) * 1.06 * 0.70 = 203",
            200..=206,
        ));
    s.observe(foe).stunned.assert_true();
    s.advance(1.4.s());

    // Low mana (< 400 KV AbilityManaCost): set mana to 100 -> still casts and spends 35 mana (~65 left)!
    s.hero(ogre).refresh_hero(true, true);
    s.hero(ogre).set_vitals(None, Some(100));
    let m2 = s.checkpoint();
    s.hero(ogre)
        .cast_on(Ab::UNREFINED_FIREBLAST, foe)
        .until_hit_on(foe);
    s.observe(ogre).mana.assert_in(Interval::data(
        "100 - 35% = 65 mana (+ up to 0.5s regen)",
        64..=70,
    ));
    s.observe_damage_since(m2, foe)
        .by_ability(Ab::UNREFINED_FIREBLAST)
        .assert_in(Interval::data(
            "Low-mana Unrefined Fireblast deals 203",
            200..=206,
        ));

    // At 0 mana: 35% of 0 = 0 mana cost — Ogre can STILL cast Unrefined Fireblast!
    s.advance(1.4.s());
    s.hero(ogre).refresh_hero(true, true);
    s.hero(ogre).set_vitals(None, Some(0));
    let m3 = s.checkpoint();
    s.hero(ogre)
        .cast_on(Ab::UNREFINED_FIREBLAST, foe)
        .until_hit_on(foe);
    s.observe_damage_since(m3, foe)
        .by_ability(Ab::UNREFINED_FIREBLAST)
        .assert_in(Interval::data(
            "0-mana Unrefined Fireblast still casts and deals 203",
            200..=206,
        ));
}

#[test]
fn fireblast_negative_orders_ally_and_no_mana() {
    let (mut s, [ogre, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::OGRE_MAGI)
            .level(7)
            .learn(Ab::FIREBLAST, 4)
            .passive(),
        Seat::rad(HeroId::SVEN).east(200).passive(),
        Seat::dire(HeroId::PUDGE).east(350).passive(),
    ])
    .build();

    s.hero(ogre)
        .try_cast_on(Ab::FIREBLAST, ally)
        .expect_any_rejected();
    s.hero(ogre).set_vitals(None, Some(50));
    s.hero(ogre)
        .try_cast_on(Ab::FIREBLAST, foe)
        .expect_any_rejected();
}

#[test]
fn fireblast_silenced_cast_rejected() {
    let (mut s, [ogre, foe]) = TestServer::arena([
        Seat::rad(HeroId::OGRE_MAGI)
            .level(7)
            .learn(Ab::FIREBLAST, 4)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(350)
            .item("item_orchid")
            .passive(),
    ])
    .build();

    // Control: unsilenced, the same order is taken in both engines.
    s.hero(ogre).cast_on(Ab::FIREBLAST, foe).until_cast();
    s.dispel(foe, true, true);
    s.hero(ogre).refresh_hero(true, true);
    s.observe(ogre)
        .ability(Ab::FIREBLAST)
        .cooldown
        .assert_eq(0.s());
    s.hero(foe).use_item_on("item_orchid", ogre).until_cast();
    s.observe(ogre).silenced.assert_true();
    s.hero(ogre)
        .try_cast_on(Ab::FIREBLAST, foe)
        .expect_any_rejected();
}

/// A cast is called off at the moment its target cannot be aimed at, though it can be again before
/// the cast point is over: Manta Style's split dodges a Fireblast in the wind-up.
#[test]
#[ignore = "pv3 RED: Manta Style in the wind-up calls Fireblast off (live 0 damage and no mana spent, dotaoss 171)"]
fn manta_style_calls_off_a_fireblast_in_its_wind_up() {
    let (mut s, [ogre, foe]) = TestServer::arena([
        Seat::rad(HeroId::OGRE_MAGI)
            .level(20)
            .learn(Ab::FIREBLAST, 4)
            .passive(),
        Seat::dire(HeroId::SVEN)
            .east(300)
            .level(20)
            .item(ItemId::MANTA)
            .passive(),
    ])
    .build();
    let mark = s.checkpoint();
    s.hero(ogre).cast_on(Ab::FIREBLAST, foe);
    s.advance(200.ms());
    s.hero(foe).use_item(ItemId::MANTA);
    s.advance(600.ms());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::FIREBLAST)
        .assert_eq(0);
}
