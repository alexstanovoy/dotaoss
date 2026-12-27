//! Section E: E — Firefly (`batrider_firefly`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{axe_l1_bkb_magic, axe_l1_magic, bat_passive_vs_axe, pudge_l1_magic};
use dotaoss_scenarios::helpers::fx;

#[test]
fn firefly_rank_sweep_mana_cd_dps_and_ms_ramp_timeline() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 100, CD = 48 / 42 / 36 / 30s, cast_point = 0.0s, duration = 15s, tick_interval = 0.5s.
    // DPS = 20 / 40 / 60 / 80 (10 / 20 / 30 / 40 raw per 0.5s tick).
    // movement_speed_pct_total = 12 / 18 / 24 / 30% (ramps from 0% to total over 15s!).
    for (rank, cd_s, tick_raw, ms_pct_max) in [
        (1u8, 48u64, 10, 12),
        (2, 42, 20, 18),
        (3, 36, 30, 24),
        (4, 30, 40, 30),
    ] {
        let (mut s, [bat, axe]) = bat_passive_vs_axe(7, &[(Ab::FIREFLY, rank)], 150);
        s.hero(bat).set_vitals(None, Some(300));
        s.hero(axe).item(ItemId::HEART);
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(bat).cast(Ab::FIREFLY).until_cast();
        s.observe(bat).mana.assert_eq(200);
        s.observe(bat).has_effect(Ef::FIREFLY).assert_true();
        s.observe(bat)
            .ability(Ab::FIREFLY)
            .cooldown
            .assert_in(Interval::data(
                "Firefly CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));

        // 3 burn ticks at 0.25s (1 tick), 0.75s (2 ticks), 1.25s (3 ticks).
        s.advance(0.25.s());
        s.observe_damage_since(m, axe)
            .by_ability(Ab::FIREFLY)
            .assert_eq(axe_l1_magic(tick_raw));
        s.advance(0.5.s()); // 0.75s
        s.observe_damage_since(m, axe)
            .by_ability(Ab::FIREFLY)
            .assert_eq(2 * axe_l1_magic(tick_raw));
        s.advance(0.5.s()); // 1.25s
        s.observe_damage_since(m, axe)
            .by_ability(Ab::FIREFLY)
            .assert_eq(3 * axe_l1_magic(tick_raw));

        // Halfway through 15s (at 7.5s total -> advance 6.25s): MS bonus ~ half of max!
        s.advance(6.25.s());
        s.observe(bat).has_effect(Ef::FIREFLY).assert_true();
        let half_pct = ms_pct_max / 2;
        s.observe(bat).move_speed.assert_in(Interval::data(
            "Firefly midpoint MS ramp (~half total pct)",
            fx(310 * (100 + half_pct - 1) / 100)..=fx(310 * (100 + half_pct + 2) / 100),
        ));
    }
}

#[test]
fn firefly_talents_l10r_ms_and_l15r_dps_and_napalm_synergy() {
    // L10R TalentSlot::of::<1>() (`special_bonus_unique_batrider_3`, +5% Firefly MS -> 35% at R4)
    // AND L15R TalentSlot::of::<3>() (`special_bonus_unique_batrider_4`, +30 DPS -> 110 DPS = 55/tick at R4).
    let (mut s, [bat, axe]) =
        bat_passive_vs_axe(15, &[(Ab::STICKY_NAPALM, 4), (Ab::FIREFLY, 4)], 150);
    s.hero(bat)
        .talent(TalentSlot::of::<1>())
        .talent(TalentSlot::of::<3>());
    s.hero(axe).item(ItemId::HEART).item(ItemId::HEART);

    // Apply 1 stack of R4 Sticky Napalm (+24 raw per Firefly burn tick!).
    s.hero(bat)
        .cast_on(Ab::STICKY_NAPALM, arena_east(150))
        .until_cast();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(bat).cast(Ab::FIREFLY).until_cast();
    s.advance(1.25.s()); // 3 burn ticks (0.1s, 0.6s, 1.1s)
    s.observe_damage_since(m, axe)
        .by_ability(Ab::FIREFLY)
        .assert_eq(3 * axe_l1_magic(55));
    s.observe_damage_since(m, axe)
        .by_ability(Ab::STICKY_NAPALM)
        .assert_eq(3 * axe_l1_magic(24));

    // At 14.5s (advance 13.25s more): MS near full 35% bonus -> 310 * 1.35 = 418.5!
    s.advance(13.25.s());
    s.observe(bat).has_effect(Ef::FIREFLY).assert_true();
    s.observe(bat).move_speed.assert_in(Interval::data(
        "Firefly L10R MS near 15s end (~34%..35%)",
        fx(412)..=fx(419),
    ));

    // After 15.2s total: buff ended, MS back to 310.
    s.advance(1.s());
    s.observe(bat).has_effect(Ef::FIREFLY).assert_false();
    s.observe(bat).move_speed.assert_eq(fx(310));
}

#[test]
fn firefly_radius_boundary_gleipnir_aoe_and_undispellable() {
    // radius = 250 (`affected_by_aoe_increase = 1`).
    // Axe at east(230) is inside 250u -> burned. Pudge at east(295) is outside 250u+24u hull -> 0 dmg.
    // With Gleipnir (`item_gungir`, +60 AoE -> 310u): Pudge at east(295) IS burned!
    let (mut s, [bat, axe, pudge]) = TestServer::arena([
        Seat::rad(HeroId::BATRIDER).level(7).learn(Ab::FIREFLY, 4),
        Seat::dire(HeroId::AXE).east(230).item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE).east(295).item(ItemId::HEART),
    ])
    .passive()
    .build();

    let m1 = s.checkpoint();
    s.hero(bat).cast(Ab::FIREFLY).until_cast();
    s.advance(0.8.s());
    s.observe_damage_since(m1, axe)
        .by_ability(Ab::FIREFLY)
        .assert_eq(2 * axe_l1_magic(40));
    s.observe_damage_since(m1, pudge)
        .by_ability(Ab::FIREFLY)
        .assert_eq(0);

    // Firefly is undispellable (`Dispel::No`) — even strong enemy dispel cannot remove it!
    s.hero(bat).dispel(true, true);
    s.advance(0.2.s());
    s.observe(bat).has_effect(Ef::FIREFLY).assert_true();

    // With Gleipnir (+60 AoE -> 310u), Pudge at 295u IS burned!
    let (mut s2, [bat2, pudge2]) = TestServer::arena([
        Seat::rad(HeroId::BATRIDER)
            .level(7)
            .learn(Ab::FIREFLY, 4)
            .item("item_gungir"),
        Seat::dire(HeroId::PUDGE).east(295).item(ItemId::HEART),
    ])
    .passive()
    .build();
    let m2 = s2.checkpoint();
    s2.hero(bat2).cast(Ab::FIREFLY).until_cast();
    s2.advance(0.8.s());
    s2.observe_damage_since(m2, pudge2)
        .by_ability(Ab::FIREFLY)
        .assert_eq(2 * pudge_l1_magic(40));
}

#[test]
fn firefly_trail_persists_after_death_until_expiry() {
    // Batrider casts Firefly, walks east leaving a trail, then dies:
    // the start of the trail still burns Axe until its 15s expiry, then stops!
    let (mut s, [bat, axe]) = bat_passive_vs_axe(7, &[(Ab::FIREFLY, 4)], 150);
    s.hero(axe).item(ItemId::HEART).item(ItemId::HEART);
    s.plant_tree(bat, offset(ARENA_WEST, 0, 40));
    s.hero(bat).cast(Ab::FIREFLY).until_cast();
    s.hero(bat).move_to(arena_east(1200));
    s.advance(4.s());
    s.observe(bat).pos.assert_outside(ARENA_WEST, fx(1000));

    s.hero(bat).suicide();
    s.wait_death(bat);
    let m_dead = s.checkpoint();
    s.advance(0.5.s());
    s.observe_damage_since(m_dead, axe)
        .by_ability(Ab::FIREFLY)
        .assert_eq(axe_l1_magic(40));

    // Advance past 15s total lifetime: trail expired, 0 burn.
    s.advance(11.5.s());
    let m_end = s.checkpoint();
    s.advance(0.6.s());
    s.observe_damage_since(m_end, axe)
        .by_ability(Ab::FIREFLY)
        .assert_eq(0);
}

#[test]
fn firefly_recast_upgrades_active_trail_instead_of_stacking_separate_trails() {
    // Live Dota 7029: recasting Firefly at R4 upgrades the existing Firefly modifier to R4, so the
    // earlier trail segment at east(150) now deals R4 damage (30/tick, not R1 8/tick) and the new
    // segment deals single R4 damage (30/tick, not 8+30 = 38/tick).
    let (mut s, [bat, axe]) = bat_passive_vs_axe(7, &[(Ab::FIREFLY, 1)], 150);
    s.hero(axe).item(ItemId::HEART);

    // Control: initial R1 Firefly deals 10 raw/tick (8 post-MR).
    let m_r1 = s.checkpoint();
    s.hero(bat).cast(Ab::FIREFLY).until_cast();
    s.advance(0.5.s());
    s.observe_damage_since(m_r1, axe)
        .by_ability(Ab::FIREFLY)
        .assert_eq(axe_l1_magic(10));

    // Teleport away, upgrade Firefly to R4, refresh & recast:
    s.hero(bat)
        .at(arena_east(600))
        .learn(Ab::FIREFLY, 3)
        .refresh_hero(true, true)
        .cast(Ab::FIREFLY)
        .until_cast();
    // Live Dota 7029: Axe at east(150) now takes R4 damage (30/tick)!
    let m_old = s.checkpoint();
    s.advance(0.5.s());
    s.observe_damage_since(m_old, axe)
        .by_ability(Ab::FIREFLY)
        .assert_eq(axe_l1_magic(40));
    // And at east(650) Axe takes single R4 damage (30/tick, NOT 38)!
    s.hero(axe).at(arena_east(650));
    let m_new = s.checkpoint();
    s.advance(0.5.s());
    s.observe_damage_since(m_new, axe)
        .by_ability(Ab::FIREFLY)
        .assert_eq(axe_l1_magic(40));
}

#[test]
fn firefly_bkb_deals_reduced_magical_damage() {
    // Under 7.42a BKB (Debuff Immunity, +60% MR), Firefly deals reduced magical damage (3 * 40 * 0.291 = 36).
    let (mut s, [bat, axe]) = bat_passive_vs_axe(7, &[(Ab::FIREFLY, 4)], 150);
    s.hero(axe).item(ItemId::HEART).item("item_black_king_bar");
    s.hero(axe).use_item("item_black_king_bar").until_cast();
    let m = s.checkpoint();
    s.hero(bat).cast(Ab::FIREFLY).until_cast();
    s.advance(1.25.s());
    s.observe_damage_since(m, axe)
        .by_ability(Ab::FIREFLY)
        .assert_eq(3 * axe_l1_bkb_magic(40));
}

/// The haste grows with every tick, 30 % over 450 of them; dotaoss adds it a whole percent at a time.
#[test]
#[ignore = "pv3 RED: Firefly's haste grows in whole percents: 13 ticks in live reads 312.7, dotaoss 310"]
fn firefly_haste_grows_with_every_tick() {
    let (mut s, [batrider, _]) = bat_passive_vs_axe(12, &[(Ab::FIREFLY, 4)], 2000);
    s.advance(100.ms());
    s.observe(batrider).move_speed.assert_eq(fx(310));
    s.hero(batrider).cast(Ab::FIREFLY).until_cast();
    s.advance(429.ms());
    let after = |ticks: i32| Fixed::from_ratio(310 * (1500 + ticks), 1500);
    s.observe(batrider).move_speed.assert_in(Interval::data(
        "310 * (1 + 30 % * 13 / 450), a tick either way",
        after(12)..=after(15),
    ));
}
