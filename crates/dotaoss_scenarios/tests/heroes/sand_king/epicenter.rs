//! Section E: R — Epicenter (`sandking_epicenter`) + Shard passive pulse.

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, offset};

use super::{fx, sk_passive_vs_pudge};

#[test]
fn epicenter_rank_sweep_mana_cd_cast_cancel_pulses_slow_bkb_l15l_l20l_and_shard() {
    // Ranks 1..3 (Dota 7.42a build 7029):
    // Mana = 150 / 225 / 300, CD = 120 / 110 / 100s (-15s L15L TalentSlot::of::<2>() -> 85s),
    // 2.0s cast point (cancelling spends 0 mana & 0 CD), duration = 6.0s,
    // pulses = 12 / 16 / 20 (+6 L20L TalentSlot::of::<4>() -> 26), dmg = 60 / 70 / 80 Magical,
    // slow = -30 / -40 / -50% (blocked by BKB, Magical dmg pierces BKB),
    // Shard passive pulse every 3.0s in 425u radius!
    for (rank, mana_cost, cd_s, pulses, dmg_per_pulse, slow_pct) in [
        (1u8, 150, 120u64, 12, 60, 30),
        (2, 225, 110, 16, 70, 40),
        (3, 300, 100, 20, 80, 50),
    ] {
        let (mut s, [sk, pudge]) = sk_passive_vs_pudge(18, &[(Ab::EPICENTER, rank)], 300);
        s.hero(sk).set_vitals(None, Some(400));
        s.hero(pudge).item(ItemId::HEART);
        s.advance(100.ms());

        // 1. Cancel during 2.0s cast point -> 0 CD, 0 mana spent, no Epicenter!
        s.hero(sk).cast(Ab::EPICENTER);
        s.advance(1.2.s());
        s.hero(sk).stop();
        s.advance(100.ms());
        s.observe(sk).has_effect(Ef::EPICENTER).assert_false();
        s.observe(sk)
            .ability(Ab::EPICENTER)
            .cooldown
            .assert_eq(0.s());

        // 2. Full cast -> enters Epicenter after 2.0s cast point!
        s.hero(sk).set_vitals(None, Some(400));
        let m = s.checkpoint();
        s.hero(sk).cast(Ab::EPICENTER).until_cast();
        s.observe(sk).mana.assert_in(Interval::data(
            "400 - Epicenter mana + 2.0s regen (~5)",
            (400 - mana_cost)..=(400 - mana_cost + 8),
        ));
        s.observe(sk)
            .ability(Ab::EPICENTER)
            .cooldown
            .assert_in(Interval::data(
                "Epicenter CD",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));
        s.observe(sk).has_effect(Ef::EPICENTER).assert_true();

        // Mid-beat timeline check at 1.5s, 3.5s, and past expiry (7.5s)!
        s.advance(1.5.s());
        let exp_ms = 280 * (100 - slow_pct) / 100;
        s.observe(pudge).move_speed.assert_in(Interval::data(
            "Epicenter slow on Pudge (280 base)",
            fx(exp_ms - 2)..=fx(exp_ms + 2),
        ));
        s.advance(2.0.s()); // t=3.5s
        s.observe(sk).has_effect(Ef::EPICENTER).assert_true();
        s.advance(4.0.s()); // t=7.5s past expiry
        s.observe(sk).has_effect(Ef::EPICENTER).assert_false();
        // L1 Pudge (26.2% MR -> 0.738): R1=531, R2=832, R3=1181!
        let exp_total = (pulses * dmg_per_pulse * 738 + 500) / 1000;
        s.observe_damage_since(m, pudge)
            .by_ability(Ab::EPICENTER)
            .assert_in(Interval::data(
                "Full Epicenter total Magical dmg",
                (exp_total - 14)..=(exp_total + 14),
            ));
    }

    // L15L (-15s CD -> 85s) + L20L (+6 pulses -> 26 pulses) + BKB (takes Magical dmg, no slow) + Shard!
    let (mut s2, [sk2, p2]) = TestServer::arena([
        Seat::rad(HeroId::SAND_KING)
            .level(20)
            .learn(Ab::EPICENTER, 3)
            .talent(TalentSlot::of::<2>()) // L15L -15s CD -> 85s
            .talent(TalentSlot::of::<4>()), // L20L +6 pulses -> 26 pulses
        Seat::dire(HeroId::PUDGE)
            .east(300)
            .item(ItemId::HEART)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();
    s2.advance(100.ms());

    s2.hero(p2).use_item("item_black_king_bar").until_cast();
    let m2 = s2.checkpoint();
    s2.hero(sk2).cast(Ab::EPICENTER).until_cast();
    s2.observe(sk2)
        .ability(Ab::EPICENTER)
        .cooldown
        .assert_in(Interval::data("L15L Epicenter CD = 85s", 84.s()..=85.s()));
    s2.advance(1.5.s());
    // BKB blocks slow (Pudge stays 280 MS), while taking reduced Magical damage!
    s2.observe(p2).move_speed.assert_eq(fx(280));
    s2.advance(5.5.s()); // full 7.0s past expiry
    s2.observe_damage_since(m2, p2)
        .by_ability(Ab::EPICENTER)
        .assert_in(Interval::data(
            "L20L 26-pulse Epicenter through BKB",
            550..=1150,
        ));

    // Shard passive pulse every 3.0s in 425u radius (80 raw * 0.73 = 58)!
    s2.advance(1.0.s());
    s2.hero(sk2).shard();
    s2.advance(200.ms());
    let m_sh = s2.checkpoint();
    s2.advance(3.3.s());
    s2.observe_damage_since(m_sh, p2)
        .by_ability(Ab::EPICENTER)
        .assert_in(Interval::data(
            "Shard passive R3 Epicenter pulse = 58",
            55..=62,
        ));
}

#[test]
fn epicenter_kaya_drop_updates_dynamically() {
    // R3 Epicenter (KV: 20 pulses of 80 Magical over 6.0s, one every 0.3s from t=0.3s) with Kaya (+6%).
    // L18 SK base INT = 17 + 17*2 = 51 -> max_mana = 75 + 51*12 = 687 (with Kaya +16 INT = 879).
    // Drop Kaya at t=0.7s, verify max_mana drops to 687, then measure from t~1.05s (mid-way between
    // the 0.9s and 1.2s pulses) past expiry: 17 pulses (t=1.2..=6.0s) on L1 Pudge:
    // unamped = 17 * 59 = 1003, where a snapshotted Kaya would give 17 * 62 = 1054.
    let (mut s, [sk, pudge]) = TestServer::arena([
        Seat::rad(HeroId::SAND_KING)
            .level(18)
            .learn(Ab::EPICENTER, 3)
            .item("item_kaya"),
        Seat::dire(HeroId::PUDGE)
            .east(300)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.observe(sk).max_mana.assert_eq(879);

    let m_pre = s.checkpoint();
    s.hero(sk).cast(Ab::EPICENTER).until_cast();
    s.advance(0.7.s());
    // Control: the 2 Kaya-amped pulses at t=0.3s/0.6s deal 2 * 62 = 124 in both engines.
    s.observe_damage_since(m_pre, pudge)
        .by_ability(Ab::EPICENTER)
        .assert_in(Interval::data(
            "Control: 2 pre-drop Kaya Epicenter pulses = 2 * 62",
            124..=124,
        ));
    s.hero(sk).drop_item("item_kaya", offset(ARENA_WEST, 40, 0));
    s.advance(350.ms());
    s.observe(sk).max_mana.assert_eq(687);

    let m_post = s.checkpoint();
    s.advance(6.0.s());
    s.observe_damage_since(m_post, pudge)
        .by_ability(Ab::EPICENTER)
        .assert_in(Interval::data(
            "17 post-Kaya-drop unamped Epicenter pulses = 17 * 59",
            1003..=1003,
        ));
}

#[test]
fn epicenter_shard_passive_pulse_still_fires_while_broken() {
    // Break does NOT suppress Aghanim's Shard passive Epicenter pulse in either engine (59 post-27% MR).
    let (mut s, [sk, pudge]) = TestServer::arena([
        Seat::rad(HeroId::SAND_KING)
            .level(18)
            .learn(Ab::EPICENTER, 3)
            .shard(),
        Seat::dire(HeroId::PUDGE).east(300).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(sk).break_passives(4.0.s());
    s.advance(100.ms());
    let m = s.checkpoint();
    s.advance(3.5.s());
    s.observe_damage_since(m, pudge)
        .by_ability(Ab::EPICENTER)
        .assert_in(Interval::data(
            "Shard passive pulse under Break = 58..59",
            55..=62,
        ));
}

#[test]
fn epicenter_continues_pulsing_after_sand_king_dies() {
    // R3 Epicenter (KV: 20 pulses of 80 Magical over 6.0s, one every 0.3s from t=0.3s) on L1 Lion.
    // Every window boundary sits mid-way between pulses, so frame jitter cannot move a pulse across it.
    let (mut s, [sk, lion]) = TestServer::arena([
        Seat::rad(HeroId::SAND_KING)
            .level(18)
            .learn(Ab::EPICENTER, 3),
        Seat::dire(HeroId::LION)
            .east(300)
            .item(ItemId::HEART)
            .item("item_dagon_5"),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    let m_pre = s.checkpoint();
    s.hero(sk).cast(Ab::EPICENTER).until_cast();
    s.advance(1.0.s());
    // Control: the 3 pulses at t=0.3/0.6/0.9s hit Lion for 3 * 58 = 174 in both engines.
    s.observe_damage_since(m_pre, lion)
        .by_ability(Ab::EPICENTER)
        .assert_in(Interval::data(
            "Control: 3 pre-death Epicenter pulses = 3 * 58",
            174..=174,
        ));

    // Dagon 5 kills Sand King naturally at t~1.03s, before the t=1.2s pulse.
    s.set_hp(sk, 100);
    s.hero(lion).use_item_on("item_dagon_5", sk).until_cast();
    s.advance(50.ms());
    s.observe(sk).alive.assert_false();

    // From t~1.1s to t~6.6s (past the t=6.0s last pulse): live Dota 7029 keeps pulsing around the corpse
    // for all 17 remaining pulses at 56 each (vs 58 while alive) = 952.
    let m_dead = s.checkpoint();
    s.advance(5.5.s());
    s.observe_damage_since(m_dead, lion)
        .by_ability(Ab::EPICENTER)
        .assert_in(Interval::data(
            "17 post-death Epicenter pulses (t=1.2..=6.0s) = 17 * 56",
            952..=952,
        ));
}

#[test]
#[ignore = "pv3 RED: the slow of the Shard pulse lasts 3 s instead of 1.5: move speed after that \
            live 280, Rust 196"]
fn epicenter_shard_pulse_slows_for_a_second_and_a_half() {
    // The Shard pulses every `shard_interval` of 3 seconds without a cast, and such a pulse slows for
    // half of it: the enemy walks at full speed for the other half.
    let (mut s, [_sk, pudge]) = TestServer::arena([
        Seat::rad(HeroId::SAND_KING)
            .level(12)
            .learn(Ab::EPICENTER, 1)
            .shard()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE).east(300).held().no_auto_attack(),
    ])
    .build();
    s.wait_effect(pudge, Ef::EPICENTER_SLOW);
    s.advance(1.s());
    // Control: the pulse slows by the 30% of rank 1.
    s.observe(pudge).move_speed.assert_eq(fx(196));
    s.advance(1.s());
    s.observe(pudge).move_speed.assert_eq(fx(280));
}
