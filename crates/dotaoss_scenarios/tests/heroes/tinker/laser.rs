//! Section B: Q — Laser (`tinker_laser`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer};

use super::tinker_passive_vs;

#[test]
fn laser_rank_sweep_mana_cd_pure_damage_and_100pct_blind_duration() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 95 / 105 / 115 / 125, CD = 19 / 18 / 17 / 16s,
    // laser_damage = 75 / 150 / 225 / 300 Pure, blind duration = 3.0 / 3.5 / 4.0 / 4.5s (100% miss!).
    for (rank, mana_cost, cd_s, pure_dmg, blind_ms) in [
        (1u8, 95, 19u64, 75, 3000u64),
        (2, 105, 18, 150, 3500),
        (3, 115, 17, 225, 4000),
        (4, 125, 16, 300, 4500),
    ] {
        let (mut s, [tinker, sven]) = tinker_passive_vs(7, &[(Ab::LASER, rank)], HeroId::SVEN, 140);
        s.hero(tinker).set_vitals(None, Some(250));
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(tinker).cast_on(Ab::LASER, sven).until_cast();
        s.observe(tinker).mana.assert_in(Interval::data(
            "Laser rank mana cost",
            (250 - mana_cost - 2)..=(250 - mana_cost + 3),
        ));
        s.observe(tinker)
            .ability(Ab::LASER)
            .cooldown
            .assert_in(Interval::data(
                "Laser rank CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));
        s.advance(100.ms());
        s.observe_damage_since(m, sven)
            .by_ability(Ab::LASER)
            .assert_eq(pure_dmg);
        s.observe(sven)
            .has_effect(Ef::TINKER_LASER_BLIND)
            .assert_true();

        // 100% blind causes Sven's melee attacks to deal 0 damage!
        let m_miss = s.checkpoint();
        s.hero(sven).attack(tinker);
        s.advance(1.2.s());
        s.hero(sven).hold();
        s.observe_damage_since(m_miss, tinker)
            .by_attack()
            .assert_eq(0);

        // Blind still active 0.3s before end, cleared 0.35s after!
        s.advance(Duration::from_millis(blind_ms - 1600));
        s.observe(sven)
            .has_effect(Ef::TINKER_LASER_BLIND)
            .assert_true();
        s.advance(650.ms());
        s.observe(sven)
            .has_effect(Ef::TINKER_LASER_BLIND)
            .assert_false();
    }
}

#[test]
fn laser_talents_l15l_l25r_splash_scepter_shrink_ray_dispel_linkens_lotus_and_bkb() {
    // 1. L15L TalentSlot::of::<2>() (+50 Pure -> 350) + Kaya (+6% -> 371 Pure) + L25R TalentSlot::of::<7>() (300u AoE splash)
    //    + Scepter Shrink Ray (-9% max HP per hit, stacks to -18%, cleared by Basic dispel)
    //    + BKB blocks Shrink Ray & blind!
    let (mut s, [tinker, pudge, splash_sven]) = TestServer::arena([
        Seat::rad(HeroId::TINKER)
            .level(25)
            .learn(Ab::LASER, 4)
            .scepter()
            .item("item_kaya")
            .item(ItemId::LINKENS_SPHERE),
        Seat::dire(HeroId::PUDGE)
            .east(300)
            .level(18)
            .item("item_black_king_bar")
            .item(ItemId::LOTUS_ORB),
        Seat::dire(HeroId::SVEN)
            .east(550) // 250u from Pudge -> inside L25R 300u splash radius!
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(tinker)
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<7>());
    s.advance(100.ms());
    // L18 Pudge STR = 25 + 17*3.0 = 76 -> max_hp = 200 + 76*20? Let's observe baseline max_hp via -9% / -18% ratio!
    // L18 Pudge max_hp = 1720 (or 1720 + BKB 200 = 1920): 1920 * 0.91 = 1747, 1920 * 0.82 = 1574!
    let m1 = s.checkpoint();
    s.hero(tinker).cast_on(Ab::LASER, pudge).until_cast();
    s.advance(100.ms());
    // 350 * 1.06 = 371 Pure on BOTH Pudge and splash_sven!
    s.observe_damage_since(m1, pudge)
        .by_ability(Ab::LASER)
        .assert_in(Interval::data(
            "L15L+Kaya Laser deals 371 Pure on primary",
            369..=373,
        ));
    s.observe_damage_since(m1, splash_sven)
        .by_ability(Ab::LASER)
        .assert_in(Interval::data(
            "L25R 300u splash deals 371 Pure on nearby Sven",
            369..=373,
        ));
    s.observe(pudge).max_hp.assert_in(Interval::data(
        "1st Shrink Ray cuts L18+BKB Pudge max HP by 9% (~1747)",
        1720..=1780,
    ));

    // 2nd Scepter Laser stacks Shrink Ray to -18% max HP (~1574); Basic dispel restores full max HP (~1920)!
    s.hero(tinker)
        .refresh_hero(true, true)
        .cast_on(Ab::LASER, pudge)
        .until_cast();
    s.advance(100.ms());
    s.observe(pudge).max_hp.assert_in(Interval::data(
        "2nd Shrink Ray stacks to -18% max HP (~1574)",
        1545..=1610,
    ));
    s.hero(pudge).dispel(false, false);
    s.advance(100.ms());
    s.observe(pudge).max_hp.assert_in(Interval::data(
        "Basic dispel restores full max HP (~1920)",
        1900..=1950,
    ));

    // Lotus Orb reflection is absorbed by Tinker's Linken's Sphere (0 dmg on Tinker, Linken's popped)!
    s.hero(tinker).refresh_hero(true, true);
    s.hero(pudge)
        .use_item_on(ItemId::LOTUS_ORB, pudge)
        .until_cast();
    s.advance(100.ms());
    let m_lot = s.checkpoint();
    s.hero(tinker).cast_on(Ab::LASER, pudge).until_cast();
    s.advance(200.ms());
    s.observe_damage_since(m_lot, tinker).assert_eq(0);
    s.observe(tinker)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "Tinker Linken's absorbs Lotus-reflected Laser",
            4.s()..=14.s(),
        ));

    // BKB prevents Shrink Ray (and blind) from applying!
    s.advance(6.5.s());
    s.hero(pudge).dispel(false, false);
    s.hero(tinker).refresh_hero(true, true);
    s.hero(pudge).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    s.hero(tinker)
        .try_cast_on(Ab::LASER, pudge)
        .allow_rejected();
    s.advance(0.6.s());
    s.observe(pudge).max_hp.assert_in(Interval::data(
        "BKB prevents Shrink Ray max HP reduction (~1920)",
        1900..=1950,
    ));

    // Linken's Sphere blocks Laser completely!
    let (mut s2, [tinker2, sven2]) = TestServer::arena([
        Seat::rad(HeroId::TINKER).level(7).learn(Ab::LASER, 4),
        Seat::dire(HeroId::SVEN)
            .east(300)
            .item(ItemId::LINKENS_SPHERE),
    ])
    .passive()
    .build();
    let m_lk = s2.checkpoint();
    s2.hero(tinker2).cast_on(Ab::LASER, sven2).until_cast();
    s2.advance(100.ms());
    s2.observe_damage_since(m_lk, sven2)
        .by_ability(Ab::LASER)
        .assert_eq(0);
    s2.observe(sven2)
        .has_effect(Ef::TINKER_LASER_BLIND)
        .assert_false();
}

#[test]
fn second_shrink_ray_takes_9_percent_of_what_the_first_left() {
    let (mut s, [tinker, pudge]) = TestServer::arena([
        Seat::rad(HeroId::TINKER)
            .level(7)
            .learn(Ab::LASER, 1)
            .scepter(),
        Seat::dire(HeroId::PUDGE).level(18).east(300),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.observe(pudge).max_hp.assert_eq(1720);
    s.hero(tinker).cast_on(Ab::LASER, pudge).until_cast();
    s.advance(100.ms());
    // Control: 1720 * 0.91 = 1565.2 after the first.
    s.observe(pudge)
        .max_hp
        .assert_in(Interval::data("1720 * 0.91, whole", 1565..=1566));
    s.hero(tinker)
        .refresh_hero(true, true)
        .cast_on(Ab::LASER, pudge)
        .until_cast();
    s.advance(100.ms());
    s.observe(pudge).max_hp.assert_in(Interval::data(
        "1720 * 0.91 * 0.91 = 1424.3, whole",
        1424..=1425,
    ));
}

fn shrunk_pudge(rank: u8) -> (TestServer, [dotaoss_testkit::SeatHandle; 2]) {
    let (mut s, [tinker, pudge]) = TestServer::arena([
        Seat::rad(HeroId::TINKER)
            .level(18)
            .learn(Ab::LASER, rank)
            .scepter(),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(tinker).cast_on(Ab::LASER, pudge).until_cast();
    (s, [tinker, pudge])
}

#[test]
#[ignore = "pv3 RED: Shrink Ray lasts 15 s whatever the rank of Laser"]
fn shrink_ray_lasts_as_long_as_the_blind_of_its_laser() {
    // A rank 1 Laser blinds for 3 s, a rank 4 one for 4.5.
    let (mut s, [_, pudge]) = shrunk_pudge(1);
    s.advance(2700.ms());
    // Control: he is shrunk by 9 % of 2300.
    s.observe(pudge).max_hp.assert_eq(2093);
    s.advance(600.ms());
    s.observe(pudge).max_hp.assert_eq(2300);
}

#[test]
#[ignore = "pv3 RED: a second Shrink Ray renews the first"]
fn each_shrink_ray_runs_out_by_itself() {
    let (mut s, [tinker, pudge]) = shrunk_pudge(4);
    s.advance(1.s());
    s.hero(tinker).refresh_hero(true, true);
    s.hero(tinker).cast_on(Ab::LASER, pudge).until_cast();
    s.advance(1.s());
    // Control: 9 % of 2300, then 9 % of the 2093 left.
    s.observe(pudge).max_hp.assert_eq(1904);
    // The first is 4.5 s old at 2.1 s from here, the second 1.4 s later.
    s.advance(2800.ms());
    s.observe(pudge).max_hp.assert_eq(2111);
}

#[test]
#[ignore = "pv3 RED: the explosion of Laser strikes an invisible enemy nobody sees"]
fn laser_explosion_passes_by_an_invisible_enemy_nobody_sees() {
    let (mut s, [tinker, target, beside, unseen]) = TestServer::arena([
        Seat::rad(HeroId::TINKER)
            .level(25)
            .learn(Ab::LASER, 4)
            .talent(TalentSlot::of::<7>()),
        Seat::dire(HeroId::AXE).east(400).item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .offset(400, 200)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .offset(400, -200)
            .items(["item_invis_sword", "item_heart"]),
    ])
    .passive()
    .with_fog()
    .build();
    s.advance(100.ms());
    s.hero(unseen).use_item("item_invis_sword").until_cast();
    s.advance(1.s());
    s.observe(unseen).invisible.assert_true();
    let laser = s.checkpoint();
    s.hero(tinker).cast_on(Ab::LASER, target).until_cast();
    s.advance(200.ms());
    // Control: an enemy in plain sight, as far from the target, takes the explosion.
    s.observe_damage_since(laser, beside)
        .by_ability(Ab::LASER)
        .assert_in(Interval::data("all of 300", 299..=301));
    s.observe_damage_since(laser, unseen).total().assert_eq(0);
}
