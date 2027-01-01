//! Base stats (every level 1..=30), L10L +175 HP talent, and Afterburner innate tests for Gyrocopter.

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId, ItemId, TalentSlot, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::{dire, duel};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset};

use super::{gyro_passive_vs, gyro_vs};
use dotaoss_scenarios::helpers::{fx, idle_spirit_bear_at};

/// Gyrocopter build 7029: AGI primary, STR 22 (+2.5), AGI 25 (+3.4), INT 21 (+2.4),
/// base armor 1, base dmg 18..24 (avg 21), MS 315, HP 200, Mana 75.
#[test]
fn gyrocopter_base_stats_every_level_1_to_30_and_l10l_hp_talent() {
    let (mut s, [g, _]) = gyro_passive_vs(HeroId::AXE, 600, 1, &[]);

    for lvl in 1..=30u8 {
        if lvl > 1 {
            s.hero(g).level(lvl);
            s.advance(100.ms());
        }
        let n = i32::from(lvl - 1);
        let str_i = (220 + 25 * n) / 10;
        let agi_i = (250 + 34 * n) / 10;
        let int_i = (210 + 24 * n) / 10;
        let max_hp = 200 + str_i * 20;
        let max_mana = 75 + int_i * 12;
        let dmg = 21 + agi_i;
        // Armor = 1 + (25 + 3.4*n) / 6 = (155 + 17*n) / 30; allow ±3 Q16.16 LSBs for f32 vs Q16.16.
        let arm_raw = ((i64::from(155 + 17 * n) * 65536) / 30) as i32;

        s.observe(g).max_hp.assert_eq(max_hp);
        s.observe(g).max_mana.assert_eq(max_mana);
        s.observe(g).attack_damage.assert_eq(dmg);
        s.observe(g).armor.assert_in(Interval::data(
            "Gyrocopter armor 1 + (25 + 3.4*(lvl-1))/6 (±3 Q16.16 LSBs)",
            Fixed { raw: arm_raw - 3 }..=Fixed { raw: arm_raw + 3 },
        ));
        s.observe(g).move_speed.assert_eq(fx(315));
    }

    // L10L (TalentSlot::of::<0>()): +175 HP -> 200 + 94*20 + 175 = 2255.
    s.hero(g).talent(TalentSlot::of::<0>());
    s.advance(100.ms());
    s.observe(g).max_hp.assert_eq(2255);
}

#[test]
fn gyrocopter_agi_gain_attack_damage_l6_to_l26() {
    let (mut s, [g, _]) = gyro_passive_vs(HeroId::AXE, 600, 5, &[]);
    // In-test control at L5: 25 + 4*3.4 = 38.6 -> 21 + 38 = 59.
    s.observe(g).attack_damage.assert_eq(59);
    for (lvl, exp) in [(6u8, 63), (11, 80), (16, 97), (21, 114), (26, 131)] {
        s.hero(g).level(lvl);
        s.advance(100.ms());
        s.observe(g).attack_damage.assert_in(Interval::data(
            "Exact Gyrocopter AGI attack_damage",
            exp..=exp,
        ));
    }
}

#[test]
fn gyrocopter_afterburner_innate_level_1_at_spawn() {
    let (s, [g, _]) = gyro_passive_vs(HeroId::AXE, 600, 1, &[]);
    s.observe(g).max_hp.assert_eq(640);
    s.observe(g).ability(Ab::ROCKET_BARRAGE).level.assert_eq(0);
    s.observe(g).ability(Ab::AFTERBURNER).level.assert_eq(1);
}

#[test]
fn gyrocopter_afterburner_hero_creep_break_duration_scaling_and_l25l() {
    let (mut s, [g, foe]) = gyro_vs(HeroId::SHADOW_DEMON, 300, 1, &[]);
    let creep = s.spawn_demo_melee_creep(g, Team::Dire, arena_offset(200, 100));
    s.unit(creep).hold();

    // 1. L1 Afterburner: hero hit grants +1 MS (316), TWO creep hits (+0.5 each) grant +1 MS (317)!
    s.observe(g).move_speed.assert_eq(fx(315));
    s.hero(g).attack(foe).until_hit_on(foe);
    s.hero(g).stop();
    s.advance(50.ms());
    s.observe(g).move_speed.assert_eq(fx(316));

    s.hero(g).attack(creep).until_hit_on(creep);
    s.hero(g).stop();
    s.hero(g).attack(creep).until_hit_on(creep);
    s.hero(g).stop();
    s.advance(50.ms());
    s.observe(g).move_speed.assert_eq(fx(317));

    // 2. Break prevents new Afterburner stacks while keeping existing stacks.
    s.apply_silver_edge_break(g);
    s.observe(g).broken.assert_true();
    s.hero(g).attack(foe).until_hit_on(foe);
    s.hero(g).stop();
    s.advance(50.ms());
    s.observe(g).move_speed.assert_eq(fx(317));

    // 3. L1 duration = 4.9 + 0.1*1 = 5.0s -> existing stacks expire back to 315 MS.
    s.advance(5.4.s());
    s.observe(g).broken.assert_false();
    s.observe(g).move_speed.assert_eq(fx(315));

    // 4. L25 duration = 4.9 + 0.1*25 = 7.4s + L25L (TalentSlot::of::<6>()) 2x MS (+2 hero, +1 creep = 318 MS).
    s.hero(g).level(25).talent(TalentSlot::of::<6>());
    s.advance(100.ms());
    s.hero(g).attack(foe).until_hit_on(foe);
    s.hero(g).stop();
    s.hero(g).attack(creep).until_hit_on(creep);
    s.hero(g).stop();
    s.advance(50.ms());
    s.observe(g).move_speed.assert_eq(fx(318));
    // Still active at 6.0s (< 7.4s L25 duration!), expired at 7.9s.
    s.advance(6.0.s());
    s.observe(g).move_speed.assert_eq(fx(318));
    s.advance(1.9.s());
    s.observe(g).move_speed.assert_eq(fx(315));
}

#[test]
fn gyrocopter_afterburner_rocket_barrage_without_and_with_l25l() {
    let (mut s, [g, _]) = TestServer::arena([
        Seat::rad(HeroId::GYROCOPTER)
            .level(25)
            .learn(Ab::ROCKET_BARRAGE, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(250)
            .level(20)
            .item(ItemId::HEART)
            .passive(),
    ])
    .build();

    // 1. Without L25L: 30 Rocket Barrage hits -> +30 Afterburner MS (315 -> 345).
    s.hero(g).cast(Ab::ROCKET_BARRAGE).until_cast();
    s.advance(3.6.s());
    s.observe(g).move_speed.assert_in(Interval::data(
        "Without L25L: 29..30 Rocket Barrage hits -> 344..345 MS",
        fx(344)..=fx(346),
    ));
    s.advance(7.8.s());
    s.observe(g).move_speed.assert_eq(fx(315));

    // 2. Learn L25L (2x Afterburner MS): probe exact MS after Rocket Barrage on live 7029!
    s.hero(g)
        .talent(TalentSlot::of::<6>())
        .refresh_hero(true, true);
    s.hero(g).cast(Ab::ROCKET_BARRAGE).until_cast();
    s.advance(3.6.s());
    s.observe(g).move_speed.assert_in(Interval::data(
        "With L25L: probe Rocket Barrage Afterburner MS (344 vs 375)",
        fx(373)..=fx(376),
    ));
}

#[test]
fn gyrocopter_afterburner_manta_illusion_gains_ms() {
    let (mut s, [g, foe]) = TestServer::arena([
        Seat::rad(HeroId::GYROCOPTER)
            .level(25)
            .item(ItemId::MANTA)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(250)
            .level(20)
            .item(ItemId::HEART)
            .passive(),
    ])
    .build();

    // Learn L25L at runtime so both real Gyro and Manta illusion read 2x Afterburner cleanly.
    s.hero(g).talent(TalentSlot::of::<6>());
    s.advance(100.ms());
    // In-test control: real Gyro gains +2 MS on hero attack (317 * 1.06 = 336.02 MS).
    s.observe(g)
        .move_speed
        .assert_ratio(3339, 10, "Control base MS 315 * 1.06 = 333.9");
    s.hero(g).attack(foe).until_hit_on(foe);
    s.hero(g).stop();
    s.advance(50.ms());
    s.observe(g).move_speed.assert_ratio(
        33602,
        100,
        "Control real Gyro +2 Afterburner MS * 1.06 = 336.02",
    );

    // Manta illusion also gains +2 Afterburner MS on hero attack on live 7029 (336.02).
    s.hero(g).at(arena_east(-150)).hold();
    s.hero(g).use_item(ItemId::MANTA).until_cast();
    s.advance(150.ms());
    let ill0 = s.illusion(g, 0);
    let ill1 = s.illusion(g, 1);
    s.hero(g).destroy(ill1);
    s.unit(ill0).at(arena_east(65)).hold();
    // The fresh illusion carries no Afterburner stack, so the later +2 MS is its own.
    s.observe(ill0).move_speed.assert_ratio(
        3339,
        10,
        "Fresh Manta illusion base MS 315 * 1.06 = 333.9",
    );
    s.unit(ill0).attack(foe).until_hit_on(foe);
    s.unit(ill0).stop();
    s.advance(50.ms());
    s.observe(ill0).move_speed.assert_ratio(
        33602,
        100,
        "Manta illusion gains +2 Afterburner MS * 1.06 = 336.02",
    );
}

fn druid(east: i32) -> Seat {
    dire(HeroId::LONE_DRUID, east).level(18)
}

/// Afterburner pays for a hit on a Spirit Bear what it pays for a hero: a whole point of speed for
/// each of 29 rockets, not half.
#[test]
#[ignore = "pv3 RED: Afterburner takes a Spirit Bear for a creep"]
fn afterburner_counts_a_spirit_bear_as_a_hero() {
    let (mut s, [gyrocopter, druid]) = duel(
        Seat::rad(HeroId::GYROCOPTER)
            .level(18)
            .learn(Ab::ROCKET_BARRAGE, 4),
        druid(1600),
    );
    idle_spirit_bear_at(&mut s, druid, arena_east(300));
    s.hero(gyrocopter).cast(Ab::ROCKET_BARRAGE).until_cast();
    s.hero(gyrocopter).disarm_self(9.s());
    s.advance(3200.ms());
    s.observe(gyrocopter).move_speed.assert_in(Interval::data(
        "315 and 29 rockets, one more or fewer",
        Fixed::from_int(343)..=Fixed::from_int(345),
    ));
}
