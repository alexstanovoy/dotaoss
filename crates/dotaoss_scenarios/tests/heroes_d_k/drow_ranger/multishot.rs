//! Section D: E — Multishot (`drow_ranger_multishot`).

use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{drow_passive_vs_sven, fx};

#[test]
fn multishot_rank_sweep_mana_cd_waves_timeline_and_base_damage_only() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 70 / 85 / 100 / 115, CD = 24 / 21 / 18 / 15s, 3 waves over 1.75s,
    // arrow_damage_pct = 80 / 100 / 120 / 140% of base attack damage (ignores Sacred Relic +55 bonus!).
    for (rank, mana_cost, cd_s, pct) in [
        (1u8, 70, 24u64, 80),
        (2, 85, 21, 100),
        (3, 100, 18, 120),
        (4, 115, 15, 140),
    ] {
        let (mut s, [drow, sven]) = drow_passive_vs_sven(7, &[(Ab::MULTISHOT, rank)], 400);
        s.hero(drow).item("item_relic").set_vitals(None, Some(200));
        s.hero(sven).item(ItemId::HEART);
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(drow)
            .cast_on(Ab::MULTISHOT, arena_east(400))
            .until_cast();
        s.observe(drow).mana.assert_in(Interval::data(
            "Multishot mana cost + regen",
            (200 - mana_cost - 1)..=(200 - mana_cost + 2),
        ));
        s.observe(drow)
            .ability(Ab::MULTISHOT)
            .cooldown
            .assert_in(Interval::data(
                "Multishot CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));

        // 3-wave timeline: wave 1 hits by 0.55s, wave 2 by 1.2s, wave 3 by 2.2s!
        let one_lo = 70 * pct * 82 / 10_000;
        let one_hi = 82 * pct * 87 / 10_000;
        s.advance(0.55.s());
        s.observe_damage_since(m, sven)
            .by_ability(Ab::MULTISHOT)
            .assert_in(Interval::data("Multishot wave 1 damage", one_lo..=one_hi));
        s.advance(0.65.s());
        s.observe_damage_since(m, sven)
            .by_ability(Ab::MULTISHOT)
            .assert_in(Interval::data(
                "Multishot waves 1+2 damage",
                (one_lo * 2)..=(one_hi * 2),
            ));
        s.advance(1.1.s());
        s.observe_damage_since(m, sven)
            .by_ability(Ab::MULTISHOT)
            .assert_in(Interval::data(
                "Multishot all 3 waves damage (Sacred Relic ignored)",
                (one_lo * 3)..=(one_hi * 3),
            ));
    }
}

#[test]
fn multishot_movespeed_talents_and_bypass_block() {
    // 1. Multishot non-channeling -35% MS + L10L (+1 arrow) + L15L (-6s CD -> 9s)
    //    + L20L (+25% dmg -> 165%) + L25L (+2 waves -> 5 waves)!
    let (mut s, [drow, sven]) = drow_passive_vs_sven(25, &[(Ab::MULTISHOT, 4)], 400);
    s.hero(drow)
        .talent(TalentSlot(0))
        .talent(TalentSlot(2))
        .talent(TalentSlot(4))
        .talent(TalentSlot(6));
    s.hero(sven).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(drow)
        .cast_on(Ab::MULTISHOT, arena_east(400))
        .until_cast();
    s.observe(drow)
        .ability(Ab::MULTISHOT)
        .cooldown
        .assert_in(Interval::data("L15L R4 Multishot CD = 9s", 8.s()..=9.s()));
    s.advance(0.2.s());
    s.observe(drow)
        .has_effect(Ef::MULTISHOT_CHANNEL)
        .assert_true();
    s.observe(drow).move_speed.assert_in(Interval::data(
        "Multishot -35% MS (310 * 0.65 = 201.5)",
        fx(199)..=fx(204),
    ));
    s.advance(2.3.s());
    s.observe_damage_since(m, sven)
        .by_ability(Ab::MULTISHOT)
        .assert_in(Interval::data(
            "L20L+L25L 5 waves at 165% Multishot dmg (~1070)",
            940..=1200,
        ));

    // 2. Multishot bypasses physical damage block (Crimson Guard active blocks 75/hit, ignored by Multishot)!
    let (mut s2, [drow2, sven2]) = drow_passive_vs_sven(7, &[(Ab::MULTISHOT, 4)], 400);
    s2.hero(sven2)
        .item("item_crimson_guard")
        .item(ItemId::HEART);
    s2.hero(sven2).use_item("item_crimson_guard").until_cast();
    s2.advance(100.ms());

    let m2 = s2.checkpoint();
    s2.hero(drow2)
        .cast_on(Ab::MULTISHOT, arena_east(400))
        .until_cast();
    s2.advance(2.3.s());
    s2.observe_damage_since(m2, sven2)
        .by_ability(Ab::MULTISHOT)
        .assert_in(Interval::data(
            "Multishot bypasses Crimson Guard damage block (~214)",
            180..=260,
        ));
}

#[test]
#[ignore = "pv3 RED: Multishot skips Frost Arrows bonus damage on BKB target (live Dota 7029: 385..465, dotaoss: 324)"]
fn multishot_frost_arrows_bonus_damage_pierces_bkb() {
    // Probe live Dota 7029 vs dotaoss on R4 Multishot + R4 Frost Arrows against BKB target!
    // Pass 1 observed BKB Sven taking 453 dmg in live Dota 7029 vs ~342 in dotaoss!
    // Check both normal target and BKB target (ranged L1 Lina, armor 23/6 = 3.833 -> keep 0.813).
    // L12 Drow base dmg ~95.5; 3 arrows * 95.5 * 1.40 * 0.813 = 326 without Frost bonus;
    // + 3 * 30 * 0.813 = +73 -> 399 (or if 140% scales Frost too -> 429)!
    let (mut s, [drow, normal_lina, bkb_lina]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER)
            .level(12)
            .skills(&[(Ab::FROST_ARROWS, 4), (Ab::MULTISHOT, 4)]),
        Seat::dire(HeroId::LINA)
            .at(offset(ARENA_WEST, 400, 90))
            .item(ItemId::HEART),
        Seat::dire(HeroId::LINA)
            .at(offset(ARENA_WEST, 400, -90))
            .item(ItemId::HEART)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();
    s.hero(bkb_lina)
        .use_item("item_black_king_bar")
        .until_cast();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(drow)
        .cast_on(Ab::MULTISHOT, arena_east(400))
        .until_cast();
    s.advance(2.3.s());
    // Control: normal Lina takes Frost Arrows + Multishot (check exact range) and BKB Lina stays at 290 MS!
    s.observe(bkb_lina).move_speed.assert_eq(fx(290));
    s.observe_damage_since(m, normal_lina)
        .assert_in(Interval::data(
            "Normal Lina R4 Multishot + R4 Frost Arrows",
            385..=465,
        ));
    // Assert BKB Lina ALSO takes Frost Arrows bonus damage (> 385) to verify live Dota 7029 vs dotaoss!
    s.observe_damage_since(m, bkb_lina)
        .by_ability(Ab::MULTISHOT)
        .assert_in(Interval::data(
            "BKB Lina R4 Multishot + R4 Frost Arrows (live Dota probe)",
            385..=465,
        ));
}

#[test]
#[ignore = "pv3 RED: Multishot 2nd inner fan arrow stops on already-hit front target instead of passing through (live Dota 7029: ~291 behind, dotaoss: 0)"]
fn multishot_fan_arrow_bypasses_already_hit_front_target() {
    // Pass 1 found: with front Sven at east(300) and behind Pudge at east(550),
    // live Dota 7029 dealt 291 Multishot dmg to Pudge behind Sven (the 2nd inner fan arrow does NOT stop
    // on Sven because Sven was already hit by the 1st arrow in the same wave's dedup set!),
    // whereas dotaoss stopped all overlapping arrows on Sven (`behind` took 0).
    let (mut s, [drow, front, behind]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER)
            .level(7)
            .learn(Ab::MULTISHOT, 4),
        Seat::dire(HeroId::SVEN).east(300).item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE).east(550).item(ItemId::HEART),
    ])
    .passive()
    .build();
    let m = s.checkpoint();
    s.hero(drow)
        .cast_on(Ab::MULTISHOT, arena_east(550))
        .until_cast();
    s.advance(2.3.s());
    // Control: front Sven takes 3 arrows (~267) in both engines.
    s.observe_damage_since(m, front)
        .by_ability(Ab::MULTISHOT)
        .assert_in(Interval::data(
            "Front Sven takes 3 Multishot arrows",
            240..=340,
        ));
    // Live Dota 7029: 2nd inner fan arrow bypasses already-hit Sven and hits behind Pudge (~291); dotaoss: 0.
    s.observe_damage_since(m, behind)
        .by_ability(Ab::MULTISHOT)
        .assert_in(Interval::data(
            "Behind Pudge hit by 2nd inner fan arrow",
            240..=340,
        ));
}
