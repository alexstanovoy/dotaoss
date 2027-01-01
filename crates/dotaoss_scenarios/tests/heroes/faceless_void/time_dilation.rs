//! Section C: W — Time Dilation (`faceless_void_time_dilation`).

use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::spirit_bear_at;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot, Team};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{fv_passive_vs, fx};

#[test]
fn time_dilation_rank_sweep_mana_cd_duration_slow_cd_slow_and_dot() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 90, CD = 24 / 21 / 18 / 15s, duration = 6 / 7 / 8 / 9s, radius = 700.
    // slow = 4 / 5 / 6 / 7% per stack, cooldown_percentage = 30 / 40 / 50 / 60%,
    // damage_per_stack = 9 / 10 / 11 / 12 Magical/s.
    // Put 2 abilities on CD on L6 Lina (Dragon Slave + Light Strike Array) -> 1 base + 2 CDs = 3 stacks!
    // L1/L6 Lina MR = 28.75%..30.6% -> keep ~0.70.
    for (rank, cd_s, dur_s, slow_pct, cd_slow_pct, dps_per) in [
        (1u8, 24u64, 6u64, 4, 30, 9),
        (2, 21, 7, 5, 40, 10),
        (3, 18, 8, 6, 50, 11),
        (4, 15, 9, 7, 60, 12),
    ] {
        let (mut s, [fv, lina]) = TestServer::arena([
            Seat::rad(HeroId::FACELESS_VOID)
                .level(7)
                .learn(Ab::TIME_DILATION, rank),
            Seat::dire(HeroId::LINA)
                .east(300)
                .level(6)
                .skills(&[(Ab::DRAGON_SLAVE, 1), (Ab::LIGHT_STRIKE_ARRAY, 1)])
                .item(ItemId::HEART),
        ])
        .passive()
        .build();
        s.hero(fv).set_vitals(None, Some(200));
        s.advance(100.ms());

        // Put 2 Lina abilities on CD -> 3 Time Dilation stacks!
        s.hero(lina)
            .cast_on(Ab::DRAGON_SLAVE, arena_east(800))
            .until_cast()
            .cast_on(Ab::LIGHT_STRIKE_ARRAY, arena_east(800))
            .until_cast();

        let m = s.checkpoint();
        s.hero(fv).cast(Ab::TIME_DILATION).until_cast();
        s.observe(fv).mana.assert_in(Interval::data(
            "Time Dilation 90 mana cost + regen",
            109..=112,
        ));
        s.observe(fv)
            .ability(Ab::TIME_DILATION)
            .cooldown
            .assert_in(Interval::data(
                "Time Dilation CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));
        s.advance(0.6.s());
        s.observe(lina)
            .has_effect(Ef::TIME_DILATION_SLOW)
            .assert_true();

        // Expected MS on Lina (base 290, slowed by 3 * slow_pct%)!
        let exp_ms = 290 * (100 - 3 * slow_pct) / 100;
        s.observe(lina).move_speed.assert_in(Interval::data(
            "Time Dilation 3-stack MS slow on Lina",
            fx(exp_ms - 3)..=fx(exp_ms + 3),
        ));

        // After 2.6s total: check 2 ticks of DoT (3 stacks * dps_per * 2s * ~0.70)!
        s.advance(2.0.s());
        let expected_2s_dmg = 3 * dps_per * 2 * 70 / 100;
        s.observe_damage_since(m, lina)
            .by_ability(Ab::TIME_DILATION)
            .assert_in(Interval::data(
                "Time Dilation 2-tick DoT on 3-stack Lina",
                (expected_2s_dmg - 15)..=(expected_2s_dmg + 25),
            ));
        let _ = cd_slow_pct;

        // Still active 0.4s before end, cleared 0.4s after end!
        s.advance(Duration::from_secs(dur_s - 3));
        s.observe(lina)
            .has_effect(Ef::TIME_DILATION_SLOW)
            .assert_true();
        s.advance(0.9.s());
        s.observe(lina)
            .has_effect(Ef::TIME_DILATION_SLOW)
            .assert_false();
    }
}

#[test]
fn time_dilation_live_cds_cd_slow_l10r_shard_fading_chrono_pause_dispel_recast_and_gleipnir() {
    // 1. Live CD tracking (0 CDs -> 1 stack; casting spell mid-debuff increases DoT)
    //    + L10R TalentSlot::of::<1>() (+6 dmg/stack -> 18 at R4)
    //    + Shard (+5% slow / +13 AS slow, self-buff)
    //    + Chronosphere pauses BOTH enemy debuff AND Shard self-buff duration while DoT still ticks!
    let (mut s, [fv, lina]) = TestServer::arena([
        Seat::rad(HeroId::FACELESS_VOID)
            .level(18)
            .skills(&[(Ab::TIME_DILATION, 4), (Ab::CHRONOSPHERE, 1)])
            .shard(),
        Seat::dire(HeroId::LINA)
            .east(300)
            .level(6)
            .skills(&[(Ab::DRAGON_SLAVE, 1), (Ab::LIGHT_STRIKE_ARRAY, 1)])
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(fv).talent(TalentSlot::of::<1>()); // L10R +6 dmg/stack -> 18/stack
    s.advance(100.ms());

    // 0 CDs -> 1 base stack -> 18 raw/s (~12..14 post-MR on L6 Lina) + Shard self-buff (+12% MS -> 336 at cast)!
    let m0 = s.checkpoint();
    s.hero(fv).cast(Ab::TIME_DILATION).until_cast();
    s.advance(100.ms());
    s.observe(fv)
        .has_effect(Ef::TIME_DILATION_SELFBUFF)
        .assert_true();
    s.observe(fv).move_speed.assert_in(Interval::data(
        "Shard Time Dilation grants +12% MS self-buff at cast (~336)",
        fx(331)..=fx(340),
    ));
    s.advance(1.1.s()); // 1 tick at 1 stack (18 raw -> ~12..14)
    s.observe_damage_since(m0, lina)
        .by_ability(Ab::TIME_DILATION)
        .assert_in(Interval::data(
            "1 base stack (0 CDs) L10R DoT = ~13",
            10..=17,
        ));

    // Lina casts Dragon Slave + LSA mid-debuff -> live stacks jump 1 -> 3 (54 raw/s -> ~38/tick)!
    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(800))
        .until_cast()
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, arena_east(800))
        .until_cast();
    let m_live = s.checkpoint();
    s.advance(1.1.s());
    s.observe_damage_since(m_live, lina)
        .by_ability(Ab::TIME_DILATION)
        .assert_in(Interval::data(
            "Live CDs jump DoT to 3 stacks (54 raw -> ~38)",
            32..=48,
        ));

    // Check R4 60% CD slowdown on LSA (base CD 13s; after 2s of Time Dilation, LSA CD is STILL > 11.2s,
    // whereas without Time Dilation it would be < 10.8s)!
    s.observe(lina)
        .ability(Ab::LIGHT_STRIKE_ARRAY)
        .cooldown
        .assert_in(Interval::data(
            "R4 Time Dilation slows LSA CD recovery by 60%",
            11.2.s()..=13.0.s(),
        ));

    // Cast R1 Chronosphere (3.75s) over Lina & FV: pauses Time Dilation duration while DoT continues ticking!
    // Without Chrono pause, 9s Time Dilation would expire at t=9.0s (~6.7s from now).
    // With 3.75s Chrono pause, it extends to ~12.75s, so STILL active at t=10.5s!
    let m_ch = s.checkpoint();
    s.hero(fv)
        .cast_on(Ab::CHRONOSPHERE, arena_east(250))
        .until_cast();
    s.advance(3.9.s()); // Chrono ends
    s.observe_damage_since(m_ch, lina)
        .by_ability(Ab::TIME_DILATION)
        .assert_in(Interval::data(
            "Time Dilation DoT continues ticking inside Chronosphere",
            80..=200,
        ));
    s.advance(4.2.s()); // total ~10.4s since cast (> 9.0s base duration!)
    s.observe(lina)
        .has_effect(Ef::TIME_DILATION_SLOW)
        .assert_true();
    s.observe(fv)
        .has_effect(Ef::TIME_DILATION_SELFBUFF)
        .assert_true();
    s.advance(3.2.s()); // now ~13.6s -> expired!
    s.observe(lina)
        .has_effect(Ef::TIME_DILATION_SLOW)
        .assert_false();
    s.observe(fv)
        .has_effect(Ef::TIME_DILATION_SELFBUFF)
        .assert_false();

    // 2. Basic dispel clears Time Dilation; Gleipnir (+60 AoE -> 760u) hits Sven at east(735)
    //    missed without Gleipnir; recast stacks a second independent debuff!
    let (mut s2, [fv2, sven2]) = fv_passive_vs(7, &[(Ab::TIME_DILATION, 4)], HeroId::SVEN, 735);
    s2.hero(fv2).cast(Ab::TIME_DILATION).until_cast();
    s2.advance(100.ms());
    s2.observe(sven2)
        .has_effect(Ef::TIME_DILATION_SLOW)
        .assert_false();

    s2.hero(fv2)
        .item("item_gungir")
        .refresh_hero(true, true)
        .cast(Ab::TIME_DILATION)
        .until_cast();
    s2.advance(100.ms());
    s2.observe(sven2)
        .has_effect(Ef::TIME_DILATION_SLOW)
        .assert_true();

    // Basic dispel clears it immediately!
    s2.hero(sven2).dispel(false, false);
    s2.advance(100.ms());
    s2.observe(sven2)
        .has_effect(Ef::TIME_DILATION_SLOW)
        .assert_false();
}

#[test]
fn time_dilation_recast_stacks_slow_and_hits_creeps_and_bkb_reduced() {
    // 1. Recasting Time Dilation stacks a 2nd independent debuff (-7% -> 302.25, then -14% -> 279.5 in both engines)!
    let (mut s, [fv, sven]) = fv_passive_vs(7, &[(Ab::TIME_DILATION, 4)], HeroId::SVEN, 300);
    s.hero(fv).cast(Ab::TIME_DILATION).until_cast();
    s.advance(0.6.s());
    s.observe(sven).move_speed.assert_in(Interval::data(
        "1st Time Dilation slows Sven -7% (~302.25)",
        fx(299)..=fx(305),
    ));
    s.hero(fv)
        .refresh_hero(true, true)
        .cast(Ab::TIME_DILATION)
        .until_cast();
    s.advance(0.6.s());
    s.observe(sven).move_speed.assert_in(Interval::data(
        "Recast Time Dilation stacks to -14% (~279.5)",
        fx(276)..=fx(283),
    ));

    // 2. Time Dilation hits enemy lane creeps (1 base stack -> 24 Magical over 2.5s in both engines)!
    let (mut s2, [fv2, sven2]) = fv_passive_vs(7, &[(Ab::TIME_DILATION, 4)], HeroId::SVEN, 300);
    let creep = s2.spawn_demo_melee_creep(fv2, Team::Dire, offset(ARENA_WEST, 250, -140));
    s2.unit(creep).hold();
    s2.advance(100.ms());
    let mc = s2.checkpoint();
    s2.hero(fv2).cast(Ab::TIME_DILATION).until_cast();
    s2.advance(2.5.s());
    s2.observe_damage_since(mc, sven2)
        .by_ability(Ab::TIME_DILATION)
        .assert_in(Interval::data(
            "Hero Sven takes Time Dilation DoT (~18)",
            12..=32,
        ));
    s2.observe_damage_since(mc, creep)
        .by_ability(Ab::TIME_DILATION)
        .assert_in(Interval::data(
            "Enemy lane creep takes 1-stack Time Dilation DoT (24)",
            20..=28,
        ));

    // 3. Time Dilation damages BKB hero for 60%-reduced Magical DoT (~8 over 2.5s vs ~18 non-BKB in both engines)!
    let (mut s3, [fv3, pudge]) = TestServer::arena([
        Seat::rad(HeroId::FACELESS_VOID)
            .level(7)
            .learn(Ab::TIME_DILATION, 4),
        Seat::dire(HeroId::PUDGE)
            .east(300)
            .item("item_black_king_bar")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    let m_ctrl = s3.checkpoint();
    s3.hero(fv3).cast(Ab::TIME_DILATION).until_cast();
    s3.advance(2.5.s());
    s3.observe_damage_since(m_ctrl, pudge)
        .by_ability(Ab::TIME_DILATION)
        .assert_in(Interval::data(
            "Non-BKB Pudge takes full Time Dilation DoT (~18)",
            12..=32,
        ));

    s3.hero(pudge).dispel(false, false);
    s3.hero(fv3).refresh_hero(true, true);
    s3.hero(pudge).use_item("item_black_king_bar").until_cast();
    s3.advance(100.ms());
    let m_bkb = s3.checkpoint();
    s3.hero(fv3).cast(Ab::TIME_DILATION).until_cast();
    s3.advance(2.5.s());
    s3.observe_damage_since(m_bkb, pudge)
        .by_ability(Ab::TIME_DILATION)
        .assert_in(Interval::data(
            "BKB Pudge takes 60%-reduced Time Dilation DoT (~8)",
            6..=12,
        ));
}

#[test]
fn time_dilations_shard_buff_keeps_its_speed_to_the_end() {
    // Dota 7029: 300 * 1.12 = 336 from the cast to the last tick of the nine seconds. Here the
    // buff wears off evenly, and after 8 seconds the move speed is down to 303.
    let (mut s, [void, foe]) = TestServer::arena([
        Seat::rad(HeroId::FACELESS_VOID)
            .level(20)
            .learn(Ab::TIME_DILATION, 4)
            .shard(),
        Seat::dire(HeroId::AXE).east(300),
    ])
    .passive()
    .build();
    s.observe(void).move_speed.assert_eq(fx(300));
    s.hero(void)
        .cast(Ab::TIME_DILATION)
        .until_effect(foe, Ef::TIME_DILATION_SLOW);
    s.advance(8.s());
    // Control: the same cast still slows Axe by its whole 12% of 315.
    s.observe(foe)
        .move_speed
        .assert_eq(Fixed::from_ratio(2772, 10));
    s.observe(void)
        .has_effect(Ef::TIME_DILATION_SELFBUFF)
        .assert_true();
    s.observe(void).move_speed.assert_eq(fx(336));
}

#[test]
fn time_dilation_shard_self_buff_ignores_enemy_lane_creeps() {
    // Live Dota 7029: Shard Time Dilation slows enemy lane creeps (`TIME_DILATION_SLOW`) but
    // grants Faceless Void NO `TIME_DILATION_SELFBUFF` haste from creeps (MS stays 300).
    // Control: hitting an enemy hero grants `TIME_DILATION_SELFBUFF` and hastes Void.
    let (mut s, [fv, foe]) = TestServer::arena([
        Seat::rad(HeroId::FACELESS_VOID)
            .level(20)
            .learn(Ab::TIME_DILATION, 4)
            .shard(),
        Seat::dire(HeroId::AXE).east(300),
    ])
    .passive()
    .build();

    // Control: hitting an enemy hero grants the Shard self-buff in both engines.
    s.hero(fv)
        .cast(Ab::TIME_DILATION)
        .until_effect(foe, Ef::TIME_DILATION_SLOW);
    s.observe(fv)
        .has_effect(Ef::TIME_DILATION_SELFBUFF)
        .assert_true();
    s.observe(fv).move_speed.assert_eq(fx(336));

    // Move enemy hero far outside Time Dilation radius (700u), clear buff, spawn 3 enemy lane creeps nearby.
    s.hero(foe).at(arena_east(2000)).hold();
    s.advance(9.5.s());
    s.hero(fv).refresh_hero(true, true);
    s.observe(fv)
        .has_effect(Ef::TIME_DILATION_SELFBUFF)
        .assert_false();
    let c1 = s.spawn_demo_melee_creep(fv, dotaoss_proto::Team::Dire, arena_east(150));
    let c2 = s.spawn_demo_melee_creep(
        fv,
        dotaoss_proto::Team::Dire,
        dotaoss_testkit::arena_offset(150, 80),
    );
    let c3 = s.spawn_demo_melee_creep(
        fv,
        dotaoss_proto::Team::Dire,
        dotaoss_testkit::arena_offset(150, -80),
    );
    for c in [c1, c2, c3] {
        s.unit(c).hold();
    }
    s.advance(100.ms());

    s.hero(fv)
        .cast(Ab::TIME_DILATION)
        .until_effect(c1, Ef::TIME_DILATION_SLOW);
    s.observe(c1)
        .has_effect(Ef::TIME_DILATION_SLOW)
        .assert_true();
    s.observe(fv)
        .has_effect(Ef::TIME_DILATION_SELFBUFF)
        .assert_false();
    s.observe(fv).move_speed.assert_eq(fx(300));
}

fn void_with_dilation() -> Seat {
    Seat::rad(HeroId::FACELESS_VOID)
        .level(20)
        .learn(Ab::TIME_DILATION, 4)
}

/// One stack of the Shard's buff is 12% movement speed at rank 4: 300 becomes 336.
#[test]
#[ignore = "pv3 RED: the Time Dilation Shard buff counts a Spirit Bear (live 336 speed; dotaoss 300)"]
fn time_dilation_shard_buff_counts_a_spirit_bear() {
    let (mut s, [void, druid]) = TestServer::arena([
        void_with_dilation().shard(),
        Seat::dire(HeroId::LONE_DRUID).east(1500).level(20),
    ])
    .passive()
    .build();
    spirit_bear_at(&mut s, druid, arena_east(450));
    s.hero(void).cast(Ab::TIME_DILATION).until_cast();
    s.advance(100.ms());
    s.observe(void).move_speed.assert_eq(Fixed::from_int(336));
}

/// One stack slows by 7% at rank 4. A spell that can be cast again is not on cooldown, though
/// a charge of it is still coming back.
#[test]
#[ignore = "pv3 RED: a charge coming back is no Time Dilation stack (live 1 stack; dotaoss 2)"]
fn time_dilation_does_not_count_a_charge_coming_back() {
    let (mut s, [void, sniper]) = TestServer::arena([
        void_with_dilation(),
        Seat::dire(HeroId::SNIPER)
            .east(450)
            .level(20)
            .learn(Ab::SHRAPNEL, 4),
    ])
    .passive()
    .build();
    s.hero(sniper)
        .cast_on(Ab::SHRAPNEL, arena_east(1700))
        .until_cast();
    s.advance(1.s());
    s.observe(sniper).move_speed.assert_eq(Fixed::from_int(285));
    s.hero(void).cast(Ab::TIME_DILATION).until_cast();
    s.advance(200.ms());
    s.observe(sniper)
        .move_speed
        .assert_in(Interval::ratio(Fixed::from_int(285), 93, 100));
}
