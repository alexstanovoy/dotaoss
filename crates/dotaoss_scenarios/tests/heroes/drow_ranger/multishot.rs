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
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<4>())
        .talent(TalentSlot::of::<6>());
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
#[ignore = "pv3 RED: Multishot drops the Frost Arrows bonus on BKB targets (live Dota 7029: BKB Lina 441 = unprotected Lina 441, dotaoss: 324 vs 399)"]
fn multishot_frost_arrows_bonus_damage_pierces_bkb() {
    // Live Dota 7029: each R4 arrow deals 140% of (rolled base damage + 30 Frost Arrows bonus) to BKB
    // and unprotected L1 Lina alike (both took 441: shared roll per wave), only the slow is blocked.
    // L12 Drow base damage 93..100.86 -> 3 arrows * 1.4 * (93..100.86 + 30) * 100/123 = 420.0..446.8.
    // dotaoss skips the Frost Arrows bonus on the BKB target (324) and, on the unprotected one, does
    // not scale it by arrow_damage_pct either (399), so this also needs that fix to turn green.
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
    // Control: Frost Arrows slows the unprotected Lina, while BKB Lina stays at 290 MS (both engines).
    s.observe(normal_lina)
        .has_effect(Ef::FROST_ARROWS_SLOW)
        .assert_true();
    s.observe(bkb_lina).move_speed.assert_eq(fx(290));
    s.observe_damage_since(m, bkb_lina)
        .by_ability(Ab::MULTISHOT)
        .assert_in(Interval::data(
            "BKB Lina: 3 arrows * 140% * (93..100.86 base + 30 Frost) * 100/123",
            420..=447,
        ));
}

#[test]
#[ignore = "pv3 RED: Multishot 2nd inner fan arrow stops on already-hit front target instead of passing through (live Dota 7029: 291 behind, dotaoss: 0)"]
fn multishot_fan_arrow_bypasses_already_hit_front_target() {
    // Live Dota 7029: with front Sven at east(300) and Pudge behind at east(550), every wave's 2nd
    // inner fan arrow passes the already-hit Sven (wave dedup set) and hits Pudge (291);
    // dotaoss stops all overlapping arrows on Sven (Pudge takes 0).
    // L7 Drow base damage 74..81.74 (captured 74..80 + fractional Precision Aura AGI), R4 = 140%.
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
    // Control: front Sven (3 armor) takes one arrow per wave in both engines:
    // 3 * 1.4 * (74..81.74) * 100/118 = 263.4..290.9.
    s.observe_damage_since(m, front)
        .by_ability(Ab::MULTISHOT)
        .assert_in(Interval::data(
            "Front Sven: 3 arrows * 140% * (74..81.74) * 100/118",
            263..=291,
        ));
    // Live Dota 7029: Pudge (13/6 armor) behind also takes one arrow per wave:
    // 3 * 1.4 * (74..81.74) * 100/113 = 275.0..303.8.
    s.observe_damage_since(m, behind)
        .by_ability(Ab::MULTISHOT)
        .assert_in(Interval::data(
            "Behind Pudge: 3 arrows * 140% * (74..81.74) * 100/113",
            275..=304,
        ));
}

#[test]
fn multishot_channels_and_lands_arrows_without_attacks() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [drow, sven]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER)
            .level(4)
            .learn(Ab::MULTISHOT, 1)
            .facing(arena_east(500))
            .passive(),
        Seat::dire(HeroId::SVEN).east(500).passive(),
    ])
    .build();
    s.hero(drow)
        .cast_on(Ab::MULTISHOT, arena_east(500))
        .until_cast();
    let cast = s.checkpoint();
    s.advance(500.ms());
    s.observe(drow)
        .has_effect(dotaoss_proto::EffectId::MULTISHOT_CHANNEL)
        .assert_true();
    s.advance(1.s());
    s.observe_damage_since(cast, sven)
        .by_ability(Ab::MULTISHOT)
        .assert_gt(0);
    s.observe_damage_since(cast, sven).by_attack().assert_eq(0);
}

#[test]
fn drow_multishot_allows_movement_at_sixty_five_percent_speed() {
    use dotaoss_proto::AbilityId;
    use dotaoss_proto::EffectId;
    use dotaoss_proto::HeroId;
    use dotaoss_scenarios::helpers::arena_all;
    use dotaoss_testkit::ARENA_EAST;
    use dotaoss_testkit::ARENA_WEST as ARENA;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::arena_east as east;
    use dotaoss_testkit::arena_offset as offset;

    let (mut s, [drow, _]) = arena_all([
        Seat::rad(HeroId::DROW_RANGER)
            .at(ARENA)
            .learn(AbilityId::MULTISHOT, 1),
        Seat::dire(HeroId::AXE).at(ARENA_EAST),
    ]);
    let (origin, base_speed) = (s.view(drow).pos, s.view(drow).move_speed);
    s.hero(drow).cast_on(AbilityId::MULTISHOT, east(300));
    s.wait_for_effect(drow, EffectId::MULTISHOT_CHANNEL, 1.5.s());
    s.hero(drow).move_to(offset(0, 350));
    s.advance(200.ms());

    let snap = s.view(drow);
    assert!(snap.has_effect(EffectId::MULTISHOT_CHANNEL) && snap.pos != origin);
    assert_eq!(snap.move_speed, base_speed.scale_pct(65));
}

#[test]
fn drow_multishot_allows_dust_without_canceling_later_waves() {
    use dotaoss_proto::AbilityId;
    use dotaoss_proto::EffectId;
    use dotaoss_proto::HeroId;
    use dotaoss_scenarios::helpers::arena_all;
    use dotaoss_testkit::ARENA_EAST;
    use dotaoss_testkit::ARENA_WEST as ARENA;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;

    let (mut s, [drow, axe]) = arena_all([
        Seat::rad(HeroId::DROW_RANGER)
            .at(ARENA)
            .learn(AbilityId::MULTISHOT, 1)
            .item("item_dust"),
        Seat::dire(HeroId::AXE).at(ARENA_EAST),
    ]);
    let aim = s.view(axe).pos;
    s.hero(drow).cast_on(AbilityId::MULTISHOT, aim);
    s.wait_for_effect(drow, EffectId::MULTISHOT_CHANNEL, 1.5.s());
    s.hero(drow).use_item("item_dust").until_cast_within(1.s());
    s.expect_effect(drow, EffectId::MULTISHOT_CHANNEL);
}
