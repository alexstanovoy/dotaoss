//! Ancient Apparition Q (Cold Feet) and W (Ice Vortex) E2E scenarios.

use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot, Team};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset};

use super::{DIRE_FOUNTAIN, fx};

#[test]
fn cold_feet_rank_sweep_mana_cd_slow_dps_timeline_and_freeze_duration() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana: 110 / 115 / 120 / 125, CD: 15 / 13 / 11 / 9s, range: 700 / 800 / 900 / 1000
    // DPS: 25 / 45 / 65 / 85 Magical over 4.0s (8 half-second beats -> 100 / 180 / 260 / 340 raw!)
    // Slow: 4 / 6 / 8 / 10%, Stun: 1.8 / 2.2 / 2.6 / 3.0s.
    // On L1 Sven (325 MS, 27% MR), 8 half-second beats with ±1/beat integer rounding:
    // Live Dota 7029: 72 / 136 / 192 / 248; dotaoss: 76 / 136 / 196 / 252.
    let (mut s, [aa, sven]) = TestServer::arena([
        Seat::rad(HeroId::ANCIENT_APPARITION)
            .level(7)
            .item("item_shivas_guard"),
        Seat::dire(HeroId::SVEN).east(400).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // `live`/`dotaoss`: 8 beats on 26.5%-MR Sven. Live deals the half-second share (DPS / 2) per
    // beat and rounds each instance (R1 8 * round(12.5 * 0.735) = 72); dotaoss splits each second
    // into whole beats (12 + 13) before mitigation (R1 76). Pinned by
    // `cold_feet_beats_deal_half_second_share_without_whole_number_carry`.
    for (mana_cost, cd_s, slow_pct, live, dotaoss, stun_ms) in [
        (110, 15u64, 4, 72, 76, 1800u64),
        (115, 13, 6, 136, 136, 2200),
        (120, 11, 8, 192, 196, 2600),
        (125, 9, 10, 248, 252, 3000),
    ] {
        s.hero(aa).learn(Ab::COLD_FEET, 1).refresh_hero(true, true);
        s.hero(sven).refresh_hero(true, true);
        s.hero(aa).set_vitals(None, Some(300));
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(aa).cast_on(Ab::COLD_FEET, sven).until_cast();
        s.observe(aa).mana.assert_in(Interval::data(
            "Cold Feet mana cost",
            (300 - mana_cost)..=(300 - mana_cost + 4),
        ));
        s.observe(aa)
            .ability(Ab::COLD_FEET)
            .cooldown
            .assert_in(Interval::data(
                "Cold Feet CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));

        // Timeline read 1 (+0.2s): slow active, beat 0 landed!
        s.advance(0.2.s());
        s.observe(sven).has_effect(Ef::COLD_FEET).assert_true();
        let expected_ms = 325 * (100 - slow_pct) / 100;
        s.observe(sven).move_speed.assert_in(Interval::data(
            "Cold Feet slow",
            fx(expected_ms - 2)..=fx(expected_ms + 2),
        ));

        // Timeline read 2 (+2.2s): mid-DoT, still not frozen!
        s.advance(2.0.s());
        s.observe(sven).stunned.assert_false();

        // Timeline read 3 (+4.2s): frozen + full 8 beats of damage!
        s.advance(2.0.s());
        s.observe(sven)
            .has_effect(Ef::COLD_FEET_FREEZE)
            .assert_true();
        s.observe(sven).stunned.assert_true();
        s.observe_damage_since(m, sven)
            .by_ability(Ab::COLD_FEET)
            .assert_in(Interval::data(
                "Cold Feet 8 half-second beats: live rounds each DPS/2 beat, dotaoss splits whole beats",
                live..=dotaoss,
            ));

        // Stun duration check: still stunned 0.3s before end, unstunned 0.3s after end!
        s.advance(Duration::from_millis(stun_ms - 500));
        s.observe(sven).stunned.assert_true();
        s.advance(0.6.s());
        s.observe(sven).stunned.assert_false();
    }
}

#[test]
fn cold_feet_break_distance_l10l_l20l_leash_and_l25r_aoe_gleipnir() {
    let (mut s, [aa, sven, pudge]) = TestServer::arena([
        Seat::rad(HeroId::ANCIENT_APPARITION)
            .level(25)
            .skills(&[(Ab::COLD_FEET, 4)]),
        Seat::dire(HeroId::SVEN)
            .east(300)
            .item(ItemId::BLINK_DAGGER)
            .item(ItemId::LINKENS_SPHERE)
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .east(780) // 480u from Sven (>450 bare L25R AoE, <510+24 Gleipnir AoE!)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Bare unit-target Cold Feet blocked by Linken's Sphere!
    s.hero(aa).cast_on(Ab::COLD_FEET, sven).until_cast();
    s.advance(100.ms());
    s.observe(sven).has_effect(Ef::COLD_FEET).assert_false();
    s.observe(sven)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "Linken's Sphere 14s CD started by the block 0.1s ago",
            13.8.s()..=14.s(),
        ));

    // Bare 800 break_distance: moving 850u breaks Cold Feet!
    s.hero(aa).refresh_hero(true, true);
    s.hero(aa).cast_on(Ab::COLD_FEET, sven).until_cast();
    s.advance(100.ms());
    s.observe(sven).has_effect(Ef::COLD_FEET).assert_true();
    s.hero(sven).at(arena_east(1150));
    s.advance(300.ms());
    s.observe(sven).has_effect(Ef::COLD_FEET).assert_false();

    // Learn L10L (+150 break_distance -> 950) + L20L (Leash) + L25R (450 AoE):
    s.hero(sven).at(arena_east(300)).refresh_hero(true, true);
    s.hero(aa)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<4>())
        .talent(TalentSlot::of::<7>())
        .refresh_hero(true, true);
    s.advance(100.ms());

    // L25R ground AoE hits Sven (bypasses ready Linken's!), misses Pudge at 480u (>450+24=474)!
    s.hero(aa)
        .cast_on(Ab::COLD_FEET, arena_east(300))
        .until_cast();
    s.advance(100.ms());
    s.observe(sven).has_effect(Ef::COLD_FEET).assert_true();
    s.observe(sven)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_eq(Duration::ZERO);
    s.observe(pudge).has_effect(Ef::COLD_FEET).assert_false();

    // L20L Leash blocks Blink Dagger!
    s.hero(sven)
        .try_use_item_on(ItemId::BLINK_DAGGER, arena_east(1200))
        .allow_rejected();
    s.advance(150.ms());
    s.observe(sven).pos.assert_eq(arena_east(300));

    // L10L 950 break_distance: moving 850u does NOT break, moving 1000u DOES break!
    s.hero(sven).at(arena_east(1150));
    s.advance(300.ms());
    s.observe(sven).has_effect(Ef::COLD_FEET).assert_true();
    s.hero(sven).at(arena_east(1300));
    s.advance(300.ms());
    s.observe(sven).has_effect(Ef::COLD_FEET).assert_false();

    // Gleipnir (+60 AoE -> 510 + 24 = 534 > 480): hits Pudge!
    s.hero(aa).item("item_gungir").refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(aa)
        .cast_on(Ab::COLD_FEET, arena_east(300))
        .until_cast();
    s.advance(100.ms());
    s.observe(pudge).has_effect(Ef::COLD_FEET).assert_true();
}

#[test]
fn cold_feet_lotus_dispel_sny_bkb_kaya_tp_interrupt_and_death_persist() {
    let (mut s, [aa, lotus_foe, sny_foe, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::ANCIENT_APPARITION)
            .level(15)
            .skills(&[(Ab::COLD_FEET, 4)])
            .item(ItemId::KAYA)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .offset(350, -140)
            .item("item_lotus_orb")
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .offset(350, 0)
            .item("item_sange_and_yasha")
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .offset(350, 140)
            .item("item_black_king_bar")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Lotus reflection + Kaya amp check on lotus_foe (1 beat = 42.5 * 1.08 * 0.73 = 33.5 -> 33..35)
    s.hero(lotus_foe)
        .use_item_on("item_lotus_orb", lotus_foe)
        .until_cast();
    let m_kaya = s.checkpoint();
    s.hero(aa).cast_on(Ab::COLD_FEET, lotus_foe).until_cast();
    s.advance(100.ms());
    s.observe(lotus_foe).has_effect(Ef::COLD_FEET).assert_true();
    s.observe(aa).has_effect(Ef::COLD_FEET).assert_true();
    s.observe_damage_since(m_kaya, lotus_foe)
        .by_ability(Ab::COLD_FEET)
        .assert_in(Interval::data(
            "Kaya +8% R4 Cold Feet beat 0 (42.5 * 1.08 * 0.73 = 33.5)",
            32..=36,
        ));

    // 2. Basic dispel removes Cold Feet before freeze!
    s.hero(lotus_foe).dispel(false, false);
    s.hero(aa).dispel(false, false);
    s.advance(100.ms());
    s.observe(lotus_foe)
        .has_effect(Ef::COLD_FEET)
        .assert_false();

    // 3. Real BKB: Cold Feet attaches and deals BKB-reduced Magical damage!
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    s.hero(aa).refresh_hero(true, true);
    let m_bkb = s.checkpoint();
    s.hero(aa).cast_on(Ab::COLD_FEET, bkb_foe).until_cast();
    s.advance(0.6.s());
    s.observe(bkb_foe).has_effect(Ef::COLD_FEET).assert_true();
    s.observe_damage_since(m_bkb, bkb_foe)
        .by_ability(Ab::COLD_FEET)
        .assert_in(Interval::data(
            "Cold Feet + Kaya 2 beats through real BKB (2 * 42.5 * 1.08 * 0.291 = 26.7)",
            25..=30,
        ));

    // 4. SnY (16% SR) shortens R4 3.0s freeze to 2.52s, survives AA death, AND freeze interrupts TP Scroll!
    s.hero(aa).refresh_hero(true, true);
    s.hero(sny_foe).refresh_hero(true, true); // ensure TP Scroll is off starting CD
    s.hero(aa).cast_on(Ab::COLD_FEET, sny_foe).until_cast();
    s.advance(0.3.s());
    s.hero(aa).suicide();
    // Start TP Scroll at t=2.8s (1.2s before freeze at t=4.0s -> 3.0s TP channel gets interrupted!)
    s.advance(2.5.s());
    s.hero(sny_foe)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, DIRE_FOUNTAIN);
    s.advance(1.4.s()); // t=4.2s -> frozen despite AA dead, TP cancelled!
    s.observe(sny_foe).stunned.assert_true();
    s.observe(sny_foe).pos.assert_eq(arena_offset(350, 0));
    // Basic dispel does NOT remove Cold Feet freeze!
    s.hero(sny_foe).dispel(false, false);
    s.advance(100.ms());
    s.observe(sny_foe).stunned.assert_true();
    // Still stunned at 2.1s, unstunned by 2.7s (2.52s with 16% SnY SR < 3.0s)!
    s.advance(1.8.s());
    s.observe(sny_foe).stunned.assert_true();
    s.advance(0.6.s());
    s.observe(sny_foe).stunned.assert_false();
}

#[test]
#[ignore = "pv3 RED: Cold Feet spell amp is dynamic in live Dota 7029 (217 after backpack vs ~238 snapshotted in dotaoss)"]
fn cold_feet_kaya_spell_amp_is_dynamic_not_snapshotted() {
    // Live Dota 7029: moving Kaya (+8% spell amp) to backpack after beat 0 immediately drops
    // remaining 7 beats of R4 Cold Feet back to unamped damage (`217` = 7 * 31).
    // dotaoss (`ancient_apparition.rs:244`) snapshots `damage_amp_bp` on cast and deals ~`238`!
    let (mut s, [aa, sven]) = TestServer::arena([
        Seat::rad(HeroId::ANCIENT_APPARITION)
            .level(15)
            .skills(&[(Ab::COLD_FEET, 4)])
            .item(ItemId::KAYA),
        Seat::dire(HeroId::SVEN).east(350).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // In-test positive control passing in both engines: beat 0 WITH Kaya is amplified (+8% -> 33..35)!
    let m0 = s.checkpoint();
    s.hero(aa).cast_on(Ab::COLD_FEET, sven).until_cast();
    s.advance(0.2.s());
    s.observe_damage_since(m0, sven)
        .by_ability(Ab::COLD_FEET)
        .assert_in(Interval::data(
            "Kaya +8% R4 Cold Feet beat 0 control (42.5 * 1.08 * 0.73 = 33.5)",
            32..=36,
        ));

    // Move Kaya to backpack (slot 6) after beat 0; live Dota 7029 deals 217 on beats 1..7, dotaoss deals ~238!
    s.hero(aa).backpack(ItemId::KAYA, 0);
    let m_after_drop = s.checkpoint();
    s.advance(4.0.s());
    s.observe_damage_since(m_after_drop, sven)
        .by_ability(Ab::COLD_FEET)
        .assert_in(Interval::data(
            "Cold Feet beats 1..7 unamped after moving Kaya to backpack (7 * round(42.5 * 0.73) = 217)",
            216..=218,
        ));
}

#[test]
fn ice_vortex_rank_sweep_mana_cd_slow_mr_and_dps() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana: 40 / 55 / 70 / 85, CD: 10 / 8 / 6 / 4s, duration: 6 / 8 / 10 / 12s,
    // Slow: -10 / -15 / -20 / -25%, MR: -14 / -16 / -18 / -20%, DPS: 10 / 20 / 30 / 40.
    let (mut s, [aa, sven]) = TestServer::arena([
        Seat::rad(HeroId::ANCIENT_APPARITION).level(7),
        Seat::dire(HeroId::SVEN).east(350).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    for (mana_cost, cd_s, slow_pct, mr_cut_pct, dps) in [
        (40, 10u64, 10, 14, 10),
        (55, 8, 15, 16, 20),
        (70, 6, 20, 18, 30),
        (85, 4, 25, 20, 40),
    ] {
        s.hero(aa).learn(Ab::ICE_VORTEX, 1).refresh_hero(true, true);
        s.hero(sven).refresh_hero(true, true);
        s.hero(aa).set_vitals(None, Some(300));
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(aa)
            .cast_on(Ab::ICE_VORTEX, arena_east(350))
            .until_cast();
        s.observe(aa).mana.assert_in(Interval::data(
            "Ice Vortex mana cost",
            (300 - mana_cost)..=(300 - mana_cost + 4),
        ));
        s.observe(aa)
            .ability(Ab::ICE_VORTEX)
            .cooldown
            .assert_in(Interval::data(
                "Ice Vortex CD",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));

        s.advance(0.4.s());
        let expected_ms = 325 * (100 - slow_pct) / 100;
        s.observe(sven).move_speed.assert_in(Interval::data(
            "Ice Vortex slow",
            fx(expected_ms - 2)..=fx(expected_ms + 2),
        ));
        s.observe_damage_since(m, sven)
            .by_ability(Ab::ICE_VORTEX)
            .assert_eq(0);

        // 1 pulse at +1.0s (check at +1.4s): dps * 0.73 * (1 + mr_cut/100)!
        s.advance(1.0.s());
        let expected_pulse = dps * 73 * (100 + mr_cut_pct) / 10_000;
        s.observe_damage_since(m, sven)
            .by_ability(Ab::ICE_VORTEX)
            .assert_in(Interval::data(
                "Ice Vortex 1s pulse after MR amp",
                (expected_pulse - 2)..=(expected_pulse + 3),
            ));

        // Move Sven out of old vortex (12s max dur) so next rank starts clean on a fresh spot!
        s.hero(sven).at(arena_east(1050));
        s.advance(12.5.s());
        s.hero(sven).at(arena_east(350));
        s.advance(100.ms());
    }
}

#[test]
fn ice_vortex_gleipnir_no_drag_bkb_undispellable_and_death_persist() {
    let (mut s, [aa, sven, outside_foe, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::ANCIENT_APPARITION)
            .level(7)
            .skills(&[(Ab::ICE_VORTEX, 4)]),
        Seat::dire(HeroId::SVEN)
            .east(400) // 160u east of vortex at east(240) -> inside 275!
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .east(565) // 325u east of vortex at east(240) -> outside 275+24=299, inside 335+24=359 with Gleipnir!
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .offset(240, 140)
            .item("item_black_king_bar")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(aa)
        .cast_on(Ab::ICE_VORTEX, arena_east(240))
        .until_cast();
    s.advance(0.5.s());
    s.observe(sven).has_effect(Ef::ICE_VORTEX).assert_true();
    s.observe(outside_foe)
        .has_effect(Ef::ICE_VORTEX)
        .assert_false();
    s.observe_damage_since(m, sven)
        .by_ability(Ab::ICE_VORTEX)
        .assert_eq(0);

    // At +2.5s: 2 pulses (70..72), NO drag movement, BKB Axe takes 2 pulses (24)!
    s.advance(2.0.s());
    s.observe_damage_since(m, sven)
        .by_ability(Ab::ICE_VORTEX)
        .assert_in(Interval::data(
            "2 Ice Vortex pulses at +2.5s (2 * 40 * 0.876 = 70.1; live 72, dotaoss 70)",
            68..=74,
        ));
    s.observe(sven).pos.assert_eq(arena_east(400));
    s.observe_damage_since(m, bkb_foe)
        .by_ability(Ab::ICE_VORTEX)
        .assert_in(Interval::data(
            "2 Ice Vortex pulses on BKB Axe (2 * 40 * 0.291 = 23.3)",
            22..=26,
        ));

    // Undispellable by Strong Dispel!
    s.hero(sven).dispel(true, false);
    s.advance(100.ms());
    s.observe(sven).has_effect(Ef::ICE_VORTEX).assert_true();

    // Wait for vortex #1 (12s) to expire cleanly, then verify Gleipnir (+60 AoE -> 335+24=359 > 325)
    // reaches outside_foe AND persists after AA death!
    s.advance(10.0.s());
    s.observe(sven).has_effect(Ef::ICE_VORTEX).assert_false();
    s.hero(aa).item("item_gungir").refresh_hero(true, true);
    s.hero(aa)
        .cast_on(Ab::ICE_VORTEX, arena_east(240))
        .until_cast();
    s.advance(0.15.s());
    s.observe(outside_foe)
        .has_effect(Ef::ICE_VORTEX)
        .assert_true();
    let m_out = s.checkpoint();
    s.hero(aa).suicide();
    s.advance(1.2.s());
    s.observe_damage_since(m_out, outside_foe)
        .by_ability(Ab::ICE_VORTEX)
        .assert_in(Interval::data(
            "Single Gleipnir vortex keeps pulsing on outside_foe after AA death (40 * 0.876 = 35)",
            33..=38,
        ));
}

#[test]
#[ignore = "pv3 RED: Cold Feet deals DPS/2 per half-second beat in live Dota 7029, each instance rounded (25 DPS on a 0% MR creep: 12 per beat, 96 over 4s); dotaoss pre-splits every second into whole beats (12 + 13) and deals 100"]
fn cold_feet_beats_deal_half_second_share_without_whole_number_carry() {
    let (mut s, [aa, _sven]) = TestServer::arena([
        Seat::rad(HeroId::ANCIENT_APPARITION)
            .level(18)
            .skills(&[(Ab::COLD_FEET, 1)]),
        Seat::dire(HeroId::SVEN).east(870),
    ])
    .passive()
    .build();
    let creep = s.spawn_demo_melee_creep(aa, Team::Dire, arena_east(300));
    s.unit(creep).hold();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(aa).cast_on(Ab::COLD_FEET, creep).until_cast();
    // Control: beat 0 (12.5 -> 12) lands on cast in both engines.
    s.advance(0.2.s());
    s.observe_damage_since(m, creep)
        .by_ability(Ab::COLD_FEET)
        .assert_in(Interval::data(
            "R1 Cold Feet beat 0: 25 / 2 = 12.5 -> 12",
            12..=12,
        ));
    // Beat 1: live another 12 (24), dotaoss the second's carry 13 (25).
    s.advance(0.5.s());
    s.observe_damage_since(m, creep)
        .by_ability(Ab::COLD_FEET)
        .assert_in(Interval::data(
            "R1 Cold Feet beats 0..1: 2 * 12 = 24",
            24..=24,
        ));
    // All 8 beats, then the freeze (control in both engines).
    s.advance(3.5.s());
    s.observe_unit(creep)
        .has_effect(Ef::COLD_FEET_FREEZE)
        .assert_true();
    s.observe_damage_since(m, creep)
        .by_ability(Ab::COLD_FEET)
        .assert_in(Interval::data("R1 Cold Feet 8 beats: 8 * 12 = 96", 96..=96));
}

#[test]
#[ignore = "pv3 RED: Ice Vortex snapshots radius on cast in live Dota 7029 (dotaoss retroactively expands an existing vortex when Gleipnir is equipped)"]
fn ice_vortex_snapshots_radius_on_cast_not_retroactively_widened_by_gleipnir() {
    // Live Dota 7029: equipping Gleipnir (+60 AoE) AFTER casting Ice Vortex does NOT retroactively
    // expand the existing vortex's radius (`outside_foe` at 325u stays unaffected until a NEW
    // vortex is cast with Gleipnir). dotaoss (`ancient_apparition.rs:733`) calls `enemy_area_targets`
    // dynamically every tick, expanding the existing vortex immediately!
    let (mut s, [aa, inside_foe, outside_foe]) = TestServer::arena([
        Seat::rad(HeroId::ANCIENT_APPARITION)
            .level(7)
            .skills(&[(Ab::ICE_VORTEX, 4)]),
        Seat::dire(HeroId::SVEN)
            .east(400) // 160u from east(240) -> inside bare 275!
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .east(565) // 325u from east(240) -> outside bare 275+24=299, inside Gleipnir 335+24=359!
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // In-test control passing in both engines: bare vortex hits inside_foe, misses outside_foe!
    s.hero(aa)
        .cast_on(Ab::ICE_VORTEX, arena_east(240))
        .until_cast();
    s.advance(0.4.s());
    s.observe(inside_foe)
        .has_effect(Ef::ICE_VORTEX)
        .assert_true();
    s.observe(outside_foe)
        .has_effect(Ef::ICE_VORTEX)
        .assert_false();

    // Equip Gleipnir WITHOUT recasting Ice Vortex: live Dota 7029 keeps existing vortex at 275u
    // (`outside_foe` unaffected = false); dotaoss retroactively expands it (`true`)!
    s.hero(aa).item("item_gungir");
    s.advance(0.4.s());
    s.observe(outside_foe)
        .has_effect(Ef::ICE_VORTEX)
        .assert_false();

    // Positive control: casting a NEW vortex with Gleipnir equipped DOES reach outside_foe!
    s.hero(aa).refresh_hero(true, true);
    s.hero(aa)
        .cast_on(Ab::ICE_VORTEX, arena_east(240))
        .until_cast();
    s.advance(0.4.s());
    s.observe(outside_foe)
        .has_effect(Ef::ICE_VORTEX)
        .assert_true();
}

#[test]
#[ignore = "pv3 RED: overlapping Ice Vortices do not stack DPS in live Dota 7029 (36/s vs 70/s in dotaoss)"]
fn ice_vortex_overlapping_vortices_do_not_stack_dps() {
    // Live Dota 7029: two overlapping R4 Ice Vortices do NOT stack their 40 DPS (a single
    // `modifier_ice_vortex` aura debuff ticks once/s = 36 dmg on 27% MR Sven).
    // dotaoss (`ancient_apparition.rs:733`) pushes a damage hit from every `IceVortexZone` (70 dmg/s)!
    let (mut s, [aa, sven]) = TestServer::arena([
        Seat::rad(HeroId::ANCIENT_APPARITION)
            .level(7)
            .skills(&[(Ab::ICE_VORTEX, 4)]),
        Seat::dire(HeroId::SVEN).east(350).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // In-test control passing in both engines: single R4 Ice Vortex deals 1 pulse (34..37) in 1.2s!
    let m1 = s.checkpoint();
    s.hero(aa)
        .cast_on(Ab::ICE_VORTEX, arena_east(350))
        .until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(m1, sven)
        .by_ability(Ab::ICE_VORTEX)
        .assert_in(Interval::data(
            "Single R4 Ice Vortex control (1 pulse = 40 * 0.876 = 35.04)",
            33..=38,
        ));

    // Cast a second overlapping R4 Ice Vortex at the exact same spot; over the next 1.0s,
    // live Dota 7029 deals 1 pulse (36), whereas dotaoss deals 2 pulses (70)!
    s.hero(aa).refresh_hero(true, true);
    s.hero(aa)
        .cast_on(Ab::ICE_VORTEX, arena_east(350))
        .until_cast();
    s.advance(0.15.s());
    let m2 = s.checkpoint();
    s.advance(1.0.s());
    s.observe_damage_since(m2, sven)
        .by_ability(Ab::ICE_VORTEX)
        .assert_in(Interval::data(
            "Overlapping R4 Ice Vortices do not stack DPS (1 pulse = 35..36 in 1.0s)",
            33..=40,
        ));
}

#[test]
fn cold_feet_odd_dps_on_zero_mr_creep_and_ice_blast_gleipnir_radius() {
    // 1. R1 Cold Feet (25 DPS over 4.0s = 8 half-second beats on 0% MR melee creep:
    //    live Dota 7029 deals 96 = 8*12, dotaoss deals 100 = 4*12 + 4*13).
    // 2. Gleipnir (+60 AoE) widens Ice Blast explosion radius_min (300 -> 360):
    //    tracer flies 0.3s (~450..500u east) -> bare radius ~315+24=339, Gleipnir ~375+24=399.
    //    outside_foe at east(870) is 370..420u east of detonation -> misses bare, hits with Gleipnir!
    let (mut s, [aa, outside_foe]) = TestServer::arena([
        Seat::rad(HeroId::ANCIENT_APPARITION)
            .level(18)
            .skills(&[(Ab::COLD_FEET, 1), (Ab::ICE_BLAST, 1)]),
        Seat::dire(HeroId::SVEN).east(870).item(ItemId::HEART),
    ])
    .passive()
    .build();
    let creep = s.spawn_demo_melee_creep(aa, Team::Dire, arena_east(300));
    s.unit(creep).hold();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(aa).cast_on(Ab::COLD_FEET, creep).until_cast();
    s.advance(4.2.s());
    s.observe_unit(creep)
        .has_effect(Ef::COLD_FEET_FREEZE)
        .assert_true();
    s.observe_damage_since(m, creep)
        .by_ability(Ab::COLD_FEET)
        .assert_in(Interval::data(
            "R1 Cold Feet 8 beats on 0% MR creep: live 8 * 12 = 96 / dotaoss 4 * 12 + 4 * 13 = 100 (pinned RED)",
            96..=100,
        ));

    // Bare Ice Blast released after 0.3s (~450..500u east, radius ~315 + 24 = 339): misses east(870)!
    s.hero(aa)
        .cast_on(Ab::ICE_BLAST, arena_east(600))
        .until_cast();
    s.advance(0.3.s());
    s.hero(aa).cast(Ab::ICE_BLAST_RELEASE).until_cast();
    s.advance(1.1.s());
    s.observe(outside_foe)
        .has_effect(Ef::ICE_BLAST)
        .assert_false();

    // With Gleipnir (+60 AoE -> ~375 + 24 = 399): hits east(870)!
    s.hero(aa).item("item_gungir").refresh_hero(true, true);
    s.hero(aa)
        .cast_on(Ab::ICE_BLAST, arena_east(600))
        .until_cast();
    s.advance(0.3.s());
    s.hero(aa).cast(Ab::ICE_BLAST_RELEASE).until_cast();
    s.advance(1.1.s());
    s.observe(outside_foe)
        .has_effect(Ef::ICE_BLAST)
        .assert_true();
}
