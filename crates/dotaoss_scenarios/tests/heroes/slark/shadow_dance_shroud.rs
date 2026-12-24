//! Section E: R — Shadow Dance (`slark_shadow_dance`) & Shard Depth Shroud (`slark_depth_shroud`).

use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use super::fx;

#[test]
fn shadow_dance_rank_sweep_mana_cd_duration_barracuda_ms_regen_gem_immunity_and_undispellable() {
    // Ranks 1..3 (Dota 7.42a build 7029):
    // Mana = 100, CD = 50 / 40 / 30s, duration = 4.0 / 4.25 / 4.5s,
    // Barracuda bonus_movement_speed = +20 / 30 / 40% (360 / 390 / 420 MS),
    // bonus_regen = 60 / 90 / 120 HP/s — active during Shadow Dance EVEN right next to enemy with Gem!
    for (rank, cd_s, dur_ms, ms_pct, regen_s) in [
        (1u8, 50u64, 4000u64, 20, 60),
        (2, 40, 4250, 30, 90),
        (3, 30, 4500, 40, 120),
    ] {
        let (mut s, [slark, _sven]) = TestServer::arena([
            Seat::rad(HeroId::SLARK)
                .level(18)
                .learn(Ab::SHADOW_DANCE, rank),
            Seat::dire(HeroId::SVEN)
                .east(200)
                .item(ItemId::GEM_OF_TRUE_SIGHT),
        ])
        .passive()
        .build();
        s.hero(slark).set_vitals(Some(300), Some(200));
        s.advance(100.ms());

        // Visible to Sven -> Barracuda inactive -> base 300 MS!
        s.observe(slark).move_speed.assert_eq(fx(300));

        s.hero(slark).cast(Ab::SHADOW_DANCE).until_cast();
        s.observe(slark)
            .mana
            .assert_in(Interval::data("Shadow Dance 100 mana cost", 99..=102));
        s.observe(slark)
            .ability(Ab::SHADOW_DANCE)
            .cooldown
            .assert_in(Interval::data(
                "Shadow Dance rank CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));

        // Enemy basic purge does NOT dispel Shadow Dance! Wait 0.85s (> 0.5s Barracuda activation_delay + think).
        s.hero(slark).dispel(false, true);
        s.advance(0.85.s());
        s.observe(slark).has_effect(Ef::SHADOW_DANCE).assert_true();
        s.observe(slark)
            .move_speed
            .assert_eq(fx(300 * (100 + ms_pct) / 100));

        // Measure 2.0s of Barracuda HP regen (base ~6/s + regen_s -> ~2*(regen_s+6) HP recovered from 300)!
        s.hero(slark).set_vitals(Some(300), None);
        s.advance(2.0.s());
        let exp_hp = 300 + (regen_s + 6) * 2;
        s.observe(slark).hp.assert_in(Interval::data(
            "Barracuda HP regen active during Shadow Dance next to Gem",
            (exp_hp - 30)..=(exp_hp + 30),
        ));

        // Still active 0.3s before end, cleared 0.4s after end!
        s.advance(Duration::from_millis(dur_ms - 3150));
        s.observe(slark).has_effect(Ef::SHADOW_DANCE).assert_true();
        s.advance(700.ms());
        s.observe(slark).has_effect(Ef::SHADOW_DANCE).assert_false();
    }
}

#[test]
fn shadow_dance_talents_l15l_regen_l20l_as_l25r_duration_and_shard_depth_shroud() {
    // 1. L15L TalentSlot::of::<2>() (+30 Barracuda regen -> 150 HP/s)
    //    + L20L TalentSlot::of::<4>() (+100 AS during Shadow Dance -> verified behaviorally via 3.5s attacks!)
    //    + L25R TalentSlot::of::<7>() (+1.25s duration -> 5.75s at R3)!
    let (mut s, [slark, lina]) = TestServer::arena([
        Seat::rad(HeroId::SLARK)
            .level(25)
            .learn(Ab::SHADOW_DANCE, 3),
        Seat::dire(HeroId::LINA)
            .east(120)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item(ItemId::GEM_OF_TRUE_SIGHT),
    ])
    .passive()
    .build();
    s.hero(slark)
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<4>())
        .talent(TalentSlot::of::<7>());
    s.advance(100.ms());

    s.hero(slark).cast(Ab::SHADOW_DANCE).until_cast();
    // Wait 0.85s for Barracuda 0.5s activation_delay, THEN set HP to 300 and measure full 2.0s of L15L regen + 3.5s attacks!
    s.advance(0.85.s());
    s.hero(slark).set_vitals(Some(300), None);
    let m = s.checkpoint();
    s.hero(slark).attack(lina);
    s.advance(2.0.s());
    // 150 HP/s L15L Barracuda + ~7 base = ~157/s -> ~614 HP after 2.0s!
    s.observe(slark).hp.assert_in(Interval::data(
        "L15L +30 Barracuda regen (~157/s -> ~614 HP after 2s)",
        575..=655,
    ));
    s.advance(1.5.s()); // total 3.5s attacking with +100 AS (~277 AS -> ~5..6 hits * ~85 = ~425..620 dmg)!
    s.hero(slark).hold();
    s.observe_damage_since(m, lina)
        .by_attack()
        .assert_in(Interval::data(
            "L20L +100 AS Shadow Dance attacks over 3.5s",
            400..=720,
        ));

    // L25R +1.25s -> 5.75s duration: STILL active at 5.3s (> base 4.5s!), ended by 6.1s!
    s.advance(0.95.s()); // total 5.3s
    s.observe(slark).has_effect(Ef::SHADOW_DANCE).assert_true();
    s.advance(0.8.s()); // total 6.1s
    s.observe(slark).has_effect(Ef::SHADOW_DANCE).assert_false();

    // 2. Shard Depth Shroud: 75 mana, 75s CD, 2.0s duration, 225u radius — applies Shadow Dance cover to Slark & ally!
    let (mut s2, [slark2, ally2, _sven2]) = TestServer::arena([
        Seat::rad(HeroId::SLARK)
            .level(18)
            .learn(Ab::SHADOW_DANCE, 3)
            .shard(),
        Seat::rad(HeroId::SVEN).east(60),
        Seat::dire(HeroId::SVEN)
            .east(220)
            .item(ItemId::GEM_OF_TRUE_SIGHT),
    ])
    .passive()
    .build();
    s2.hero(slark2).set_vitals(None, Some(200));
    s2.advance(100.ms());
    s2.observe(slark2).move_speed.assert_eq(fx(300));

    s2.hero(slark2)
        .cast_on(Ab::DEPTH_SHROUD, arena_east(30))
        .until_cast();
    s2.observe(slark2)
        .mana
        .assert_in(Interval::data("Depth Shroud 75 mana cost", 124..=127));
    s2.observe(slark2)
        .ability(Ab::DEPTH_SHROUD)
        .cooldown
        .assert_in(Interval::data("Depth Shroud 75s CD", 74.s()..=75.1.s()));
    s2.advance(0.6.s());
    // Depth Shroud hides Slark from Gem True Sight, enabling Barracuda regen (+120 HP/s -> heals from 300 HP)!
    s2.hero(slark2).set_vitals(Some(300), None);
    s2.advance(1.0.s());
    s2.observe(slark2).hp.assert_in(Interval::data(
        "Depth Shroud enables Barracuda regen next to Gem (~426+ HP)",
        395..=570,
    ));
    // After 2.0s cloud + 0.5s linger + Barracuda fade (total 3.4s): Slark returns to 300 MS!
    s2.advance(1.8.s());
    s2.observe(slark2).move_speed.assert_eq(fx(300));
    let _ = (ARENA_WEST, ally2);
}

#[test]
fn depth_shroud_grants_allied_hero_shadow_dance_ms() {
    // Live Dota 7.42a build 7029: Depth Shroud grants allied heroes inside the cloud Slark's Shadow Dance
    // passive MS (+40% at R3 -> allied L1 Sven jumps 325 -> 455 MS immediately).
    let (mut s, [slark, ally, _sven]) = TestServer::arena([
        Seat::rad(HeroId::SLARK)
            .level(18)
            .learn(Ab::SHADOW_DANCE, 3)
            .shard(),
        Seat::rad(HeroId::SVEN).east(60),
        Seat::dire(HeroId::SVEN)
            .east(220)
            .item(ItemId::GEM_OF_TRUE_SIGHT),
    ])
    .passive()
    .build();
    // In-test control: allied Sven starts at 325 MS and Depth Shroud casts with 75s CD in both engines!
    s.observe(ally).move_speed.assert_eq(fx(325));
    s.hero(slark)
        .cast_on(Ab::DEPTH_SHROUD, arena_east(30))
        .until_cast();
    s.observe(slark)
        .ability(Ab::DEPTH_SHROUD)
        .cooldown
        .assert_in(Interval::data(
            "Control: Depth Shroud cast (75s CD)",
            74.s()..=75.1.s(),
        ));
    s.advance(0.2.s());
    s.observe(ally).move_speed.assert_eq(fx(455));
}

/// Dota's Depth Shroud conceals Slark without setting the invisible status.
#[test]
fn dotaoss_bug_depth_shroud_leaves_invisible_status_clear() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [slark]) = TestServer::arena([Seat::rad(HeroId::SLARK).shard().passive()]).build();
    s.hero(slark)
        .cast_on(Ab::DEPTH_SHROUD, ARENA_WEST)
        .until_cast();
    s.advance(200.ms());
    s.observe(slark)
        .ability(Ab::DEPTH_SHROUD)
        .cooldown
        .assert_in(Interval::data(
            "75 s cooldown, 0.2 s in",
            74.7.s()..=74.9.s(),
        ));
    s.observe(slark).invisible.assert_false();
}

#[test]
fn slark_barracuda_is_disabled_by_break() {
    // Live Dota 7029: the script of Shadow Dance says nothing of Break, and Break takes Barracuda
    // off Slark all the same: 420 MS inside Shadow Dance, 300 while broken.
    let (mut s, [slark, _pudge]) = TestServer::arena([
        Seat::rad(HeroId::SLARK)
            .level(18)
            .learn(Ab::SHADOW_DANCE, 3),
        Seat::dire(HeroId::PUDGE).east(400),
    ])
    .passive()
    .build();
    s.hero(slark).break_passives(10.s());
    s.advance(100.ms());
    s.hero(slark).cast(Ab::SHADOW_DANCE).until_cast();
    s.advance(1.2.s());
    s.observe(slark).broken.assert_true();
    s.observe(slark).has_effect(Ef::SHADOW_DANCE).assert_true();
    s.observe(slark).move_speed.assert_eq(fx(300));
}
