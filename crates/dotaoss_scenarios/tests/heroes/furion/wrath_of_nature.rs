//! Section D: R — Wrath of Nature (`furion_wrath_of_nature`).

use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer};

#[test]
fn wrath_of_nature_rank_sweep_mana_cd_ramping_bounces_l10l_l20r_and_scepter_root() {
    // Ranks 1..3 (Dota 7.42a build 7029):
    // Mana = 130 / 160 / 190, CD = 85s (-20s L20R TalentSlot::of::<5>() -> 65s), cast_point = 0.5s,
    // base Magical damage = 100 / 140 / 180 (+30 L10L TalentSlot::of::<0>() -> 210),
    // +10% compounding per bounce (`jump_delay = 0.15s`), Scepter root 1.5s..3.0s!
    for (rank, mana_cost, base_dmg) in [(1u8, 130, 100), (2, 160, 140), (3, 190, 180)] {
        let (mut s, [np, f1, f2]) = TestServer::arena([
            Seat::rad(HeroId::FURION)
                .level(18)
                .learn(Ab::WRATH_OF_NATURE, rank),
            Seat::dire(HeroId::PUDGE).east(450).item(ItemId::HEART),
            Seat::dire(HeroId::SVEN).east(850).item(ItemId::HEART),
        ])
        .passive()
        .build();
        s.hero(np).set_vitals(None, Some(400));
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(np).cast_on(Ab::WRATH_OF_NATURE, f1).until_cast();
        s.observe(np).pos.assert_eq(ARENA_WEST);
        s.observe(np).mana.assert_in(Interval::data(
            "400 - mana_cost + 0.5s regen",
            (400 - mana_cost)..=(400 - mana_cost + 4),
        ));
        s.observe(np)
            .ability(Ab::WRATH_OF_NATURE)
            .cooldown
            .assert_in(Interval::data("Wrath CD = 85s", 84.s()..=85.s()));

        // Wait 0.4s for bounce 1 (t=0) and bounce 2 (t=0.15s):
        s.advance(400.ms());
        let exp1 = (base_dmg * 73 + 50) / 100;
        let exp2 = (base_dmg * 110 * 73 + 5000) / 10000;
        s.observe_damage_since(m, f1)
            .by_ability(Ab::WRATH_OF_NATURE)
            .assert_in(Interval::data("Wrath bounce 1", (exp1 - 1)..=(exp1 + 1)));
        s.observe_damage_since(m, f2)
            .by_ability(Ab::WRATH_OF_NATURE)
            .assert_in(Interval::data(
                "Wrath bounce 2 (+10%)",
                (exp2 - 2)..=(exp2 + 2),
            ));
    }

    // L10L (+30 dmg -> 210), L20R (-20s CD -> 65s), Scepter root (1.5s on bounce 1 -> still rooted at 1.2s, free at 1.8s)!
    let (mut s2, [np2, f1, f2]) = TestServer::arena([
        Seat::rad(HeroId::FURION)
            .level(20)
            .learn(Ab::WRATH_OF_NATURE, 3)
            .talent(TalentSlot::of::<0>())
            .talent(TalentSlot::of::<5>())
            .scepter(),
        Seat::dire(HeroId::PUDGE).east(450).item(ItemId::HEART),
        Seat::dire(HeroId::SVEN).east(850).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s2.advance(100.ms());

    let m2 = s2.checkpoint();
    s2.hero(np2).cast_on(Ab::WRATH_OF_NATURE, f1).until_cast();
    s2.observe(np2)
        .ability(Ab::WRATH_OF_NATURE)
        .cooldown
        .assert_in(Interval::data(
            "L20R Wrath CD = 65s",
            Duration::from_secs(64)..=Duration::from_secs(65),
        ));
    s2.advance(400.ms());
    // 210 * 0.73 = 153.3 -> 153..154; 231 * 0.73 = 168.6 -> 168..169!
    s2.observe_damage_since(m2, f1)
        .by_ability(Ab::WRATH_OF_NATURE)
        .assert_in(Interval::data(
            "L10L R3 Wrath bounce 1 = 153..154",
            152..=155,
        ));
    s2.observe_damage_since(m2, f2)
        .by_ability(Ab::WRATH_OF_NATURE)
        .assert_in(Interval::data(
            "L10L R3 Wrath bounce 2 = 168..169",
            167..=170,
        ));
    s2.observe(f1).rooted.assert_true();
    s2.observe(f2).rooted.assert_true();
    s2.advance(800.ms()); // t=1.2s < 1.5s -> still rooted!
    s2.observe(f1).rooted.assert_true();
    s2.advance(600.ms()); // t=1.8s > 1.5s -> expired!
    s2.observe(f1).rooted.assert_false();
}

#[test]
fn wrath_of_nature_linkens_blocks_primary_lotus_reflects_counterspell_and_bkb() {
    // 1. Linken's Sphere blocks direct Wrath primary target (0 damage to Pudge; bounce to secondary
    //    is pinned by `wrath_of_nature_linkens_blocks_primary_but_still_bounces`);
    //    Lotus Orb reflects Wrath back onto Furion; BKB Sven takes BKB-mitigated dmg without root!
    let (mut s, [np, pudge, sven]) = TestServer::arena([
        Seat::rad(HeroId::FURION)
            .level(6)
            .learn(Ab::WRATH_OF_NATURE, 1)
            .scepter(),
        Seat::dire(HeroId::PUDGE)
            .east(350)
            .item(ItemId::HEART)
            .item(ItemId::LINKENS_SPHERE)
            .item("item_lotus_orb"),
        Seat::dire(HeroId::SVEN)
            .east(750)
            .item(ItemId::HEART)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let m_lk = s.checkpoint();
    s.hero(np).cast_on(Ab::WRATH_OF_NATURE, pudge).until_cast();
    s.advance(400.ms());
    s.observe_damage_since(m_lk, pudge)
        .by_ability(Ab::WRATH_OF_NATURE)
        .assert_eq(0);

    // Lotus reflects Wrath + BKB Sven takes BKB-mitigated Magical dmg without Scepter root!
    s.hero(np).refresh_hero(true, true);
    s.hero(pudge)
        .use_item_on("item_lotus_orb", pudge)
        .until_cast();
    s.hero(sven).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    let m_lot = s.checkpoint();
    s.hero(np).cast_on(Ab::WRATH_OF_NATURE, pudge).until_cast();
    s.advance(450.ms());
    s.observe_damage_since(m_lot, pudge)
        .by_ability(Ab::WRATH_OF_NATURE)
        .assert_in(Interval::data("R1 Wrath hits Linken's Pudge = 71", 70..=73));
    s.observe_damage_since(m_lot, np)
        .by_ability(Ab::WRATH_OF_NATURE)
        .assert_in(Interval::data(
            "Lotus reflected Wrath hits Furion = 71",
            69..=74,
        ));
    s.observe(sven).rooted.assert_false();
    s.observe_damage_since(m_lot, sven)
        .by_ability(Ab::WRATH_OF_NATURE)
        .assert_in(Interval::data("Wrath bounce 2 on BKB Sven = 32", 31..=34));

    // 2. Anti-Mage Counterspell blocks & reflects Wrath!
    let (mut s3, [np3, am3]) = TestServer::arena([
        Seat::rad(HeroId::FURION)
            .level(6)
            .learn(Ab::WRATH_OF_NATURE, 1),
        Seat::dire(HeroId::ANTIMAGE)
            .east(350)
            .level(6)
            .learn(Ab::COUNTERSPELL, 1),
    ])
    .passive()
    .build();
    s3.hero(am3).cast(Ab::COUNTERSPELL).until_cast();
    let m_cs = s3.checkpoint();
    s3.hero(np3).cast_on(Ab::WRATH_OF_NATURE, am3).until_cast();
    s3.advance(400.ms());
    s3.observe_damage_since(m_cs, am3)
        .by_ability(Ab::WRATH_OF_NATURE)
        .assert_eq(0);
    s3.observe_damage_since(m_cs, np3)
        .by_ability(Ab::WRATH_OF_NATURE)
        .assert_in(Interval::data(
            "Counterspell reflected R1 Wrath = 71",
            69..=74,
        ));
}

#[test]
#[ignore = "pv3 RED: Linken's Sphere blocks primary Wrath of Nature target (0 dmg) while bounces still hit secondary enemy in live Dota 7029 (act=81), dotaoss aborts the bounce chain (got 0)"]
fn wrath_of_nature_linkens_blocks_primary_but_still_bounces() {
    let (mut s, [np, pudge, sven]) = TestServer::arena([
        Seat::rad(HeroId::FURION)
            .level(6)
            .learn(Ab::WRATH_OF_NATURE, 1),
        Seat::dire(HeroId::PUDGE)
            .east(350)
            .item(ItemId::HEART)
            .item(ItemId::LINKENS_SPHERE),
        Seat::dire(HeroId::SVEN).east(750).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(np).cast_on(Ab::WRATH_OF_NATURE, pudge).until_cast();
    s.advance(450.ms());
    // In-test control: Linken's blocks primary target Pudge (0 damage) in both engines.
    s.observe_damage_since(m, pudge)
        .by_ability(Ab::WRATH_OF_NATURE)
        .assert_eq(0);
    // Live Dota 7029: bounce 2 (+10% -> 110 * 0.73 = 81) still hits Sven; dotaoss deals 0!
    s.observe_damage_since(m, sven)
        .by_ability(Ab::WRATH_OF_NATURE)
        .assert_in(Interval::data(
            "Wrath bounce 2 after Linken's block = floor(110 * 0.73) = 81 (live 81 in 2 runs)",
            81..=81,
        ));
}
