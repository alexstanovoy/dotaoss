//! Section C: W — Sand Storm (`sandking_sand_storm`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot, Team};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{fx, sk_passive_vs_pudge};

#[test]
fn sand_storm_rank_sweep_mana_cd_dps_timeline_invis_fade_burrowstrike_leave_l15r_l25l_and_gleipnir()
{
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 85, CD = 40 / 34 / 28 / 22s, duration = 16 / 20 / 24 / 28s,
    // radius = 475 / 550 / 625 / 700 (+60 Gleipnir), DPS = 30 / 50 / 70 / 90 (+25 L15R TalentSlot::of::<3>())
    // ticking every 0.2s -> 6 / 10 / 14 / 18 raw per tick!
    // Conceals immediately on cast; Phase Boots breaks invis and re-fades in 0.7s.
    for (rank, cd_s, dps) in [(1u8, 40u64, 30), (2, 34, 50), (3, 28, 70), (4, 22, 90)] {
        let (mut s, [sk, pudge]) = sk_passive_vs_pudge(7, &[(Ab::SAND_STORM, rank)], 250);
        s.hero(sk).set_vitals(None, Some(200));
        s.hero(pudge).item(ItemId::HEART);
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(sk).cast(Ab::SAND_STORM).until_cast();
        s.observe(sk)
            .mana
            .assert_in(Interval::data("200 - 85 mana", 114..=118));
        s.observe(sk)
            .ability(Ab::SAND_STORM)
            .cooldown
            .assert_in(Interval::data(
                "Sand Storm CD",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));
        s.observe(sk).has_effect(Ef::SAND_STORM).assert_true();
        s.observe(sk).invisible.assert_true();

        // Mid-beat timeline reads at 0.5s, 1.1s, 1.7s (L1 Pudge 27% MR -> 0.73; live StartIntervalThink(0.2)
        // jitters 6..7 server ticks/pulse -> 2..3, 4..6, 7..9 ticks).
        // Use `.total()` since dotaoss strips inflictor on victim events while caster is invisible.
        for (dt_ms, ticks_min, ticks_max) in [(500, 2, 3), (600, 4, 6), (600, 7, 9)] {
            s.advance(Duration::from_millis(dt_ms));
            let per_tick_raw = dps / 5;
            let lo = (per_tick_raw * ticks_min * 73) / 100 - 2;
            let hi = (per_tick_raw * ticks_max * 73 + 99) / 100 + 8;
            s.observe_damage_since(m, pudge)
                .total()
                .assert_in(Interval::data("Sand Storm timeline dmg", lo..=hi));
        }
    }

    // Phase Boots reveal + 0.7s re-fade, Burrowstrike inside keeps invis, leaving ends storm,
    // L15R (+25 DPS = 115 DPS), L25L (35% slow & blind), Gleipnir (+60 radius -> 760u reaches 740u)!
    let (mut s2, [sk2, p2, edge_foe]) = TestServer::arena([
        Seat::rad(HeroId::SAND_KING)
            .level(25)
            .skills(&[(Ab::BURROWSTRIKE, 4), (Ab::SAND_STORM, 4)])
            .talent(TalentSlot::of::<3>()) // L15R +25 Sand Storm DPS -> 115
            .talent(TalentSlot::of::<6>()) // L25L 35% slow & blind
            .item(ItemId::PHASE_BOOTS)
            .item("item_gungir"), // Gleipnir +60 AoE -> 760u
        Seat::dire(HeroId::PUDGE).east(250).item(ItemId::HEART),
        Seat::dire(HeroId::SVEN).east(740).item(ItemId::HEART), // >700 bare, <760 Gleipnir!
    ])
    .passive()
    .build();
    s2.advance(100.ms());

    let m2 = s2.checkpoint();
    s2.hero(sk2).cast(Ab::SAND_STORM).until_cast();
    s2.advance(166.ms());
    s2.observe(sk2).invisible.assert_true();

    // Phase Boots breaks invis immediately while keeping SAND_STORM; re-fades after 0.7s!
    s2.hero(sk2).use_item(ItemId::PHASE_BOOTS).until_cast();
    s2.observe(sk2).invisible.assert_false();
    s2.observe(sk2).has_effect(Ef::SAND_STORM).assert_true();
    s2.advance(750.ms());
    s2.observe(sk2).invisible.assert_true();

    // L25L 35% slow on Pudge (280 * 0.65 = 182), Gleipnir reaches edge_foe at 740u, L15R 115 DPS!
    s2.observe(p2).has_effect(Ef::SAND_STORM_SLOW).assert_true();
    s2.observe(p2).move_speed.assert_in(Interval::data(
        "L25L 35% slow on Pudge = 182",
        fx(180)..=fx(184),
    ));
    // Wait until ~1.1s elapsed for 5 ticks of 115 DPS = 23 raw/tick -> ~84 dmg on Pudge (27% MR).
    s2.advance(300.ms());
    s2.observe_damage_since(m2, edge_foe)
        .total()
        .assert_in(Interval::data(
            "Gleipnir 760u Sand Storm hits 740u Sven",
            60..=140,
        ));

    // Burrowstrike ending inside Sand Storm preserves invisibility!
    s2.hero(sk2)
        .cast_on(Ab::BURROWSTRIKE, arena_east(180))
        .until_cast();
    s2.advance(300.ms());
    s2.observe(sk2).has_effect(Ef::SAND_STORM).assert_true();
    s2.observe(sk2).invisible.assert_true();

    // Leaving Sand Storm radius ends the storm!
    s2.hero(sk2).at(arena_east(1200));
    s2.advance(150.ms());
    s2.observe(sk2).has_effect(Ef::SAND_STORM).assert_false();
}

#[test]
fn sand_storm_disjoints_incoming_attack_projectile() {
    let (mut s, [sk, lich]) = TestServer::arena([
        Seat::rad(HeroId::SAND_KING).learn(Ab::SAND_STORM, 1),
        Seat::dire(HeroId::LICH).east(550),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(lich).attack(sk);
    s.advance(550.ms()); // Lich 0.46s attack point launched projectile in flight (~550u / 900 u/s = 0.61s)
    s.hero(lich).hold();
    s.hero(sk).cast(Ab::SAND_STORM).until_cast();
    s.advance(1.0.s());
    s.observe_damage_since(m, sk).total().assert_eq(0);
}

#[test]
fn sand_storm_kaya_drop_snapshots_spell_amp() {
    // R4 Sand Storm deals 90 DPS as 18 raw per 0.2s tick; with Kaya (+6% spell amp) on Heart Pudge
    // (27% MR) both engines deal 14 per tick, unamped 18 * 0.73 = 13.1. Live Dota 7029 runs the storm's
    // interval think on 6- or 7-tick intervals depending on game time, so ticks are counted, not timed,
    // from one that has just landed.
    let (mut s, [sk, pudge]) = TestServer::arena([
        Seat::rad(HeroId::SAND_KING)
            .level(7)
            .learn(Ab::SAND_STORM, 4)
            .item("item_kaya"),
        Seat::dire(HeroId::PUDGE).east(250).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.observe(sk).max_mana.assert_eq(615);
    s.hero(sk).cast(Ab::SAND_STORM).until_cast();
    s.wait_for_damage_on(sk, pudge, 1.s());
    let amped = s.checkpoint();
    for _ in 0..4 {
        s.wait_for_damage_on(sk, pudge, 1.s());
    }
    s.observe_damage_since(amped, pudge)
        .total()
        .assert_eq(4 * 14);

    s.hero(sk).drop_item("item_kaya", offset(ARENA_WEST, 40, 0));
    s.advance(250.ms());
    s.observe(sk).max_mana.assert_eq(423);

    // Kaya is gone, yet the storm keeps its cast-time amp in both engines (dynamic would give 4 * 13.1 = 52..=53).
    s.wait_for_damage_on(sk, pudge, 1.s());
    let dropped = s.checkpoint();
    for _ in 0..4 {
        s.wait_for_damage_on(sk, pudge, 1.s());
    }
    s.observe_damage_since(dropped, pudge)
        .total()
        .assert_eq(4 * 14);
}

#[test]
fn sand_king_sand_storm_during_tp_scroll_completes_tp_and_defers_cast() {
    let (mut s, [sk, _pudge]) = sk_passive_vs_pudge(7, &[(Ab::SAND_STORM, 4)], 800);
    s.hero(sk)
        .item("item_tpscroll")
        .refresh_hero(true, true)
        .set_vitals(None, Some(300));
    s.advance(100.ms());

    s.hero(sk).use_item_on(
        "item_tpscroll",
        dotaoss_scenarios::helpers::fountain(Team::Radiant),
    );
    s.advance(0.6.s());
    s.observe(sk).pos.assert_eq(ARENA_WEST);
    s.observe(sk)
        .mana
        .assert_in(Interval::data("TP Scroll spent 75 mana", 225..=229));

    s.hero(sk).try_cast(Ab::SAND_STORM).allow_rejected();
    s.advance(3.2.s());
    s.observe(sk).pos.assert_outside(ARENA_WEST, fx(1000));
    s.observe(sk)
        .ability(Ab::SAND_STORM)
        .cooldown
        .assert_in(Interval::data(
            "Deferred Sand Storm cast at fountain: live 21.4s in 2 runs, +-1 0.1s CD read step",
            21.3.s()..=21.5.s(),
        ));
}

/// The level 25 slow is an aura of the storm: it is on whoever stands inside from the first
/// moment, between the damage beats too, and leaves them half a second after they step out.
#[test]
#[ignore = "pv3 RED: Sand Storm's slow is an aura (live on from the first tick, 0.5 s after leaving; dotaoss laid on the damage beats, from the sixth tick)"]
fn sand_storm_slow_holds_from_the_rise_until_half_a_second_after_leaving() {
    let (mut s, [king, pudge]) = TestServer::arena([
        Seat::rad(HeroId::SAND_KING)
            .level(25)
            .learn(Ab::SAND_STORM, 4)
            .talent("special_bonus_unique_sand_king_4"),
        Seat::dire(HeroId::PUDGE).east(250).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(king).cast(Ab::SAND_STORM).until_cast();
    let mut slowed_after = None;
    for ticks in 1..=15u32 {
        s.advance(33.ms());
        if s.view(pudge).has_effect(Ef::SAND_STORM_SLOW) {
            slowed_after = Some(ticks);
            break;
        }
    }
    let slowed_after = slowed_after.expect("the storm slows Pudge");

    // Out of the storm just before a beat, when the last one is five ticks old.
    s.wait_for_damage_on(pudge, pudge, 1.s());
    s.advance(166.ms());
    s.hero(pudge).at(arena_east(2000));
    s.advance(400.ms());
    let held_outside = s.view(pudge).has_effect(Ef::SAND_STORM_SLOW);
    s.advance(300.ms());
    s.observe(pudge)
        .has_effect(Ef::SAND_STORM_SLOW)
        .assert_false();
    assert_eq!(
        (slowed_after <= 2, held_outside),
        (true, true),
        "slowed {slowed_after} ticks after the cast; still slowed 0.4 s after leaving: {held_outside}"
    );
}
