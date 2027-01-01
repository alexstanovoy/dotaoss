//! Section E: R — Psionic Trap (`templar_assassin_psionic_trap`), D — Trap (`templar_assassin_trap`),
//! and F (Scepter) — Psionic Projection (`templar_assassin_trap_teleport`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot, Team};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{fx, ta_passive_vs_lion};

#[test]
fn psionic_trap_rank_sweep_mana_cd_undercharged_vs_charged_dot_dispel_l10l_and_scepter_projection()
{
    // Ranks 1..3 (Dota 7.42a build 7029):
    // Mana = 15, CD = 11 / 8 / 5s, radius = 400, duration = 5.0s, basic-dispellable,
    // undercharged (< 3.5s): 20..50% slow, 0 DoT;
    // fully charged (>= 3.5s): 50% (+15% L10L TalentSlot::of::<0>() -> 65%) slow + 200 / 300 / 400 Magical DoT over 5.0s!
    // Scepter: 0.25..3.0s silence + Psionic Projection (2.0s channel, interrupted by Root, +400 extra Magical)!
    for (rank, cd_s, total_raw) in [(1u8, 11u64, 200), (2, 8, 300), (3, 5, 400)] {
        let (mut s, [ta, pudge]) = TestServer::arena([
            Seat::rad(HeroId::TEMPLAR_ASSASSIN)
                .level(18)
                .learn(Ab::PSIONIC_TRAP, rank),
            Seat::dire(HeroId::PUDGE).east(300).item(ItemId::HEART),
        ])
        .passive()
        .build();
        s.hero(ta).set_vitals(None, Some(200));
        s.advance(100.ms());

        // 1. Undercharged trap (< 3.5s): slows, 0 Magical DoT, basic-dispellable!
        s.hero(ta)
            .cast_on(Ab::PSIONIC_TRAP, arena_east(300))
            .until_cast();
        s.observe(ta)
            .mana
            .assert_in(Interval::data("200 - 15 mana", 185..=189));
        s.observe(ta)
            .ability(Ab::PSIONIC_TRAP)
            .cooldown
            .assert_in(Interval::data(
                "Psionic Trap CD",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));
        s.advance(1.5.s());
        let m_un = s.checkpoint();
        s.hero(ta).cast(Ab::PSIONIC_TRAP_SPRING).until_cast();
        s.advance(200.ms());
        s.observe(pudge)
            .has_effect(Ef::PSIONIC_TRAP_SLOW)
            .assert_true();
        s.advance(1.2.s());
        s.observe_damage_since(m_un, pudge)
            .by_ability(Ab::PSIONIC_TRAP)
            .assert_eq(0);
        // Basic dispel removes slow!
        s.hero(pudge).dispel(false, false);
        s.advance(100.ms());
        s.observe(pudge)
            .has_effect(Ef::PSIONIC_TRAP_SLOW)
            .assert_false();

        // 2. Fully charged trap (>= 3.5s): 50% slow (280 -> 140) + total_raw Magical DoT over 5.0s!
        s.hero(ta)
            .refresh_hero(true, true)
            .cast_on(Ab::PSIONIC_TRAP, arena_east(300))
            .until_cast();
        s.advance(3.7.s());
        let m_ch = s.checkpoint();
        s.hero(ta).cast(Ab::PSIONIC_TRAP_SPRING).until_cast();
        s.advance(200.ms());
        s.observe(pudge).move_speed.assert_eq(fx(140));
        // Mid-beat timeline reads at 1.4s, 3.2s, and past 5.0s expiry (5.6s)!
        s.advance(1.2.s());
        s.observe(pudge)
            .has_effect(Ef::PSIONIC_TRAP_SLOW)
            .assert_true();
        s.advance(1.8.s());
        s.observe(pudge)
            .has_effect(Ef::PSIONIC_TRAP_SLOW)
            .assert_true();
        s.advance(2.4.s());
        s.observe(pudge)
            .has_effect(Ef::PSIONIC_TRAP_SLOW)
            .assert_false();
        // L1 Pudge (27% MR -> 0.73): 200*0.73=146, 300*0.73=219, 400*0.73=292!
        let exp = (total_raw * 73 + 50) / 100;
        s.observe_damage_since(m_ch, pudge)
            .by_ability(Ab::PSIONIC_TRAP)
            .assert_in(Interval::data(
                "Charged Psionic Trap full Magical DoT",
                (exp - 8)..=(exp + 8),
            ));
    }

    // L10L (+15% slow -> 65% -> Pudge 280*0.35 = 98 -> min cap 100) + Scepter silence + Psionic Projection + Root interrupt!
    let (mut s2, [ta2, p2, cm]) = TestServer::arena([
        Seat::rad(HeroId::TEMPLAR_ASSASSIN)
            .level(18)
            .skills(&[(Ab::MELD, 1), (Ab::PSIONIC_TRAP, 3)])
            .talent(TalentSlot::of::<0>()) // L10L +15% Trap slow -> 65%
            .scepter(),
        Seat::dire(HeroId::PUDGE).east(900).item(ItemId::HEART),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .east(300)
            .level(7)
            .learn(Ab::FROSTBITE, 4),
    ])
    .passive()
    .build();
    s2.advance(100.ms());

    // Place trap at Pudge (900u east); start Psionic Projection, CM Frostbite Roots -> interrupts channel!
    s2.hero(ta2)
        .cast_on(Ab::PSIONIC_TRAP, arena_east(900))
        .until_cast();
    s2.hero(ta2)
        .cast_on(Ab::PSIONIC_PROJECTION, arena_east(900));
    s2.advance(0.6.s());
    s2.hero(cm).cast_on(Ab::FROSTBITE, ta2).until_cast();
    s2.advance(2.0.s());
    s2.observe(ta2).pos.assert_eq(ARENA_WEST);

    // Wait out Root, refresh, Meld, cast Psionic Projection -> keeps Meld while channeling, teleports & deals +400 extra + silence + 65% slow!
    s2.advance(3.5.s());
    s2.hero(ta2).refresh_hero(true, true);
    s2.hero(ta2).cast(Ab::MELD).until_cast();
    let m_proj = s2.checkpoint();
    s2.hero(ta2)
        .cast_on(Ab::PSIONIC_PROJECTION, arena_east(900));
    s2.advance(1.0.s()); // mid-channel: Meld stays active!
    s2.observe(ta2).has_effect(Ef::MELD).assert_true();
    s2.advance(1.5.s()); // completed (0.2s cast point + 2.0s channel = 2.2s)
    s2.observe(ta2).pos.assert_within(
        arena_east(900),
        Interval::data("Psionic Projection teleports to trap", fx(0)..=fx(120)),
    );
    s2.observe(p2).silenced.assert_true();
    s2.observe(p2).move_speed.assert_eq(fx(100)); // 280 * (1 - 0.65) = 98 -> min cap 100!
    // Extra 400 Magical from Psionic Projection -> 400 * 0.73 = 292 (+0..1 DoT tick)!
    s2.observe_damage_since(m_proj, p2)
        .total()
        .assert_in(Interval::data(
            "Scepter Projection +400 Magical = 292",
            286..=335,
        ));
}

#[test]
fn psionic_projection_completion_keeps_meld() {
    // Control: Meld stays active mid-channel & TA lands at trap in both engines;
    // after teleport completes, live Dota 7029 preserves Meld while dotaoss breaks it on pos change!
    let (mut s, [ta, _lion]) =
        ta_passive_vs_lion(18, &[(Ab::MELD, 1), (Ab::PSIONIC_TRAP, 3)], 1200);
    s.hero(ta).scepter();
    s.advance(100.ms());

    s.hero(ta)
        .cast_on(Ab::PSIONIC_TRAP, arena_east(600))
        .until_cast();
    s.hero(ta).cast(Ab::MELD).until_cast();
    s.hero(ta).cast_on(Ab::PSIONIC_PROJECTION, arena_east(600));
    s.advance(1.0.s());
    s.observe(ta).has_effect(Ef::MELD).assert_true();
    s.advance(1.6.s()); // landed at trap!
    s.observe(ta).pos.assert_within(
        arena_east(600),
        Interval::data("TA teleported to trap", fx(0)..=fx(120)),
    );
    s.observe(ta).has_effect(Ef::MELD).assert_true();
}

#[test]
fn psionic_trap_dot_kaya_drop_updates_dynamically() {
    // R3 charged Psionic Trap (400 raw over 5.0s = 40/0.5s tick) with Kaya (+10%).
    // Drop Kaya at t=1.1s (~2 ticks dealt), measure remaining ~4.2s (~8 ticks):
    // L1 Pudge: live act = 240!
    // L18 TA base INT = 20 + 17*2.2 = 57.4 -> max_mana = 75 + 57*12 = 759 (with Kaya +16 INT = 951).
    let (mut s, [ta, pudge]) = TestServer::arena([
        Seat::rad(HeroId::TEMPLAR_ASSASSIN)
            .level(18)
            .learn(Ab::PSIONIC_TRAP, 3)
            .item("item_kaya"),
        Seat::dire(HeroId::PUDGE).east(300).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.observe(ta).max_mana.assert_eq(951);
    s.hero(ta)
        .cast_on(Ab::PSIONIC_TRAP, arena_east(300))
        .until_cast();
    s.advance(3.7.s());
    s.hero(ta).cast(Ab::PSIONIC_TRAP_SPRING).until_cast();
    s.advance(1.1.s());
    s.hero(ta).drop_item("item_kaya", offset(ARENA_WEST, 40, 0));
    s.advance(250.ms());
    s.observe(ta).max_mana.assert_eq(759);

    let m_post = s.checkpoint();
    s.advance(4.2.s());
    s.observe_damage_since(m_post, pudge)
        .by_ability(Ab::PSIONIC_TRAP)
        .assert_in(Interval::data(
            "Post-Kaya-drop Trap DoT ticks (live 240)",
            234..=246,
        ));
}

#[test]
fn templar_assassin_trap_spring_during_tp_scroll_ignores_channel() {
    // Trap sub-ability (`templar_assassin_trap`) has IGNORE_CHANNEL: springing it mid-TP Scroll
    // both springs the trap AND completes the TP Scroll!
    let (mut s, [ta, pudge]) = TestServer::arena([
        Seat::rad(HeroId::TEMPLAR_ASSASSIN)
            .level(6)
            .learn(Ab::PSIONIC_TRAP, 1)
            .item("item_tpscroll"),
        Seat::dire(HeroId::PUDGE).east(300).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(ta).refresh_hero(true, true);
    s.advance(100.ms());

    s.hero(ta)
        .cast_on(Ab::PSIONIC_TRAP, arena_east(300))
        .until_cast();
    s.advance(1.0.s());
    s.hero(ta).use_item_on(
        "item_tpscroll",
        dotaoss_scenarios::helpers::fountain(Team::Radiant),
    );
    s.advance(0.6.s());
    s.observe(ta).pos.assert_eq(ARENA_WEST);

    s.hero(ta).cast(Ab::PSIONIC_TRAP_SPRING).until_cast();
    s.advance(200.ms());
    s.observe(pudge)
        .has_effect(Ef::PSIONIC_TRAP_SLOW)
        .assert_true();
    s.advance(3.0.s());
    s.observe(ta).pos.assert_outside(ARENA_WEST, fx(1000));
}

#[test]
#[ignore = "pv3 RED: status resistance shortens the slow of Psionic Trap and takes its last beat"]
fn psionic_trap_slows_for_its_whole_time_through_status_resistance() {
    let (mut s, [assassin, sven]) = TestServer::arena([
        Seat::rad(HeroId::TEMPLAR_ASSASSIN)
            .level(18)
            .learn(Ab::PSIONIC_TRAP, 3)
            .scepter(),
        Seat::dire(HeroId::SVEN)
            .east(300)
            .items(["item_sange_and_yasha", "item_heart"]),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(assassin)
        .cast_on(Ab::PSIONIC_TRAP, arena_east(300))
        .until_cast();
    s.advance(4500.ms());
    s.hero(assassin).cast(Ab::PSIONIC_TRAP_SPRING).until_cast();
    s.advance(2300.ms());
    s.observe(sven).silenced.assert_true();
    s.advance(500.ms());
    // Control: 16 % of status resistance makes 2.52 s of a silence of 3.
    s.observe(sven).silenced.assert_false();
    s.advance(1800.ms());
    s.observe(sven)
        .has_effect(Ef::PSIONIC_TRAP_SLOW)
        .assert_true();
}
