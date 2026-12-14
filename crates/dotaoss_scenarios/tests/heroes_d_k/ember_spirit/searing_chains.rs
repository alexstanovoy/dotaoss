//! Section B: Q — Searing Chains (`ember_spirit_searing_chains`).

use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, offset};

use super::{ember_passive_vs_sven, sven_l1_magic};

#[test]
fn searing_chains_rank_sweep_mana_cd_duration_and_dot_timeline() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 80 / 90 / 100 / 110, CD = 13 / 12 / 11 / 10s, cast_point = 0, radius = 400, unit_count = 2.
    // Duration = 1.25 / 1.75 / 2.25 / 2.75s, DPS = 100, tick_interval = 0.5s (50 raw Magical / tick).
    // Check root timeline & total Magical damage on L1 Sven (27% MR -> 36.5 per 0.5s tick).
    for (rank, mana_cost, cd_s, dur_ms, min_raw, max_raw) in [
        (1u8, 80, 13u64, 1250u64, 100, 150),
        (2, 90, 12, 1750, 150, 200),
        (3, 100, 11, 2250, 200, 250),
        (4, 110, 10, 2750, 250, 300),
    ] {
        let (mut s, [ember, sven]) = ember_passive_vs_sven(7, &[(Ab::SEARING_CHAINS, rank)], 250);
        s.hero(ember).set_vitals(None, Some(200));
        s.hero(sven).item(ItemId::HEART);
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(ember).cast(Ab::SEARING_CHAINS).until_cast();
        s.observe(ember).mana.assert_in(Interval::data(
            "Searing Chains mana cost + regen",
            (200 - mana_cost - 1)..=(200 - mana_cost + 2),
        ));
        s.observe(ember)
            .ability(Ab::SEARING_CHAINS)
            .cooldown
            .assert_in(Interval::data(
                "Searing Chains CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));
        s.observe(sven).rooted.assert_true();

        // Still rooted 0.25s before end, cleared 0.3s after end!
        s.advance(Duration::from_millis(dur_ms - 250));
        s.observe(sven).rooted.assert_true();
        s.advance(550.ms());
        s.observe(sven).rooted.assert_false();
        s.observe_damage_since(m, sven)
            .by_ability(Ab::SEARING_CHAINS)
            .assert_in(Interval::data(
                "Searing Chains total Magical DoT on L1 Sven",
                (sven_l1_magic(min_raw) - 4)..=(sven_l1_magic(max_raw) + 4),
            ));
    }
}

#[test]
fn searing_chains_talents_l15l_duration_l20l_dps_kaya_dispel_sr_invis_and_gleipnir() {
    // 1. L15L TalentSlot(2) (+0.8s -> 3.55s at R4) + L20L TalentSlot(4) (+50 DPS -> 150 DPS = 75/tick)
    //    + Kaya (+6% spell amp) + skips invisible Nyx to chain both visible enemies!
    let (mut s, [ember, invis_nyx, vis1, vis2]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(20)
            .learn(Ab::SEARING_CHAINS, 4)
            .item("item_kaya"),
        Seat::dire(HeroId::NYX_ASSASSIN)
            .at(offset(ARENA_WEST, 200, -160))
            .level(6)
            .learn(Ab::VENDETTA, 1),
        Seat::dire(HeroId::SVEN)
            .at(offset(ARENA_WEST, 320, -40))
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .at(offset(ARENA_WEST, 320, -160))
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(ember).talent(TalentSlot(2)).talent(TalentSlot(4));
    s.hero(invis_nyx).cast(Ab::VENDETTA).until_cast();
    s.advance(150.ms());

    let m = s.checkpoint();
    s.hero(ember).cast(Ab::SEARING_CHAINS).until_cast();
    s.advance(100.ms());
    s.observe(invis_nyx).rooted.assert_false();
    s.observe(vis1).rooted.assert_true();
    s.observe(vis2).rooted.assert_true();

    // Still rooted at 3.2s (> base 2.75s, proves L15L +0.8s -> 3.55s!), cleared by 3.9s!
    s.advance(3.1.s());
    s.observe(vis1).rooted.assert_true();
    s.advance(0.7.s());
    s.observe(vis1).rooted.assert_false();
    s.observe_damage_since(m, invis_nyx)
        .by_ability(Ab::SEARING_CHAINS)
        .assert_eq(0);
    // 7 ticks of 75 raw * 1.06 (Kaya) * 0.73 = 406 Magical (6..7 ticks = 345..425)!
    s.observe_damage_since(m, vis1)
        .by_ability(Ab::SEARING_CHAINS)
        .assert_in(Interval::data(
            "L15L+L20L+Kaya Searing Chains total Magical dmg",
            340..=450,
        ));

    // 2. Basic dispel removes Searing Chains; SnY (16% SR) shortens 2.75s -> 2.31s;
    //    Gleipnir (+60 AoE -> 460u) chains enemy at east(435) missed without Gleipnir!
    let (mut s2, [ember2, sven2]) = ember_passive_vs_sven(7, &[(Ab::SEARING_CHAINS, 4)], 435);
    s2.hero(sven2)
        .item(ItemId::HEART)
        .item("item_sange_and_yasha");
    s2.advance(100.ms());

    // Outside 400u without Gleipnir: not chained!
    s2.hero(ember2).cast(Ab::SEARING_CHAINS).until_cast();
    s2.advance(100.ms());
    s2.observe(sven2).rooted.assert_false();

    // With Gleipnir (+60 AoE -> 460u): chains Sven at 435u, SnY shortens 2.75s -> 2.31s!
    s2.hero(ember2)
        .item("item_gungir")
        .refresh_hero(true, true)
        .cast(Ab::SEARING_CHAINS)
        .until_cast();
    s2.advance(100.ms());
    s2.observe(sven2).rooted.assert_true();
    s2.advance(1.9.s()); // 2.0s < 2.31s
    s2.observe(sven2).rooted.assert_true();
    s2.advance(0.55.s()); // 2.55s > 2.31s (< base 2.75s)
    s2.observe(sven2).rooted.assert_false();

    // Basic dispel clears Searing Chains immediately!
    s2.hero(ember2)
        .refresh_hero(true, true)
        .cast(Ab::SEARING_CHAINS)
        .until_cast();
    s2.advance(100.ms());
    s2.observe(sven2)
        .has_effect(Ef::SEARING_CHAINS)
        .assert_true();
    s2.hero(sven2).dispel(false, false);
    s2.advance(100.ms());
    s2.observe(sven2)
        .has_effect(Ef::SEARING_CHAINS)
        .assert_false();
    s2.observe(sven2).rooted.assert_false();
}

#[test]
#[ignore = "pv3 RED: cast_searing_chains filters out Debuff Immune (BKB) targets instead of selecting them for 60%-reduced Magical damage without rooting (live Dota 7029: ~80..115 reduced R4 dmg, dotaoss: 0)"]
fn searing_chains_hits_bkb_target_for_reduced_damage_without_rooting() {
    // Live Dota 7.42a build 7029: Searing Chains selects Debuff Immune (BKB) enemies inside 400u,
    // applying the debuff (dealing 60%-reduced Magical DoT) while NOT rooting them.
    // dotaoss's `cast_searing_chains` filters `!self.blocks_instant_effect(unit, false)` and skips
    // BKB targets entirely (0 damage).
    let (mut s, [ember, pudge]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(7)
            .learn(Ab::SEARING_CHAINS, 4),
        Seat::dire(HeroId::PUDGE)
            .east(250)
            .item("item_black_king_bar")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // In-test control: non-BKB Pudge is rooted and takes full R4 Magical DoT (5..6 ticks * 50 * 0.73 = ~183..219).
    let m_ctrl = s.checkpoint();
    s.hero(ember).cast(Ab::SEARING_CHAINS).until_cast();
    s.advance(100.ms());
    s.observe(pudge).rooted.assert_true();
    s.advance(3.2.s());
    s.observe_damage_since(m_ctrl, pudge)
        .by_ability(Ab::SEARING_CHAINS)
        .assert_in(Interval::data(
            "Control: non-BKB Pudge takes full R4 Searing Chains dmg",
            170..=240,
        ));

    // Under BKB (60% bonus MR): Pudge is NOT rooted, yet still selected and takes ~40% of normal Magical DoT (~73..95)!
    s.hero(ember).refresh_hero(true, true);
    s.hero(pudge)
        .refresh_hero(true, true)
        .use_item("item_black_king_bar")
        .until_cast();
    s.advance(100.ms());
    let m_bkb = s.checkpoint();
    s.hero(ember).cast(Ab::SEARING_CHAINS).until_cast();
    s.advance(100.ms());
    s.observe(pudge).rooted.assert_false();
    s.advance(3.2.s());
    s.observe_damage_since(m_bkb, pudge)
        .by_ability(Ab::SEARING_CHAINS)
        .assert_in(Interval::data(
            "BKB Pudge selected by Searing Chains for 60%-reduced Magical dmg (~73..105)",
            65..=115,
        ));
}
