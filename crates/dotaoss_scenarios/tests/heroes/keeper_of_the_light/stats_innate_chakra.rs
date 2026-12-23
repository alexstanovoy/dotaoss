//! Base stats, level growth, Bright Speed innate, and Chakra Magic tests for Keeper of the Light.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset};

use super::fx;

#[test]
fn kotl_base_stats_level_growth_and_bright_speed_break() {
    // Base stats (build 7029): INT primary, STR 18 (+2.3), AGI 15 (+1.6), INT 24 (+3.3),
    // base armor 0, HP 200 (+20/STR), mana 75 (+12/INT), dmg 20..=27, MS 310.
    // Bright Speed innate: reports level 1 at spawn, grants +1 MS per 3 INT (at L1: 24/3 = +8 -> 318 MS;
    // +6 INT Robe of the Magi -> 30/3 = +10 -> 320 MS), disabled by pure Break (Nyx Vendetta -> 310 MS).
    let (mut s, [kotl, nyx]) = TestServer::arena([
        Seat::rad(HeroId::KEEPER_OF_THE_LIGHT)
            .level(1)
            .item(ItemId::HEART),
        Seat::dire(HeroId::NYX_ASSASSIN)
            .level(6)
            .skills(&[(Ab::VENDETTA, 1)])
            .east(120),
    ])
    .passive()
    .build();

    // L1: HP = 200 + 18*20 = 560 (+Heart 35*20=700 + 250 = 1510? Drop Heart? No, use clean L1 without Heart first!).
    // Wait: Nyx Vendetta R1 deals 300 Pure + ~50 attack = 350 < 560 HP, so KotL survives WITHOUT Heart!
    let _ = nyx;
    // Re-check stats on clean KotL (no Heart needed — see below).
    s.hero(kotl).drop_item(ItemId::HEART, arena_east(0));
    s.advance(100.ms());
    s.observe(kotl).max_hp.assert_eq(560);
    s.observe(kotl).max_mana.assert_eq(363);
    s.observe(kotl)
        .armor
        .assert_ratio(15, 6, "L1 armor 15/6 = 2.5");
    s.observe(kotl)
        .attack_damage
        .assert_in(Interval::data("L1 avg dmg 23.5 + 24 = 47.5", 47..=48));
    s.observe(kotl).move_speed.assert_eq(fx(318));
    s.observe(kotl).ability(Ab::BRIGHT_SPEED).level.assert_eq(1);

    // +6 INT (Robe of the Magi -> 30 INT -> 30/3 = +10 -> 320 MS).
    s.hero(kotl).item("item_robe");
    s.advance(100.ms());
    s.observe(kotl).move_speed.assert_eq(fx(320));

    // Pure Break (Nyx Vendetta R1 = 4s Break, 0 slow) drops Bright Speed bonus to 0 (320 -> 310), restores after Break!
    s.hero(nyx).cast(Ab::VENDETTA).until_cast();
    s.advance(150.ms());
    s.hero(nyx).attack(kotl).until_hit_on(kotl);
    s.hero(nyx).stop();
    s.observe(kotl).broken.assert_true();
    s.observe(kotl).move_speed.assert_eq(fx(310));
    s.advance(4.3.s());
    s.observe(kotl).broken.assert_false();
    s.observe(kotl).move_speed.assert_eq(fx(320));

    // Level growth (drop Robe first): L11 (STR 41 -> 1020 HP, AGI 31 -> 5.167 armor, INT 57 -> 759 mana),
    // L21 (STR 64 -> 1480 HP, AGI 47 -> 7.833 armor, INT 90 -> 1155 mana).
    s.hero(kotl).drop_item("item_robe", arena_east(0));
    s.advance(100.ms());
    s.hero(kotl).level(11);
    s.observe(kotl).max_hp.assert_eq(1020);
    s.observe(kotl).max_mana.assert_eq(759);
    s.observe(kotl).armor.assert_in(Interval::data(
        "L11 armor 31/6 = 5.167",
        Fixed::from_ratio(515, 100)..=Fixed::from_ratio(518, 100),
    ));
    s.hero(kotl).level(21);
    s.observe(kotl).max_hp.assert_eq(1480);
    s.observe(kotl).max_mana.assert_eq(1155);
    s.observe(kotl).armor.assert_in(Interval::data(
        "L21 armor 47/6 = 7.833",
        Fixed::from_ratio(781, 100)..=Fixed::from_ratio(785, 100),
    ));
}

#[test]
#[ignore = "pv3 RED: Bright Speed floors INT/3 instead of rounding up as in Dota 7029"]
fn kotl_bright_speed_non_divisible_int_and_spirit_form_rounding_matches_dota() {
    // Live Dota 7029 PASS: Bright Speed rounds up `ceil(INT / 3)` and Spirit Form amplifies it:
    //   - L1 bare (24 INT, control): 24/3 = +8 -> 318 MS (passes both engines).
    //   - L1 + Staff of Wizardry (+10 INT = 34 INT): ceil(34/3) = +12 -> 322 MS.
    //   - L1 + Mystic Staff (+25 INT = 49 INT): ceil(49/3) = +17 -> 327 MS.
    let (mut s, [kotl, _]) = TestServer::arena([
        Seat::rad(HeroId::KEEPER_OF_THE_LIGHT).level(1),
        Seat::dire(HeroId::SVEN).level(1).east(900),
    ])
    .passive()
    .build();

    // Control: 24 INT (divisible by 3) -> 318 MS in both engines.
    s.observe(kotl).move_speed.assert_eq(fx(318));

    s.hero(kotl).item("item_staff_of_wizardry");
    s.advance(100.ms());
    s.observe(kotl).move_speed.assert_eq(fx(322));

    s.hero(kotl)
        .drop_item("item_staff_of_wizardry", arena_east(0))
        .item("item_mystic_staff");
    s.advance(100.ms());
    s.observe(kotl).move_speed.assert_eq(fx(327));
}

/// The speed counts the fraction of his intelligence: 27.3 at level 2 give 10, not the 9 of 27.
#[test]
fn kotl_bright_speed_counts_the_fraction_of_intelligence() {
    let (mut s, [kotl, _]) = TestServer::arena([
        Seat::rad(HeroId::KEEPER_OF_THE_LIGHT).level(1),
        Seat::dire(HeroId::SVEN).level(1).east(900),
    ])
    .passive()
    .build();
    // Level, and 310 + ceil((24 + 3.3 * (level - 1)) / 3).
    for (level, speed) in [(2, 320), (6, 324), (10, 328), (11, 329), (12, 331)] {
        s.hero(kotl).level(level);
        s.advance(100.ms());
        s.observe(kotl).move_speed.assert_eq(fx(speed));
    }
}

#[test]
fn kotl_chakra_magic_rank_sweep_self_bonus_basic_only_and_bkb() {
    // Chakra Magic (E): 0 mana, CD 20/17/14/11, range 900, pierces ally BKB.
    // Ally restore: 105/170/235/300 mana, basic ability CDR: 2.5/3.5/4.5/5.5s (NOT ultimates or items!).
    // Sven R4 Storm Bolt base CD = 12s (minus ~0.7s cast/travel - CDR -> 8.8/7.8/6.8/5.8s).
    // Self-cast bonus (+30%): R4 restores 390 mana & cuts KotL's own basic CD (Illuminate) by 7.15s!
    let (mut s, [kotl, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::KEEPER_OF_THE_LIGHT)
            .level(18)
            .skills(&[(Ab::ILLUMINATE, 4)]),
        Seat::rad(HeroId::SVEN)
            .level(10)
            .offset(0, 200)
            .skills(&[(Ab::STORM_BOLT, 4), (Ab::GODS_STRENGTH, 1)])
            .item("item_soul_booster")
            .item("item_black_king_bar"),
        Seat::dire(HeroId::AXE)
            .level(1)
            .east(500)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    let ranks: [(u64, i32, u64); 4] = [
        (20, 105, 8800), // 12s - 2.5s - ~0.7s
        (17, 170, 7800), // 12s - 3.5s - ~0.7s
        (14, 235, 6800), // 12s - 4.5s - ~0.7s
        (11, 300, 5800), // 12s - 5.5s - ~0.7s
    ];
    for (cd_s, mana_gain, sb_cd_ms) in ranks {
        s.hero(kotl)
            .learn(Ab::CHAKRA_MAGIC, 1)
            .refresh_hero(true, true);
        s.hero(ally).refresh_hero(true, true);
        s.hero(ally)
            .cast_on(Ab::STORM_BOLT, foe)
            .until_cast()
            .cast(Ab::GODS_STRENGTH)
            .until_cast();
        s.set_mana(ally, 100);
        s.hero(kotl).cast_on(Ab::CHAKRA_MAGIC, ally).until_cast();
        s.observe(kotl)
            .ability(Ab::CHAKRA_MAGIC)
            .cooldown
            .assert_in(Interval::data(
                "Chakra Magic CD",
                (cd_s * 1000 - 250).ms()..=(cd_s * 1000 + 50).ms(),
            ));
        s.observe(ally).mana.assert_in(Interval::data(
            "Ally Chakra mana restore",
            (100 + mana_gain)..=(106 + mana_gain),
        ));
        s.observe(ally)
            .ability(Ab::STORM_BOLT)
            .cooldown
            .assert_in(Interval::data(
                "Ally Storm Bolt CDR (12s - CDR - ~0.7s)",
                (sb_cd_ms - 550).ms()..=(sb_cd_ms + 350).ms(),
            ));
        // Ultimate (God's Strength 110s CD) MUST NOT be reduced by Chakra Magic!
        s.observe(ally)
            .ability(Ab::GODS_STRENGTH)
            .cooldown
            .assert_in(Interval::data(
                "Ultimate CD untouched (~109.5s)",
                108500.ms()..=110050.ms(),
            ));
    }

    // R4 pierces ally BKB and does NOT reduce BKB's item cooldown (95s).
    s.hero(kotl).refresh_hero(true, true);
    s.hero(ally)
        .refresh_hero(true, true)
        .use_item("item_black_king_bar")
        .until_cast();
    s.set_mana(ally, 100);
    s.hero(kotl).cast_on(Ab::CHAKRA_MAGIC, ally).until_cast();
    s.observe(ally).mana.assert_in(Interval::data(
        "R4 Chakra pierces ally BKB (100 -> ~400)",
        398..=406,
    ));
    s.observe(ally)
        .item("item_black_king_bar")
        .cooldown
        .assert_in(Interval::data(
            "Item CD untouched (~94.5s)",
            93500.ms()..=95050.ms(),
        ));

    // Self-cast R4 (+30% bonus): restores 390 mana AND cuts KotL's own Illuminate (13s CD) by 7.15s -> ~5.25s!
    s.hero(kotl).refresh_hero(true, true);
    s.hero(kotl)
        .cast_on(Ab::ILLUMINATE, arena_east(500))
        .until_cast();
    s.advance(200.ms());
    s.hero(kotl).cast(Ab::ILLUMINATE_END);
    s.advance(100.ms());
    s.set_mana(kotl, 200);
    s.hero(kotl).cast_on(Ab::CHAKRA_MAGIC, kotl).until_cast();
    s.observe(kotl).mana.assert_in(Interval::data(
        "Self R4 Chakra +30%: 200 + 390 = ~590",
        588..=598,
    ));
    s.observe(kotl)
        .ability(Ab::ILLUMINATE)
        .cooldown
        .assert_in(Interval::data(
            "Self R4 Chakra +30% CDR: ~12.4s - 7.15s = ~5.25s",
            4700.ms()..=5800.ms(),
        ));
    s.observe(kotl)
        .ability(Ab::CHAKRA_MAGIC)
        .cooldown
        .assert_in(Interval::data(
            "Chakra self-CD untouched (11s)",
            10750.ms()..=11050.ms(),
        ));
}

#[test]
fn kotl_chakra_magic_l25r_strong_dispel_removes_stun_and_control_does_not() {
    // Control without L25R (`TalentSlot::of::<7>()`): Chakra Magic does NOT remove Sven Storm Bolt stun from ally.
    // With L25R (`TalentSlot::of::<7>()`): Chakra Magic Strong-dispels the stun immediately!
    // Ally stands at east(400) while KotL stands at ARENA_WEST (> 255u Storm Bolt AoE so KotL is not stunned).
    let (mut s, [kotl, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::KEEPER_OF_THE_LIGHT)
            .level(25)
            .skills(&[(Ab::CHAKRA_MAGIC, 4)]),
        Seat::rad(HeroId::SVEN)
            .level(1)
            .east(400)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .level(10)
            .at(arena_offset(700, 0))
            .skills(&[(Ab::STORM_BOLT, 4)]),
    ])
    .passive()
    .build();

    // Without L25R: Storm Bolt (1.7s stun) stays active after Chakra Magic.
    s.hero(foe)
        .cast_on(Ab::STORM_BOLT, ally)
        .until_effect(ally, Ef::STUNNED);
    s.hero(kotl).cast_on(Ab::CHAKRA_MAGIC, ally).until_cast();
    s.observe(ally).stunned.assert_true();

    // Wait stun off, learn L25R, stun ally again -> Chakra Magic Strong-dispels stun immediately!
    s.wait_status_end(ally, dotaoss_proto::StatusFlags::STUNNED);
    s.hero(kotl)
        .talent(TalentSlot::of::<7>())
        .refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.hero(foe)
        .cast_on(Ab::STORM_BOLT, ally)
        .until_effect(ally, Ef::STUNNED);
    s.hero(kotl).cast_on(Ab::CHAKRA_MAGIC, ally).until_cast();
    s.observe(ally).stunned.assert_false();
}
