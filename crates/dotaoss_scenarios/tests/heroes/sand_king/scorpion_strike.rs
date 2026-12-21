//! Section D: E — Stinger (`sandking_scorpion_strike`).

use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::fx;

#[test]
fn scorpion_strike_rank_sweep_mana_cd_outer_dmg_slow_caustic_true_strike_and_talents() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 35 / 40 / 45 / 50, CD = 15 / 12 / 9 / 6s,
    // radius = 230 / 250 / 270 / 290, inner_radius = 120 / 140 / 160 / 180 (+40% base attack dmg),
    // bonus attack_damage = 50 / 80 / 110 / 140 (+125 L25R TalentSlot::of::<7>()),
    // slow = 10 / 12 / 14 / 16% (+12% L10R TalentSlot::of::<1>()) for 5.0s, True Strike, applies Caustic!
    for (rank, mana_cost, cd_s, slow_pct) in [
        (1u8, 35, 15u64, 10),
        (2, 40, 12, 12),
        (3, 45, 9, 14),
        (4, 50, 6, 16),
    ] {
        // Place ranged Lion (290 MS, 0 block) at 215u from aim (strictly outside 180+24=204u R4 inner,
        // strictly inside 230+24=254u R1 outer across all 4 ranks!).
        let (mut s, [sk, outer_lion]) = TestServer::arena([
            Seat::rad(HeroId::SAND_KING)
                .level(7)
                .learn(Ab::SCORPION_STRIKE, rank),
            Seat::dire(HeroId::LION)
                .at(offset(ARENA_WEST, 150, 215))
                .item(ItemId::HEART),
        ])
        .passive()
        .build();
        s.hero(sk).set_vitals(None, Some(200));
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(sk)
            .cast_on(Ab::SCORPION_STRIKE, arena_east(150))
            .until_cast();
        s.observe(sk).mana.assert_in(Interval::data(
            "200 - Stinger mana",
            (200 - mana_cost)..=(200 - mana_cost + 2),
        ));
        s.observe(sk)
            .ability(Ab::SCORPION_STRIKE)
            .cooldown
            .assert_in(Interval::data(
                "Stinger CD",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));

        s.advance(100.ms());
        s.observe(outer_lion)
            .has_effect(Ef::SCORPION_STRIKE_SLOW)
            .assert_true();
        s.observe(outer_lion)
            .has_effect(Ef::CAUSTIC_FINALE_ORB)
            .assert_true();
        let exp_ms = 290 * (100 - slow_pct) / 100;
        s.observe(outer_lion).move_speed.assert_in(Interval::data(
            "Stinger slow MS on Lion (290 base)",
            fx(exp_ms - 2)..=fx(exp_ms + 2),
        ));

        // L7 SK white damage 63..=73 (KV 19..29 + floor(0.45 * 98) = 44) + bonus;
        // L1 Lion armor = 18 AGI / 6 = 3.0 -> phys mult = 1 / (1 + 0.06 * 3) = 50 / 59.
        // (Live Dota 7029 rolled R4 outer 173 in a batch-1 run, below the old 0.8696-mult window.)
        let bonus = 20 + i32::from(rank) * 30;
        let outer_lo = ((63 + bonus) * 50) / 59;
        let outer_hi = ((73 + bonus) * 50 + 58) / 59;
        s.observe_damage_since(m, outer_lion)
            .total()
            .assert_in(Interval::data(
                "Outer Stinger dmg = (63..=73 + bonus) * 50/59 full roll range",
                outer_lo..=outer_hi,
            ));
    }

    // True Strike hits through Windrun 100% evasion + L10R (+12% slow -> 28%) + L25R (+125 dmg -> +265)!
    // Place WR at 215u from aim (outer ring) so damage is independent of the inner +40% RED.
    let (mut s2, [sk2, wr]) = TestServer::arena([
        Seat::rad(HeroId::SAND_KING)
            .level(25)
            .learn(Ab::SCORPION_STRIKE, 4)
            .talent(TalentSlot::of::<1>()) // L10R +12% slow -> 28%
            .talent(TalentSlot::of::<7>()), // L25R +125 dmg -> +265
        Seat::dire(HeroId::WINDRUNNER)
            .at(offset(ARENA_WEST, 150, 215))
            .level(7)
            .learn(Ab::WINDRUN, 4)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s2.advance(100.ms());

    s2.hero(wr).cast(Ab::WINDRUN).until_cast();
    let m2 = s2.checkpoint();
    s2.hero(sk2)
        .cast_on(Ab::SCORPION_STRIKE, arena_east(150))
        .until_cast();
    s2.advance(100.ms());
    s2.observe(wr)
        .has_effect(Ef::SCORPION_STRIKE_SLOW)
        .assert_true();
    // L25 SK white 115..=125 (19..29 + floor(0.45 * 215) = 96) + 265 = 380..=390;
    // L7 WR armor = (20 + 6 * 2.1) / 6 = 5.433 -> mult 1 / 1.326 = 0.7541 -> 286.6..=294.1 dmg!
    s2.observe_damage_since(m2, wr)
        .total()
        .assert_in(Interval::data(
            "L25R Stinger True Strike outer hit through Windrun = (380..=390) / 1.326 full roll range",
            286..=295,
        ));
}

#[test]
#[ignore = "pv3 RED: Stinger inner +40% bonus multiplies only base attack damage, not the flat Stinger bonus (live Dota 7029: R4 inner act=199 in 2 runs, window 193..=206; dotaoss: 250)"]
fn scorpion_strike_inner_bonus_scales_only_base_attack_not_flat_bonus() {
    let (mut s, [sk, inner_lion, outer_lion]) = TestServer::arena([
        Seat::rad(HeroId::SAND_KING)
            .level(7)
            .learn(Ab::SCORPION_STRIKE, 4),
        Seat::dire(HeroId::LION).east(150).item(ItemId::HEART), // 0u from aim (inner)
        Seat::dire(HeroId::LION)
            .at(offset(ARENA_WEST, 150, 215))
            .item(ItemId::HEART), // 215u from aim (outer > 180+24=204u)
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(sk)
        .cast_on(Ab::SCORPION_STRIKE, arena_east(150))
        .until_cast();
    s.advance(100.ms());

    // Control: outer target takes (63..=73 + 140) * 50/59 (L1 Lion armor 3.0) = 172..=181 in both engines!
    s.observe_damage_since(m, outer_lion)
        .total()
        .assert_in(Interval::data(
            "Control: outer R4 Stinger dmg = (203..=213) * 50/59 full roll range",
            172..=181,
        ));
    // Inner target on live Dota 7029 takes ((63..=73) * 1.4 + 140) * 50/59 = 193.4..=205.3 (act=199 in 2 runs);
    // dotaoss scales the flat +140 bonus too: (68 + 140) * 1.4 * 50/59 = 247..=253 (got 250)!
    s.observe_damage_since(m, inner_lion)
        .total()
        .assert_in(Interval::data(
            "Inner R4 Stinger = ((63..=73) * 1.4 + 140) * 50/59 full roll range",
            193..=206,
        ));
}

#[test]
#[ignore = "pv3 RED: Stinger's 5.0s slow ignores status resistance (live Dota 7029: still slowed at 4.6s on a 16% SR Sange and Yasha Lion; dotaoss shortens it to 4.2s: false)"]
fn scorpion_strike_slow_duration_ignores_status_resistance() {
    // Stinger debuff_duration 5.0s; Sange and Yasha 16% status resistance would shorten it to 4.2s.
    let (mut s, [sk, lion]) = TestServer::arena([
        Seat::rad(HeroId::SAND_KING)
            .level(7)
            .learn(Ab::SCORPION_STRIKE, 1),
        Seat::dire(HeroId::LION)
            .at(offset(ARENA_WEST, 150, 215))
            .item(ItemId::HEART)
            .item("item_sange_and_yasha"),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(sk)
        .cast_on(Ab::SCORPION_STRIKE, arena_east(150))
        .until_cast();
    // Control at 3.9s (< 4.2s): slowed in both engines.
    s.advance(3.9.s());
    s.observe(lion)
        .has_effect(Ef::SCORPION_STRIKE_SLOW)
        .assert_true();
    // At 4.6s (> 4.2s, < 5.0s): live Dota 7029 keeps the slow; dotaoss already expired it.
    s.advance(0.7.s());
    s.observe(lion)
        .has_effect(Ef::SCORPION_STRIKE_SLOW)
        .assert_true();
    // Control at 5.3s (> 5.0s): expired in both engines.
    s.advance(0.7.s());
    s.observe(lion)
        .has_effect(Ef::SCORPION_STRIKE_SLOW)
        .assert_false();
}
