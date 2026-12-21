//! Section C: E — Hammer of Purity (`omniknight_hammer_of_purity`).

use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer};

use super::{fx, omni_passive_vs_pudge};

#[test]
fn hammer_of_purity_rank_sweep_cd_pure_white_only_l10l_l15r_l25l_heal_and_break() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 0, CD = 13 / 10 / 7 / 4s (-0.5s L15R TalentSlot::of::<3>() -> 3.5s),
    // Pure dmg = flat (25/45/65/85) + (30/50/70/90)% (+75% L25L TalentSlot::of::<6>() -> 165%) of white base dmg
    // (dotaoss uses white min 80 while live Dota 7029 rolls full white range 80..90 — pinned by
    // `hammer_of_purity_uses_white_damage_above_minimum`), ignores green item bonus dmg (`item_relic` +55),
    // DOES scale with L10L +30 white base dmg, heals 40% of total (physical + pure) over 4 ticks,
    // pierces BKB, suppressed by Break!
    // (Note: dotaoss maps `Ef::HAMMER_OF_PURITY_HEAL` to `modifier_omniknight_hammer_of_purity_heal`
    // while live Dota 7029 uses `modifier_omniknight_healing_hammer`, so verify the gameplay heal!)
    for (rank, cd_s, flat, pct) in [
        (1u8, 13u64, 25, 30),
        (2, 10, 45, 50),
        (3, 7, 65, 70),
        (4, 4, 85, 90),
    ] {
        let (mut s, [omni, pudge]) =
            omni_passive_vs_pudge(10, &[(Ab::HAMMER_OF_PURITY, rank)], 150);
        s.hero(omni).set_vitals(Some(300), None);
        s.hero(pudge)
            .item(ItemId::HEART)
            .item("item_black_king_bar");
        s.hero(pudge).use_item("item_black_king_bar").until_cast();
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(omni)
            .cast_on(Ab::HAMMER_OF_PURITY, pudge)
            .until_cast();
        s.advance(600.ms());
        s.observe(omni)
            .ability(Ab::HAMMER_OF_PURITY)
            .cooldown
            .assert_in(Interval::data(
                "Hammer of Purity CD",
                Duration::from_millis(cd_s * 1000 - 1000)..=Duration::from_secs(cd_s),
            ));
        // L10 white range 80..90: flat + 80*pct/100 .. flat + 90*pct/100 (min-only gap pinned in RED).
        let exp_min = flat + (80 * pct) / 100;
        let exp_max = flat + (90 * pct + 99) / 100;
        s.observe_damage_since(m, pudge)
            .by_ability(Ab::HAMMER_OF_PURITY)
            .assert_in(Interval::data(
                "Hammer Pure dmg through BKB (white min..max roll)",
                exp_min..=exp_max,
            ));
    }

    // L10L (+30 white base) + L15R (-0.5s -> 3.5s CD) + L25L (+75% -> 165%) + Relic (+55 green ignored) + 4-tick heal!
    let (mut s2, [o2, p2]) = omni_passive_vs_pudge(25, &[(Ab::HAMMER_OF_PURITY, 4)], 150);
    s2.hero(o2)
        .talent(TalentSlot::of::<0>()) // L10L +30 white base
        .talent(TalentSlot::of::<3>()) // L15R -0.5s CD -> 3.5s
        .talent(TalentSlot::of::<6>()) // L25L +75% -> 165%
        .item("item_relic") // +55 green bonus dmg -> must NOT scale Hammer Pure dmg!
        .set_vitals(Some(400), None);
    s2.hero(p2).item(ItemId::HEART);
    s2.advance(100.ms());

    // L25 white range 157..167 -> 85 + 157*1.65 = 344 .. 85 + 167*1.65 = 361 (with +55 Relic would be ~435..452!).
    let hp0 = s2.observe(o2).hp;
    let m2 = s2.checkpoint();
    s2.hero(o2).cast_on(Ab::HAMMER_OF_PURITY, p2).until_cast();
    s2.advance(600.ms());
    s2.observe(o2)
        .ability(Ab::HAMMER_OF_PURITY)
        .cooldown
        .assert_in(Interval::data("L15R Hammer CD = 3.5s", 2.5.s()..=3.5.s()));
    s2.observe_damage_since(m2, p2)
        .by_ability(Ab::HAMMER_OF_PURITY)
        .assert_in(Interval::data(
            "L10L+L25L Hammer Pure (white 157..167, ignores Relic +55 green)",
            344..=361,
        ));
    // Wait out 4.0s heal HoT (heals 40% of physical + pure > 180 HP):
    s2.advance(4.2.s());
    (s2.observe(o2).hp - hp0).assert_in(Interval::data(
        "4-tick Hammer HoT heals 40% of total damage + regen",
        180..=360,
    ));

    // Break suppresses Hammer autocast!
    s2.hero(o2).refresh_hero(true, true);
    s2.hero(o2).toggle_auto(Ab::HAMMER_OF_PURITY);
    s2.hero(o2).break_passives(4.s());
    s2.advance(100.ms());
    let m_brk = s2.checkpoint();
    s2.hero(o2).attack(p2).until_hit().hold();
    s2.observe_damage_since(m_brk, p2)
        .by_ability(Ab::HAMMER_OF_PURITY)
        .assert_eq(0);
}

#[test]
#[ignore = "pv3 RED: Hammer of Purity Pure damage rolls across the full white damage range (KV 31..41 + STR) instead of pinning the minimum (live Dota 7029: 3-cast L25+L10L+L25L sum act=1060 and 1046 in 2 runs; dotaoss: always 3 * 344 = 1032)"]
fn hammer_of_purity_uses_full_white_damage_range_not_minimum() {
    // 3 casts of L25+L10L+L25L R4 Hammer (white 157..167 -> 344..361):
    // In dotaoss all 3 always equal exact min 344 (sum = 1032); in live Dota 7029 the sum averages ~1057.
    let (mut s, [omni, pudge]) = omni_passive_vs_pudge(25, &[(Ab::HAMMER_OF_PURITY, 4)], 150);
    s.hero(omni)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<6>());
    s.hero(pudge).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());

    // In-test control: L25+L10L Omniknight average white attack_damage is 162 in both engines.
    s.observe(omni).attack_damage.assert_eq(162);

    let m = s.checkpoint();
    for _ in 0..3 {
        s.hero(omni)
            .refresh_hero(true, true)
            .cast_on(Ab::HAMMER_OF_PURITY, pudge)
            .until_cast();
        s.advance(600.ms());
    }
    // Live Dota 7029 sums 3 independent white rolls (11 values each, per-cast 344..=361; live 1060 and 1046
    // in 2 runs); dotaoss always gives 3 * 344 = 1032. The window starts just above 1032, so live fails
    // only when all n = 3 rolls hit the minimum: p = (1/11)^3 = 0.075% (beyond 3 sigma).
    s.observe_damage_since(m, pudge)
        .by_ability(Ab::HAMMER_OF_PURITY)
        .assert_in(Interval::data(
            "3x L25+L10L+L25L Hammer Pure in (3 * 344, 3 * 361]",
            1033..=1083,
        ));
}

#[test]
fn hammer_of_purity_misses_on_windrun_evasion_and_slows_75pct_on_hit() {
    let (mut s, [omni, wr]) = TestServer::arena([
        Seat::rad(HeroId::OMNIKNIGHT)
            .level(10)
            .learn(Ab::HAMMER_OF_PURITY, 4),
        Seat::dire(HeroId::WINDRUNNER)
            .east(150)
            .level(7)
            .learn(Ab::WINDRUN, 4)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(omni).set_vitals(Some(300), None);
    s.advance(100.ms());

    // 1. On Windrun 100% evasion: Hammer misses -> 0 Pure dmg and no heal!
    let hp0 = s.observe(omni).hp;
    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    let m_miss = s.checkpoint();
    s.hero(omni).cast_on(Ab::HAMMER_OF_PURITY, wr);
    s.advance(0.9.s());
    s.hero(omni).hold();
    s.observe_damage_since(m_miss, wr)
        .by_ability(Ab::HAMMER_OF_PURITY)
        .assert_eq(0);
    // Only base ~5 HP regen over 0.9s, no Hammer HoT heal!
    (s.observe(omni).hp - hp0).assert_in(Interval::data("No Hammer heal on miss", 0..=14));

    // 2. Without Windrun: hits and applies 75% slow (WR 285 * (1 - 0.75 - 0.21) -> min cap 100) for 0.2s!
    s.advance(6.0.s()); // Windrun expired
    s.hero(omni).refresh_hero(true, true);
    s.hero(omni).cast_on(Ab::HAMMER_OF_PURITY, wr).until_cast();
    s.advance(60.ms()); // inside the 0.2s slow window right after Hammer hits!
    s.observe(wr).move_speed.assert_eq(fx(100));
}

#[test]
#[ignore = "pv3 RED: Hammer of Purity missed on Windrun evasion does not start cooldown on live Dota 7029 (act=0s vs dotaoss=3.43s)"]
fn hammer_of_purity_missed_on_windrun_does_not_start_cooldown() {
    let (mut s, [omni, wr]) = TestServer::arena([
        Seat::rad(HeroId::OMNIKNIGHT)
            .level(10)
            .learn(Ab::HAMMER_OF_PURITY, 4),
        Seat::dire(HeroId::WINDRUNNER)
            .east(150)
            .level(7)
            .learn(Ab::WINDRUN, 4)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: landing Hammer without Windrun starts the 4s cooldown in both engines.
    s.hero(omni).cast_on(Ab::HAMMER_OF_PURITY, wr).until_cast();
    s.hero(omni).hold();
    s.observe(omni)
        .ability(Ab::HAMMER_OF_PURITY)
        .cooldown
        .assert_in(Interval::data(
            "Control: hit Hammer starts 4s CD (live 4.0 in 2 runs, dotaoss 3.97)",
            3.9.s()..=4.s(),
        ));
    s.advance(1.8.s()); // ensure full 1.7s attack cooldown & backswing finish cleanly

    // On Windrun 100% evasion: attack misses, so Hammer of Purity stays off cooldown (0s)!
    s.hero(omni).refresh_hero(true, true);
    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    s.advance(100.ms());
    s.hero(omni).cast_on(Ab::HAMMER_OF_PURITY, wr);
    s.advance(0.9.s());
    s.hero(omni).hold();
    s.observe(omni)
        .ability(Ab::HAMMER_OF_PURITY)
        .cooldown
        .assert_eq(0.s());
}

#[test]
fn hammer_of_purity_attack_ignores_linkens_sphere() {
    let (mut s, [omni, pudge]) = omni_passive_vs_pudge(10, &[(Ab::HAMMER_OF_PURITY, 4)], 150);
    s.hero(pudge)
        .item(ItemId::HEART)
        .item(ItemId::LINKENS_SPHERE);
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(omni)
        .cast_on(Ab::HAMMER_OF_PURITY, pudge)
        .until_cast();
    s.advance(600.ms());
    s.hero(omni).hold();
    s.observe(pudge)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_eq(Duration::ZERO);
    // L10 white 80..=90: 85 + 90% * (80..=90) = 157..=166 Pure.
    s.observe_damage_since(m, pudge)
        .by_ability(Ab::HAMMER_OF_PURITY)
        .assert_in(Interval::data(
            "R4 Hammer Pure through Linken's = 85 + 0.9 * (80..=90) full white roll range",
            157..=166,
        ));
}
