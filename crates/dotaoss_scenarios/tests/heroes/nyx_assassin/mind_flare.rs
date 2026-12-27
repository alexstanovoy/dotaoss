//! Section C: W — Mind Flare (`nyx_assassin_jolt`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer};

#[test]
fn mind_flare_rank_sweep_mana_cd_max_mana_damage_mana_burn_and_zero_mana_target() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 100 / 105 / 110 / 115, CD = 11 / 9.5 / 8 / 6.5s,
    // max_mana_as_damage_pct = 20 / 25 / 30 / 35%, mana_burn_pct = 12.5 / 15 / 17.5 / 20%.
    // Target: L10 Lina -> INT = 30 + 9*3.8 = 64.2 -> 64 -> max_mana = 75 + 64*12 = 843!
    // L10 Lina MR = 25% + 0.1%*64 = 29.8% (approx keep 0.70).
    for (rank, mana_cost, cd_ms, dmg_pct, burn_bp) in [
        (1u8, 100, 11_000u64, 20, 1250),
        (2, 105, 9_500, 25, 1500),
        (3, 110, 8_000, 30, 1750),
        (4, 115, 6_500, 35, 2000),
    ] {
        let (mut s, [nyx, lina]) = TestServer::arena([
            Seat::rad(HeroId::NYX_ASSASSIN)
                .level(7)
                .learn(Ab::MIND_FLARE, rank),
            Seat::dire(HeroId::LINA)
                .east(450)
                .level(10)
                .item(ItemId::HEART),
        ])
        .passive()
        .build();
        s.hero(nyx).set_vitals(None, Some(250));
        s.hero(lina).set_vitals(None, Some(500));
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(nyx).cast_on(Ab::MIND_FLARE, lina).until_cast();
        s.observe(nyx).mana.assert_in(Interval::data(
            "Mind Flare rank mana cost",
            (250 - mana_cost - 2)..=(250 - mana_cost + 3),
        ));
        s.observe(nyx)
            .ability(Ab::MIND_FLARE)
            .cooldown
            .assert_in(Interval::data(
                "Mind Flare rank CD right after cast",
                Duration::from_millis(cd_ms - 500)..=Duration::from_millis(cd_ms + 100),
            ));
        s.advance(100.ms());
        // Raw dmg = 843 * dmg_pct / 100; keep ~0.69..0.71 -> exact damage!
        let raw = 843 * dmg_pct / 100;
        let lo = raw * 67 / 100;
        let hi = raw * 72 / 100;
        s.observe_damage_since(m, lina)
            .by_ability(Ab::MIND_FLARE)
            .assert_in(Interval::data(
                "Mind Flare % max-mana Magical damage on L10 Lina",
                lo..=hi,
            ));
        // Mana burned = 843 * burn_bp / 10_000 from 500 starting mana!
        let burned = 843 * burn_bp / 10_000;
        let exp_mp = 500 - burned;
        s.observe(lina).mana.assert_in(Interval::data(
            "Mind Flare burns % of max mana on L10 Lina",
            (exp_mp - 8)..=(exp_mp + 8),
        ));
    }

    // Target with 0 current mana STILL takes full 35% max-mana damage!
    let (mut s2, [nyx2, lina2]) = TestServer::arena([
        Seat::rad(HeroId::NYX_ASSASSIN)
            .level(15)
            .learn(Ab::MIND_FLARE, 4),
        Seat::dire(HeroId::LINA)
            .east(450)
            .level(10)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s2.hero(lina2).set_vitals(None, Some(0));
    s2.advance(100.ms());
    let m0 = s2.checkpoint();
    s2.hero(nyx2).cast_on(Ab::MIND_FLARE, lina2).until_cast();
    s2.advance(100.ms());
    s2.observe_damage_since(m0, lina2)
        .by_ability(Ab::MIND_FLARE)
        .assert_in(Interval::data(
            "Mind Flare deals full % max-mana damage even at 0 current mana (~205)",
            195..=218,
        ));
}

#[test]
fn mind_flare_l15l_cd_linkens_lotus_and_bkb() {
    // L15L TalentSlot::of::<2>() (-2s CD -> 4.5s at R4), Linken's Sphere blocks, Lotus Orb reflects, BKB reduces dmg!
    let (mut s, [nyx, lina]) = TestServer::arena([
        Seat::rad(HeroId::NYX_ASSASSIN)
            .level(15)
            .learn(Ab::MIND_FLARE, 4)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LINA)
            .east(450)
            .level(10)
            .item(ItemId::LINKENS_SPHERE)
            .item(ItemId::LOTUS_ORB)
            .item("item_black_king_bar")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(nyx).talent(TalentSlot::of::<2>());
    s.advance(100.ms());

    // 1. Linken's Sphere blocks Mind Flare (0 damage, pops Linken's CD, Nyx gets 4.5s L15L CD)!
    let m_lk = s.checkpoint();
    s.hero(nyx).cast_on(Ab::MIND_FLARE, lina).until_cast();
    s.observe(nyx)
        .ability(Ab::MIND_FLARE)
        .cooldown
        .assert_in(Interval::data(
            "L15L Mind Flare CD = 4.5s",
            4.1.s()..=4.6.s(),
        ));
    s.advance(100.ms());
    s.observe_damage_since(m_lk, lina)
        .by_ability(Ab::MIND_FLARE)
        .assert_eq(0);

    // 2. Lotus Orb reflects Mind Flare onto Nyx (Linken's is on CD -> both Lina and Nyx take Mind Flare damage)!
    s.hero(nyx).refresh_hero(true, true);
    s.hero(lina)
        .use_item_on(ItemId::LOTUS_ORB, lina)
        .until_cast();
    s.advance(100.ms());
    let m_lot = s.checkpoint();
    s.hero(nyx).cast_on(Ab::MIND_FLARE, lina).until_cast();
    s.advance(200.ms());
    // Lina takes Mind Flare (max mana ~843 + Lotus 250 + Linken's 168 = ~1260 * 35% * 0.70 = ~308)!
    s.observe_damage_since(m_lot, lina)
        .by_ability(Ab::MIND_FLARE)
        .assert_in(Interval::data(
            "Mind Flare hits Lotus-buffed Lina",
            240..=380,
        ));
    // Nyx takes reflected Mind Flare (L15 Nyx max_mana ~760 * 35% * 0.70 = ~185)!
    s.observe_damage_since(m_lot, nyx)
        .by_ability(Ab::MIND_FLARE)
        .assert_in(Interval::data(
            "Lotus Orb reflects Mind Flare back onto Nyx",
            130..=240,
        ));

    // 3. BKB blocks/reduces Mind Flare (wait for Lotus to end, activate BKB -> cannot target BKB or 0 dmg)!
    s.advance(6.5.s());
    s.hero(nyx).refresh_hero(true, true);
    s.hero(lina).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    let m_bkb = s.checkpoint();
    s.hero(nyx)
        .try_cast_on(Ab::MIND_FLARE, lina)
        .allow_rejected();
    s.advance(0.6.s());
    // Check whether BKB rejects or deals 60%-reduced dmg (wait: in Dota 7.42a BKB allows targeting non-piercing spells for 60%-reduced dmg! Check!)
    s.observe_damage_since(m_bkb, lina)
        .by_ability(Ab::MIND_FLARE)
        .assert_in(Interval::data(
            "Mind Flare on BKB Lina deals 60%-reduced Magical dmg (~120)",
            90..=165,
        ));
}

/// Mind Flare refuses a lane creep with no mana pool (Dota 7.42a build 6997).
#[test]
fn dotaoss_bug_mind_flare_refuses_a_creep_without_a_mana_pool() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [nyx, _]) = TestServer::arena([
        Seat::rad(HeroId::NYX_ASSASSIN)
            .level(7)
            .learn(Ab::MIND_FLARE, 4)
            .passive(),
        Seat::dire(HeroId::SVEN).east(600).passive(),
    ])
    .build();
    let creep = s.spawn_demo_melee_creep(nyx, dotaoss_proto::Team::Dire, arena_east(145));
    // Dota lets an order target a unit a cheat spawned only from the next tick on.
    s.advance(33.ms());
    s.hero(nyx)
        .try_cast_on(Ab::MIND_FLARE, creep)
        .allow_rejected();
    s.advance(650.ms());
    s.observe(nyx)
        .ability(Ab::MIND_FLARE)
        .cooldown
        .assert_eq(0.ms());
}
