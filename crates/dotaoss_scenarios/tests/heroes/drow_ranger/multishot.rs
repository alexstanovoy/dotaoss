//! Section D: E — Multishot (`drow_ranger_multishot`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{drow_passive_vs_sven, fx};

#[test]
fn multishot_rank_sweep_mana_cd_waves_timeline_and_base_damage_only() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 70 / 85 / 100 / 115, CD = 24 / 21 / 18 / 15s, 3 waves over 1.75s,
    // arrow_damage_pct = 80 / 100 / 120 / 140% of base attack damage (ignores Sacred Relic +55 bonus!).
    // One arrow past Sven's 3 armor, of the least base damage (74) here and of the average (77.5)
    // live: `multishot_arrows_deal_the_average_of_the_base_damage`.
    for (rank, mana_cost, cd_s, least, average) in [
        (1u8, 70, 24u64, 50, 53),
        (2, 85, 21, 63, 66),
        (3, 100, 18, 75, 79),
        (4, 115, 15, 88, 92),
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
        s.advance(0.55.s());
        s.observe_damage_since(m, sven)
            .by_ability(Ab::MULTISHOT)
            .assert_in(Interval::data("Multishot wave 1 damage", least..=average));
        s.advance(0.65.s());
        s.observe_damage_since(m, sven)
            .by_ability(Ab::MULTISHOT)
            .assert_in(Interval::data(
                "Multishot waves 1+2 damage",
                (least * 2)..=(average * 2),
            ));
        s.advance(1.1.s());
        s.observe_damage_since(m, sven)
            .by_ability(Ab::MULTISHOT)
            .assert_in(Interval::data(
                "Multishot all 3 waves damage (Sacred Relic ignored)",
                (least * 3)..=(average * 3),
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
            "L20L+L25L: 5 waves at 165% of the least (1050) or the average (1075) base damage",
            1050..=1075,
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
        .assert_in(Interval::data("3 waves past Crimson Guard's block, of the least (195) or the average (204) base damage", 195..=204));
}

#[test]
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
            "BKB Lina: 3 arrows of the least (429) or the average (441) base damage, + 30 Frost",
            429..=441,
        ));
}

#[test]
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
            "Front Sven: 3 arrows of the least (264) or the average (276) base damage",
            264..=276,
        ));
    // Live Dota 7029: Pudge (13/6 armor) behind also takes one arrow per wave:
    // 3 * 1.4 * (74..81.74) * 100/113 = 275.0..303.8.
    s.observe_damage_since(m, behind)
        .by_ability(Ab::MULTISHOT)
        .assert_in(Interval::data(
            "Behind Pudge: 3 arrows of the least (276) or the average (291) base damage",
            276..=291,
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
        .assert_in(Interval::data("3 arrows of R1: 129 of the least base damage, live 138 of the average (`multishot_arrows_deal_the_average_of_the_base_damage`)", 129..=138));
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
    // Control: her speed at rest.
    s.observe(drow).move_speed.assert_eq(fx(310));
    s.hero(drow).cast_on(AbilityId::MULTISHOT, east(300));
    s.wait_for_effect(drow, EffectId::MULTISHOT_CHANNEL, 1.5.s());
    s.hero(drow).move_to(offset(0, 350));
    s.advance(200.ms());

    s.observe(drow)
        .has_effect(EffectId::MULTISHOT_CHANNEL)
        .assert_true();
    s.observe(drow).pos.assert_outside(ARENA, fx(1));
    s.observe(drow)
        .move_speed
        .assert_ratio(310 * 65, 100, "65% of 310");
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

    let (mut s, [drow, _]) = arena_all([
        Seat::rad(HeroId::DROW_RANGER)
            .at(ARENA)
            .learn(AbilityId::MULTISHOT, 1)
            .item("item_dust"),
        Seat::dire(HeroId::AXE).at(ARENA_EAST),
    ]);
    s.hero(drow).cast_on(AbilityId::MULTISHOT, ARENA_EAST);
    s.wait_for_effect(drow, EffectId::MULTISHOT_CHANNEL, 1.5.s());
    s.hero(drow).use_item("item_dust").until_cast_within(1.s());
    s.expect_effect(drow, EffectId::MULTISHOT_CHANNEL);
}

#[test]
#[ignore = "pv3 RED: Multishot takes the least base damage of Drow Ranger, live Dota 7029 its average: one arrow of 140% of 77.5 + 12 past 3 armor takes 107 HP live and 102 (140% of 74 + 12) in dotaoss"]
fn multishot_arrows_deal_the_average_of_the_base_damage() {
    // L7 Drow has 74..=81 base damage, 77.5 on average. An arrow of R4 deals 140% of that and of the
    // 12 of R1 Frost Arrows, and 125.3 * 100 / 118 = 106.2 past Sven's 3 armor: 107 whole HP.
    let (mut s, [drow, sven]) =
        drow_passive_vs_sven(7, &[(Ab::MULTISHOT, 4), (Ab::FROST_ARROWS, 1)], 400);
    s.hero(sven).item(ItemId::HEART);
    s.advance(100.ms());
    let mark = s.checkpoint();
    s.hero(drow)
        .cast_on(Ab::MULTISHOT, arena_east(400))
        .until_cast();
    s.advance(0.55.s());
    // Control: the first arrow has landed.
    s.observe(sven)
        .has_effect(Ef::FROST_ARROWS_SLOW)
        .assert_true();
    s.observe_damage_since(mark, sven)
        .by_ability(Ab::MULTISHOT)
        .assert_in(Interval::data(
            "one arrow: 140% of 77.5 + 12, past 3 armor, in whole HP",
            106..=107,
        ));
}

#[test]
fn silence_and_stun_cancel_channeling_multishot() {
    let (mut s, [drow, axe, lion]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER)
            .level(18)
            .skills(&[(Ab::FROST_ARROWS, 4), (Ab::MULTISHOT, 4)]),
        Seat::dire(HeroId::AXE)
            .east(400)
            .level(15)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .offset(400, 200)
            .level(10)
            .skills(&[(Ab::EARTH_SPIKE, 4)])
            .item("item_orchid"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Earth Spike mid-channel cancels remaining Multishot waves (only 2 waves fire before impact).
    let m_stun = s.checkpoint();
    s.hero(drow).cast_on(Ab::MULTISHOT, arena_east(400));
    s.advance(450.ms());
    s.hero(lion).cast_on(Ab::EARTH_SPIKE, drow).until_cast();
    s.advance(2.2.s());
    s.observe_damage_since(m_stun, axe)
        .by_ability(Ab::MULTISHOT)
        .assert_in(Interval::data(
            "Earth Spike cancels Multishot before wave 3",
            285..=320,
        ));

    // Wait for stun to end, then Orchid Silence at +0.45s immediately cancels Multishot after wave 1.
    s.advance(3.s());
    s.hero(drow).refresh_hero(true, true);
    let m_sil = s.checkpoint();
    s.hero(drow).cast_on(Ab::MULTISHOT, arena_east(400));
    s.advance(450.ms());
    s.hero(lion).use_item_on("item_orchid", drow).until_cast();
    s.advance(2.2.s());
    s.observe(drow).silenced.assert_true();
    s.observe_damage_since(m_sil, axe)
        .by_ability(Ab::MULTISHOT)
        .assert_in(Interval::data(
            "Orchid Silence cancels Multishot after wave 1",
            140..=165,
        ));
}
