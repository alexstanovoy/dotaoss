//! Section D: R — Wrath of Nature (`furion_wrath_of_nature`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId, TalentSlot, Team};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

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

#[test]
fn wrath_of_nature_late_bounce_damage_scales_without_integer_truncation() {
    // R1 Wrath of Nature (100 base Magical, +10% compounding per bounce up to 16 jumps):
    // on 0% MR melee creeps (550 HP each), bounce #1 = 100, #2 = 110, #16 = 418 (100 * 1.1^15),
    // and #17 = 460 (100 * 1.1^16).
    let (mut s, [np, _pudge]) = TestServer::arena([
        Seat::rad(HeroId::FURION)
            .offset(0, -200)
            .level(6)
            .learn(Ab::WRATH_OF_NATURE, 1),
        Seat::dire(HeroId::PUDGE).east(2600).item(ItemId::HEART),
    ])
    .passive()
    .build();
    let mut creeps = Vec::with_capacity(17);
    for i in 0..17i32 {
        let c = s.spawn_demo_melee_creep(np, Team::Dire, offset(ARENA_WEST, -100 + i * 100, 0));
        s.unit(c).hold();
        creeps.push(c);
    }
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(np)
        .cast_on(Ab::WRATH_OF_NATURE, creeps[0])
        .until_cast();
    s.advance(3.2.s());

    // Control: bounce #1 = 100 and bounce #2 = 110 match in both engines.
    s.observe_damage_since(m, creeps[0])
        .by_ability(Ab::WRATH_OF_NATURE)
        .assert_in(Interval::data(
            "Control: R1 Wrath bounce #1 = 100",
            100..=100,
        ));
    s.observe_damage_since(m, creeps[1])
        .by_ability(Ab::WRATH_OF_NATURE)
        .assert_in(Interval::data(
            "Control: R1 Wrath bounce #2 = 110",
            110..=110,
        ));
    // Bounce #17 (16th jump): 100 * 1.1^16 = 459.5 -> 460 on live Dota 7029 (dotaoss truncates to 409).
    s.observe_damage_since(m, creeps[16])
        .by_ability(Ab::WRATH_OF_NATURE)
        .assert_in(Interval::data(
            "R1 Wrath bounce #17 (16 jumps, 100 * 1.1^16 = 460)",
            458..=461,
        ));
}

#[test]
fn wrath_of_nature_dropping_scepter_mid_chain_stops_later_roots() {
    // Wrath of Nature checks Aghanim's Scepter dynamically on each bounce: dropping Scepter right
    // after bounce #1 roots the first target but does NOT root later targets in the same chain.
    let (mut s, [np, f1, f2, f3, f4]) = TestServer::arena([
        Seat::rad(HeroId::FURION)
            .level(10)
            .learn(Ab::WRATH_OF_NATURE, 1)
            .item("item_ultimate_scepter"),
        Seat::dire(HeroId::PUDGE).east(350).item(ItemId::HEART),
        Seat::dire(HeroId::SVEN).east(650).item(ItemId::HEART),
        Seat::dire(HeroId::AXE).east(950).item(ItemId::HEART),
        Seat::dire(HeroId::LION).east(1250).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    // L10 Furion bare STR = 42.4 -> 1040 HP; + Scepter (+175 flat + 10 STR) = 1415 HP.
    s.observe(np).max_hp.assert_eq(1415);

    // Control: keeping Scepter roots both f1 and f4 (bounce #4 at +0.45s).
    s.hero(np).cast_on(Ab::WRATH_OF_NATURE, f1).until_cast();
    s.advance(650.ms());
    s.observe(f1).rooted.assert_true();
    s.observe(f4).rooted.assert_true();
    s.advance(3.0.s());
    s.observe(f4).rooted.assert_false();
    let _ = (f2, f3);

    // Refresh, cast Wrath on f1, and immediately backpack Scepter before bounce #4 arrives.
    s.hero(np).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(np).cast_on(Ab::WRATH_OF_NATURE, f1).until_cast();
    s.hero(np).backpack("item_ultimate_scepter", 0);
    s.advance(650.ms());
    // Confirm Scepter left active inventory (1415 -> 1040 max HP).
    s.observe(np).max_hp.assert_eq(1040);
    s.observe(f1).rooted.assert_true();
    s.observe(f4).rooted.assert_false();
}

#[test]
#[ignore = "pv3 RED: Linken's Sphere does not block a Wrath of Nature cast at the ground"]
fn wrath_of_nature_at_the_ground_is_blocked_by_linkens_sphere() {
    let (mut s, [furion, blocker, second]) = TestServer::arena([
        Seat::rad(HeroId::FURION)
            .level(25)
            .learn(Ab::WRATH_OF_NATURE, 3),
        Seat::dire(HeroId::SVEN)
            .east(300)
            .level(20)
            .item("item_sphere"),
        Seat::dire(HeroId::PUDGE).east(600).level(20),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(200.ms());
    s.hero(furion)
        .cast_on(Ab::WRATH_OF_NATURE, arena_east(300))
        .until_cast();
    s.advance(1.5.s());
    s.observe_damage(second).assert_gt(0);
    s.observe_damage(blocker).assert_eq(0);
}
