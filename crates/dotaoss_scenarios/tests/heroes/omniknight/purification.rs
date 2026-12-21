//! Section B: Q — Purification (`omniknight_purification`).

use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot, Team};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, offset};

use super::{fx, omni_passive_vs_pudge};

#[test]
fn purification_rank_sweep_mana_cd_heal_pure_bkb_gleipnir_l20l_l25r_and_locket() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 90 / 105 / 120 / 135, CD = 15 / 14 / 13 / 12s (-3s L20L TalentSlot::of::<4>() -> 9s),
    // cast_point = 0.2s, range = 700, radius = 260 (+60 Gleipnir -> 320),
    // heal & Pure AoE dmg = 90 / 160 / 230 / 300 (+160 L25R TalentSlot::of::<7>() -> 460), pierces BKB!
    for (rank, mana_cost, cd_s, amount) in [
        (1u8, 90, 15u64, 90),
        (2, 105, 14, 160),
        (3, 120, 13, 230),
        (4, 135, 12, 300),
    ] {
        let (mut s, [omni, pudge]) = omni_passive_vs_pudge(7, &[(Ab::PURIFICATION, rank)], 200);
        s.hero(omni).set_vitals(Some(200), Some(300));
        s.hero(pudge)
            .item(ItemId::HEART)
            .item("item_black_king_bar");
        s.hero(pudge).use_item("item_black_king_bar").until_cast();
        s.advance(100.ms());

        let hp0 = s.observe(omni).hp;
        let m = s.checkpoint();
        s.hero(omni).cast_on(Ab::PURIFICATION, omni).until_cast();
        s.observe(omni).mana.assert_in(Interval::data(
            "300 - mana_cost + 0.2s regen",
            (300 - mana_cost)..=(300 - mana_cost + 2),
        ));
        s.observe(omni)
            .ability(Ab::PURIFICATION)
            .cooldown
            .assert_in(Interval::data(
                "Purification CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));
        // Heals self by `amount` and deals exact `amount` Pure damage through BKB!
        (s.observe(omni).hp - hp0).assert_in(Interval::data(
            "Purification heal + 0.2s regen",
            amount..=(amount + 3),
        ));
        s.observe_damage_since(m, pudge)
            .by_ability(Ab::PURIFICATION)
            .assert_eq(amount);
    }

    // L20L (-3s CD -> 9s), L25R (+160 -> 460), Holy Locket (+10% heal -> 506), Gleipnir (+60 -> 320u radius)!
    let (mut s2, [o2, p2]) = omni_passive_vs_pudge(25, &[(Ab::PURIFICATION, 4)], 310);
    s2.hero(o2)
        .talent(TalentSlot::of::<4>())
        .talent(TalentSlot::of::<7>())
        .item(ItemId::HOLY_LOCKET)
        .set_vitals(Some(200), None);
    s2.hero(p2).item(ItemId::HEART);
    s2.advance(100.ms());

    // Bare 260 + 24 = 284 misses Pudge at 310u!
    let m1 = s2.checkpoint();
    s2.hero(o2).cast_on(Ab::PURIFICATION, o2).until_cast();
    s2.observe(o2)
        .ability(Ab::PURIFICATION)
        .cooldown
        .assert_in(Interval::data("L20L Purification CD = 9s", 8.s()..=9.s()));
    s2.observe_damage_since(m1, p2)
        .by_ability(Ab::PURIFICATION)
        .assert_eq(0);

    // With Gleipnir (320 + 24 = 344), hits Pudge at 310u for 460 Pure and heals Omni by 460 * 1.10 = 506!
    s2.hero(o2)
        .item("item_gungir")
        .refresh_hero(true, true)
        .set_vitals(Some(200), None);
    s2.advance(100.ms());
    let hp0 = s2.observe(o2).hp;
    let m2 = s2.checkpoint();
    s2.hero(o2).cast_on(Ab::PURIFICATION, o2).until_cast();
    (s2.observe(o2).hp - hp0).assert_in(Interval::data(
        "L25R + Holy Locket heal = 506 + regen",
        504..=512,
    ));
    s2.observe_damage_since(m2, p2)
        .by_ability(Ab::PURIFICATION)
        .assert_eq(460);

    // Friendly-only: targeting enemy rejects! (hard-stopping check last!)
    s2.hero(o2).refresh_hero(true, true);
    s2.hero(o2)
        .try_cast_on(Ab::PURIFICATION, p2)
        .expect_any_rejected();
}

#[test]
#[ignore = "pv3 RED: Shard Purification 3.0s recast updates Kaya spell amp dynamically on drop in live Dota 7029 (act=195 Pure), dotaoss snapshots Kaya at initial cast (got 207)"]
fn purification_shard_recast_updates_kaya_dynamically() {
    // Shard: 3.0s delayed recast at 65% effectiveness (R4 300 -> 195 Pure; with Kaya +6% -> 318 / 206.7)!
    // Probe: drop Kaya after initial cast -> does the 3.0s Shard recast update dynamically (195) or snapshot (207)?
    let (mut s, [omni, pudge]) = omni_passive_vs_pudge(7, &[(Ab::PURIFICATION, 4)], 180);
    s.hero(omni).shard().item("item_kaya");
    s.hero(pudge).item(ItemId::HEART);
    s.advance(100.ms());

    let m0 = s.checkpoint();
    s.hero(omni).cast_on(Ab::PURIFICATION, omni).until_cast();
    // Initial cast with Kaya (+6%): 300 * 1.06 = 318 Pure!
    s.observe_damage_since(m0, pudge)
        .by_ability(Ab::PURIFICATION)
        .assert_in(Interval::data(
            "Initial R4 Purification with Kaya = 300 * 1.06 = 318",
            318..=318,
        ));
    s.observe(omni)
        .has_effect(Ef::PURIFICATION_RECAST)
        .assert_true();

    // Drop Kaya adjacent, wait for the 3.0s Shard recast:
    // Dynamic -> 195; snapshotted -> 206..207!
    s.hero(omni)
        .drop_item("item_kaya", offset(ARENA_WEST, 40, 0));
    s.advance(0.5.s());
    let m_recast = s.checkpoint();
    s.advance(2.8.s());
    s.observe(omni)
        .has_effect(Ef::PURIFICATION_RECAST)
        .assert_false();
    s.observe_damage_since(m_recast, pudge)
        .by_ability(Ab::PURIFICATION)
        .assert_in(Interval::data(
            "Shard recast 65% Pure = 300 * 0.65 = 195 (snapshotted Kaya gives 207)",
            195..=195,
        ));
}

#[test]
fn purification_shard_recast_ally_fires_after_omniknight_dies() {
    // Probe: cast Shard Purification on ally Sven, then Omniknight dies before 3.0s ->
    // does the pending Shard recast on Sven still fire at 3.0s?
    let (mut s, [omni, sven, pudge]) = TestServer::arena([
        Seat::rad(HeroId::OMNIKNIGHT)
            .level(7)
            .learn(Ab::PURIFICATION, 4)
            .shard(),
        Seat::rad(HeroId::SVEN).east(200),
        Seat::dire(HeroId::PUDGE).east(350).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(omni).cast_on(Ab::PURIFICATION, sven).until_cast();
    s.observe(sven)
        .has_effect(Ef::PURIFICATION_RECAST)
        .assert_true();

    // Kill Omniknight at t=0.5s; verify recast still lands around Sven at t=3.0s!
    s.advance(0.5.s());
    s.hero(omni).suicide();
    s.wait_death(omni);
    let m = s.checkpoint();
    s.advance(2.8.s());
    s.observe_damage_since(m, pudge)
        .by_ability(Ab::PURIFICATION)
        .assert_eq(195);
}

#[test]
#[ignore = "pv3 RED: ordering self-cast Purification mid-TP Scroll completes TP and defers cast at fountain in live Dota 7029 (outside=true, cd=11.6s), dotaoss cancels TP and casts immediately (pos=ARENA_WEST, cd=9.0s)"]
fn omniknight_purification_during_tp_scroll_completes_tp_and_defers_cast() {
    let (mut s, [omni, _pudge]) = omni_passive_vs_pudge(7, &[(Ab::PURIFICATION, 4)], 450);
    s.hero(omni)
        .item("item_tpscroll")
        .refresh_hero(true, true)
        .set_vitals(None, Some(300));
    s.advance(100.ms());

    // In-test control: TP Scroll starts channeling cleanly at ARENA_WEST spending 75 mana.
    s.hero(omni).use_item_on(
        "item_tpscroll",
        dotaoss_scenarios::helpers::fountain(Team::Radiant),
    );
    s.advance(0.6.s());
    s.observe(omni).pos.assert_eq(ARENA_WEST);
    s.observe(omni)
        .mana
        .assert_in(Interval::data("TP Scroll spent 75 mana", 225..=229));

    // Ordering self-cast Purification mid-TP completes TP to Radiant fountain and then casts it there!
    s.hero(omni)
        .try_cast_on(Ab::PURIFICATION, omni)
        .allow_rejected();
    s.advance(3.2.s());
    s.observe(omni).pos.assert_outside(ARENA_WEST, fx(1000));
    s.observe(omni)
        .ability(Ab::PURIFICATION)
        .cooldown
        .assert_in(Interval::data(
            "Deferred Purification cast after TP: live 11.6s in 2 runs, +-1 0.1s CD read step",
            11.5.s()..=11.7.s(),
        ));
}
