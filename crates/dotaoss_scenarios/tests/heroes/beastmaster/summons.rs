//! Summon Razorback (Boar), Summon Raptor (Hawk), and Scepter Summon Ancient Thunderhide tests.

use dotaoss_core::NeutralAbility;
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{axe_l1_magic, bm_passive_vs_axe, fx, land_one_hit, sven_l1_magic};
use dotaoss_core::NeutralKind;
use dotaoss_proto::DamageKind;
use dotaoss_proto::DemoUnit;
use dotaoss_proto::Vec2;
use dotaoss_scenarios::helpers::ab_key;
use dotaoss_testkit::SeatHandle;
use dotaoss_testkit::UnitHandle;
use dotaoss_testkit::arena_offset;
use std::time::Duration;

/// Dota 7.42a `beastmaster_hawk_dive` (the Hawk unit's own dive ability inflictor).
const HAWK_DIVE: Ab = Ab(914);

#[test]
fn summon_razorback_ranks_1_to_4_stats_poison_slow_mana_cd_and_dispel() {
    // KV 7029 `beastmaster_summon_razorback`:
    //   mana = 60, CD = 30s, duration = 60s
    //   boar_base_max_health = 300 / 450 / 600 / 750
    //   boar_base_damage     = 24 / 41 / 58 / 75
    //   boar_base_movespeed  = 320 / 330 / 340 / 350
    //   boar_poison slow     = -10% / -18% / -26% / -34% MS & AS for 3.0s
    // L7 BM max_mana = 399 -> after 60 mana cast = 339 (+cast-point regen).
    let (mut s, [bm, pudge]) = TestServer::arena([
        Seat::rad(HeroId::BEASTMASTER)
            .level(7)
            .learn(Ab::SUMMON_RAZORBACK, 1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(260)
            .item(ItemId::HEART)
            .item("item_black_king_bar")
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());
    s.observe(pudge).move_speed.assert_eq(fx(280));
    s.observe(bm).max_mana.assert_eq(399);

    for (rank, hp, dmg, ms, slow_pct) in [
        (1u8, 300, 24, 320, 10),
        (2, 450, 41, 330, 18),
        (3, 600, 58, 340, 26),
        (4, 750, 75, 350, 34),
    ] {
        if rank > 1 {
            s.hero(bm).learn(Ab::SUMMON_RAZORBACK, 1);
            s.advance(100.ms());
        }
        s.dispel(pudge, false, false);
        s.hero(bm).refresh_hero(true, true);
        s.hero(bm).cast(Ab::SUMMON_RAZORBACK).until_cast();
        s.observe(bm).mana.assert_in(Interval::data(
            "L7 BM mana 399 - 60 = 339 (+cast-point regen)",
            339..=340,
        ));
        s.observe(bm)
            .ability(Ab::SUMMON_RAZORBACK)
            .cooldown
            .assert_in(Interval::data("Razorback 30s CD", 29.8.s()..=30.0.s()));

        // Bind this rank's boar after killing the previous one so ordinal 0 is always the fresh boar
        // (avoids depending on dotaoss's fake 2-boar cap, which is pinned in its own RED below).
        let boar = s.summoned(bm, Ab::SUMMON_RAZORBACK, "npc_dota_beastmaster_boar", 0);
        s.unit(boar).hold();
        s.advance(100.ms());

        s.observe_unit(boar).max_hp.assert_eq(hp);
        s.observe_unit(boar).attack_damage.assert_eq(dmg);
        s.observe_unit(boar).move_speed.assert_eq(fx(ms));
        s.observe_unit(boar).armor.assert_eq(fx(1));

        s.unit(boar).attack(pudge).until_hit_on(pudge);
        s.unit(boar).stop();
        s.observe(pudge).has_effect(Ef::BOAR_POISON).assert_true();
        s.observe(pudge).move_speed.assert_ratio(
            280 * (100 - slow_pct),
            100,
            "Pudge MS under Boar Poison",
        );
        if rank < 4 {
            s.hero(pudge)
                .hit(boar, 2000, dotaoss_proto::DamageKind::Pure);
            s.advance(200.ms());
        }
    }

    // Basic dispel removes Boar Poison; Break on Boar disables Poison; BKB blocks Poison slow.
    s.dispel(pudge, false, false);
    s.advance(100.ms());
    s.observe(pudge).has_effect(Ef::BOAR_POISON).assert_false();
    s.observe(pudge).move_speed.assert_eq(fx(280));

    let boar_r4 = s.summoned(bm, Ab::SUMMON_RAZORBACK, "npc_dota_beastmaster_boar", 0);
    s.break_passives(boar_r4, 4.s());
    s.unit(boar_r4).attack(pudge).until_hit_on(pudge);
    s.unit(boar_r4).stop();
    s.observe(pudge).has_effect(Ef::BOAR_POISON).assert_false();

    s.advance(4.2.s());
    s.hero(pudge).use_item("item_black_king_bar").until_cast();
    s.unit(boar_r4).attack(pudge).until_hit_on(pudge);
    s.unit(boar_r4).stop();
    s.observe(pudge).move_speed.assert_eq(fx(280));
}

#[test]
fn summon_razorback_poison_duration_timeline_and_status_resist() {
    let (mut s, [bm, ursa]) = TestServer::arena([
        Seat::rad(HeroId::BEASTMASTER)
            .level(7)
            .learn(Ab::SUMMON_RAZORBACK, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::URSA)
            .east(260)
            .level(6)
            .learn(Ab::URSA_ENRAGE, 1)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());
    s.hero(bm).cast(Ab::SUMMON_RAZORBACK).until_cast();
    let boar = s.summoned(bm, Ab::SUMMON_RAZORBACK, "npc_dota_beastmaster_boar", 0);
    s.unit(boar).hold();

    // Base 3.0s duration: active at +2.5s, gone at +3.3s.
    s.unit(boar).attack(ursa).until_hit_on(ursa);
    s.unit(boar).stop();
    s.observe(ursa).has_effect(Ef::BOAR_POISON).assert_true();
    s.advance(2.5.s());
    s.observe(ursa).has_effect(Ef::BOAR_POISON).assert_true();
    s.advance(0.8.s());
    s.observe(ursa).has_effect(Ef::BOAR_POISON).assert_false();

    // With Ursa Enrage (50% SR): active at +1.1s, gone at +1.8s.
    s.hero(ursa).cast(Ab::URSA_ENRAGE).until_cast();
    s.unit(boar).attack(ursa).until_hit_on(ursa);
    s.unit(boar).stop();
    s.observe(ursa).has_effect(Ef::BOAR_POISON).assert_true();
    s.advance(1.1.s());
    s.observe(ursa).has_effect(Ef::BOAR_POISON).assert_true();
    s.advance(0.7.s());
    s.observe(ursa).has_effect(Ef::BOAR_POISON).assert_false();
}

#[test]
fn summon_razorback_has_no_two_boar_cap_on_third_cast() {
    // Control: after 2 casts, parked Boar #0 is alive at full R4 750 HP. A 3rd (refreshed) cast
    // keeps Boar #0 in play in live Dota 7029: still alive, full HP, and standing on its parked
    // spot (not hidden off-map).
    let (mut s, [bm, _axe]) = bm_passive_vs_axe(7, &[(Ab::SUMMON_RAZORBACK, 4)], 1500);
    s.advance(100.ms());
    let parked = offset(ARENA_WEST, 0, 260);

    s.hero(bm).cast(Ab::SUMMON_RAZORBACK).until_cast();
    let b0 = s.summoned(bm, Ab::SUMMON_RAZORBACK, "npc_dota_beastmaster_boar", 0);
    s.unit(b0).at(parked).hold();
    s.advance(100.ms());

    s.hero(bm)
        .refresh_hero(true, true)
        .cast(Ab::SUMMON_RAZORBACK)
        .until_cast();
    let b1 = s.summoned(bm, Ab::SUMMON_RAZORBACK, "npc_dota_beastmaster_boar", 1);
    s.unit(b1).hold();
    s.advance(100.ms());
    // Control: 2 boars in play.
    s.observe_unit(b0).alive.assert_true();
    s.observe_unit(b0).hp.assert_eq(750);
    s.observe_unit(b1).alive.assert_true();

    // 3rd cast: Boar #0 stays in play in live Dota 7029.
    s.hero(bm)
        .refresh_hero(true, true)
        .cast(Ab::SUMMON_RAZORBACK)
        .until_cast();
    s.advance(200.ms());
    s.observe_unit(b1).alive.assert_true();
    s.observe_unit(b0).alive.assert_true();
    s.observe_unit(b0).hp.assert_eq(750);
    s.observe_unit(b0).pos.assert_within(
        parked,
        Interval::data(
            "Boar #0 still holds its parked spot (one hero hull, 24u)",
            fx(0)..=fx(24),
        ),
    );
}

#[test]
fn summon_raptor_has_no_four_raptor_cap_on_third_cast() {
    // Control: after 2 casts (4 raptors), Raptor #0 is alive at full R4 625 HP. A 3rd (refreshed)
    // cast spawns raptors #5 and #6: live Dota 7029 keeps Raptor #0 in play, still orbiting
    // Beastmaster at its ~280u roaming radius.
    let (mut s, [bm, _axe]) = bm_passive_vs_axe(10, &[(Ab::SUMMON_RAPTOR, 4)], 1500);
    s.advance(100.ms());

    s.hero(bm).cast(Ab::SUMMON_RAPTOR).until_cast();
    let r0 = s.summoned(bm, Ab::SUMMON_RAPTOR, "npc_dota_beastmaster_hawk", 0);
    s.advance(1.0.s());
    s.hero(bm)
        .refresh_hero(true, true)
        .cast(Ab::SUMMON_RAPTOR)
        .until_cast();
    s.advance(1.0.s());
    // Control: 4 raptors in play.
    s.observe_unit(r0).alive.assert_true();
    s.observe_unit(r0).hp.assert_eq(625);

    s.hero(bm)
        .refresh_hero(true, true)
        .cast(Ab::SUMMON_RAPTOR)
        .until_cast();
    s.advance(1.0.s());
    s.observe_unit(r0).alive.assert_true();
    s.observe_unit(r0).hp.assert_eq(625);
    s.observe_unit(r0).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "Raptor #0 still orbits Beastmaster (roaming radius 280u)",
            fx(0)..=fx(300),
        ),
    );
}

#[test]
fn summon_raptor_ranks_spawn_interval_dive_damage_root_l20r_and_bkb() {
    // KV 7029 `beastmaster_summon_raptor`:
    //   mana = 50, CD = 25s, duration = 25s, hawk_count = 2, hawk_spawn_interval = 0.75s
    //   hawk_base_max_health = 200 / 325 / 450 / 625
    //   dive_damage = 70 / 110 / 150 / 190 (+30 L20R -> 220 at R4) Magical
    //   dive_root_duration = 0.4 / 0.6 / 0.8 / 1.0s
    // L20 BM max_mana = 699 -> after 50 mana cast = 649 (+cast-point regen).
    let (mut s, [bm, axe]) = bm_passive_vs_axe(20, &[(Ab::SUMMON_RAPTOR, 4)], 1500);
    s.hero(axe)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item("item_black_king_bar");
    s.advance(100.ms());
    s.observe(bm).max_mana.assert_eq(699);

    s.hero(bm).cast(Ab::SUMMON_RAPTOR).until_cast();
    s.observe(bm).mana.assert_in(Interval::data(
        "L20 BM mana 699 - 50 = 649 (+cast-point regen)",
        649..=651,
    ));
    s.observe(bm)
        .ability(Ab::SUMMON_RAPTOR)
        .cooldown
        .assert_in(Interval::data("Raptor 25s CD", 24.8.s()..=25.0.s()));

    // First raptor hatches immediately; second hatches at +0.75s.
    let r0 = s.summoned(bm, Ab::SUMMON_RAPTOR, "npc_dota_beastmaster_hawk", 0);
    s.observe_unit(r0).max_hp.assert_eq(625);
    s.observe_unit(r0).armor.assert_eq(fx(6));
    s.advance(0.9.s());
    let r1 = s.summoned(bm, Ab::SUMMON_RAPTOR, "npc_dota_beastmaster_hawk", 1);
    s.observe_unit(r1).max_hp.assert_eq(625);

    // Bring Axe inside 500u attack_radius: both raptors dive for 190 raw Magical each
    // (axe_l1_magic(190) = 139, 2 dives = 278) and root Axe for 1.0s.
    // Note: total damage observed here; exact inflictor (`beastmaster_hawk_dive` vs `beastmaster_summon_raptor`)
    // is pinned in its own RED below.
    let m1 = s.checkpoint();
    s.hero(axe).at(arena_east(260)).hold();
    s.wait_status(axe, dotaoss_proto::StatusFlags::ROOTED);
    s.observe(axe).rooted.assert_true();
    s.advance(1.5.s());
    s.observe_damage_since(m1, axe).assert_in(Interval::data(
        "2 R4 Raptor dives on L1 Axe (190 * 0.7275 * 2 = 276.45)",
        (axe_l1_magic(190) * 2 - 2)..=(axe_l1_magic(190) * 2 + 2),
    ));

    // L20R TalentSlot::of::<5>() adds +30 dive damage -> 220 raw Magical (160 per dive, 2 dives = 320).
    s.hero(axe).at(arena_east(1500)).hold();
    s.advance(3.5.s());
    s.hero(bm).talent(TalentSlot::of::<5>());
    s.advance(100.ms());
    let m2 = s.checkpoint();
    s.hero(axe).at(arena_east(260)).hold();
    s.wait_status(axe, dotaoss_proto::StatusFlags::ROOTED);
    s.advance(1.5.s());
    s.observe_damage_since(m2, axe).assert_in(Interval::data(
        "2 R4+L20R Raptor dives on L1 Axe (220 * 0.7275 * 2 = 320.1)",
        (axe_l1_magic(220) * 2 - 2)..=(axe_l1_magic(220) * 2 + 2),
    ));

    // Under BKB: Raptor dive does NOT root BKB'd target.
    s.hero(axe).at(arena_east(1500)).hold();
    s.advance(3.5.s());
    s.hero(axe).use_item("item_black_king_bar").until_cast();
    s.hero(axe).at(arena_east(260)).hold();
    s.advance(1.5.s());
    s.observe(axe).rooted.assert_false();
}

#[test]
fn summon_raptor_r1_hp_damage_and_basic_dispel_of_root() {
    // R1 Raptor: HP 200, dive_damage 70 (on L1 Axe: 51 per dive -> 102 for 2 dives).
    // Wait for BOTH raptors to dive first, then test Basic dispel on the 2nd root!
    let (mut s, [bm, axe]) = bm_passive_vs_axe(7, &[(Ab::SUMMON_RAPTOR, 1)], 1500);
    s.hero(axe).item(ItemId::HEART);
    s.advance(100.ms());

    s.hero(bm).cast(Ab::SUMMON_RAPTOR).until_cast();
    let r0 = s.summoned(bm, Ab::SUMMON_RAPTOR, "npc_dota_beastmaster_hawk", 0);
    s.observe_unit(r0).max_hp.assert_eq(200);
    s.advance(0.9.s());

    let m = s.checkpoint();
    s.hero(axe).at(arena_east(260)).hold();
    s.wait_status(axe, dotaoss_proto::StatusFlags::ROOTED);
    // Wait 1.2s for both dives to finish, then assert total damage = 102 (2 * 51).
    s.advance(1.2.s());
    s.observe_damage_since(m, axe).assert_in(Interval::data(
        "2 R1 Raptor dives on L1 Axe (70 * 0.7275 * 2 = 101.85)",
        (axe_l1_magic(70) * 2 - 2)..=(axe_l1_magic(70) * 2 + 2),
    ));

    // Upgrade to R4 (1.0s root): wait 300ms so both raptors finish diving and enter 4s dive CD
    // while 0.7s of root remains, assert rooted=true, then Basic-dispel it cleanly.
    s.hero(axe).at(arena_east(1500)).hold();
    s.advance(3.5.s());
    s.hero(bm).learn(Ab::SUMMON_RAPTOR, 3);
    s.hero(axe).at(arena_east(260)).hold();
    s.wait_status(axe, dotaoss_proto::StatusFlags::ROOTED);
    s.advance(300.ms());
    s.observe(axe).rooted.assert_true();
    s.dispel(axe, false, false);
    s.advance(100.ms());
    s.observe(axe).rooted.assert_false();
}

#[test]
fn summon_raptor_dive_damage_inflictor_is_hawk_dive() {
    // Control: total damage on Axe equals 102 (2 R1 dives * 70 * 0.7275). Live Dota 7029 attributes
    // the damage to `beastmaster_hawk_dive` (AbilityId(914)).
    let (mut s, [bm, axe]) = bm_passive_vs_axe(7, &[(Ab::SUMMON_RAPTOR, 1)], 1500);
    s.hero(axe).item(ItemId::HEART);
    s.advance(100.ms());

    s.hero(bm).cast(Ab::SUMMON_RAPTOR).until_cast();
    s.advance(0.9.s());
    let m = s.checkpoint();
    s.hero(axe).at(arena_east(260)).hold();
    s.wait_status(axe, dotaoss_proto::StatusFlags::ROOTED);
    s.advance(1.2.s());

    // Control: total damage matches.
    s.observe_damage_since(m, axe).assert_in(Interval::data(
        "control: 2 R1 Raptor dives total damage",
        100..=104,
    ));
    // Exact inflictor check: live Dota 7029 reports `beastmaster_hawk_dive`.
    s.observe_damage_since(m, axe)
        .by_ability(HAWK_DIVE)
        .assert_in(Interval::data(
            "R1 Raptor dive inflictor is beastmaster_hawk_dive",
            100..=104,
        ));
}

#[test]
fn summon_raptor_turns_invisible_with_shadow_bladed_beastmaster_within_half_a_second() {
    // Live Raptors are never invisible on their own (stationary 5s: invisible=false); they only
    // mirror Beastmaster's invisibility, with no extra fade of their own.
    let (mut s, [bm, _axe]) = TestServer::arena([
        Seat::rad(HeroId::BEASTMASTER)
            .level(7)
            .learn(Ab::SUMMON_RAPTOR, 1)
            .item(ItemId::SHADOW_BLADE),
        Seat::dire(HeroId::AXE).east(1500),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(bm).cast(Ab::SUMMON_RAPTOR).until_cast();
    let raptor = s.summoned(bm, Ab::SUMMON_RAPTOR, "npc_dota_beastmaster_hawk", 0);
    s.advance(1.0.s());
    // Control: neither Beastmaster nor the Raptor is invisible before Shadow Blade.
    s.observe(bm).invisible.assert_false();
    s.observe_unit(raptor).invisible.assert_false();

    s.hero(bm).use_item(ItemId::SHADOW_BLADE).until_cast();
    s.advance(500.ms());
    // Control: Shadow Blade's 0.3s fade has hidden Beastmaster.
    s.observe(bm).invisible.assert_true();
    s.observe_unit(raptor).invisible.assert_true();
}

#[test]
fn scepter_thunderhide_stats_slam_three_pulses_drum_stacks_and_resummon_lock() {
    // KV 7029 `beastmaster_summon_thunderhide`:
    //   Scepter-granted, max level 1, mana 100, CD 60s
    //   HP 2100, Mana 400, Armor 7, MR 30%, Dmg 90, MS 355
    //   Slam (`big_thunder_lizard_slam`): 5s spawn CD, 50 mana, 15s CD,
    //     3 pulses at 0.3s intervals, radii 550 / 450 / 350, 175 Magical each
    //     -> on L1 Sven (73% keep) = 128 per pulse (3 pulses = 384), -50% MS & -50 AS slow for 2.0s.
    //   Drum (`beastmaster_thunderhide_drum`): +1% max HP & +1% damage per stack (max 20), 1200u radius, 1s decay.
    //   L10 BM + Scepter Blessing (no item stats): INT 33 -> max_mana = 471.
    let (mut s, [bm, sven]) = TestServer::arena([
        Seat::rad(HeroId::BEASTMASTER)
            .level(10)
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(170)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());

    s.observe(bm)
        .ability(Ab::SUMMON_THUNDERHIDE)
        .level
        .assert_eq(1);
    s.observe(bm).max_mana.assert_eq(471);
    s.hero(bm).cast(Ab::SUMMON_THUNDERHIDE).until_cast();
    s.observe(bm).mana.assert_in(Interval::data(
        "L10 BM Blessing mana 471 - 100 = 371 (+cast-point regen)",
        371..=373,
    ));

    let hide = s.summoned(
        bm,
        Ab::SUMMON_THUNDERHIDE,
        "npc_dota_beastmaster_thunderhide",
        0,
    );
    // Disarm Thunderhide during Slam CD wait + Drum stack decay so idle auto-attacks don't add stacks.
    s.hero(bm)
        .control(hide, dotaoss_proto::ControlKind::Disarm, 11.5.s());
    s.unit(hide).hold();
    s.advance(100.ms());

    s.observe_unit(hide).max_hp.assert_eq(2100);
    s.observe_unit(hide).max_mana.assert_eq(400);
    s.observe_unit(hide).armor.assert_eq(fx(7));
    s.observe_unit(hide).move_speed.assert_eq(fx(355));
    s.observe_unit(hide).attack_damage.assert_eq(90);

    let slam = NeutralAbility::Slam.id();
    s.observe_unit(hide)
        .ability(slam)
        .cooldown
        .assert_in(Interval::data(
            "Thunderhide Slam 5s spawn CD",
            4.6.s()..=5.0.s(),
        ));

    // Wait for Slam ready, move Thunderhide within 300u of Sven so all 3 pulses hit!
    s.unit(hide).at(arena_east(50)).hold();
    s.advance(5.1.s());
    s.observe_unit(hide).ability(slam).cooldown.assert_eq(0.s());

    let m_slam = s.checkpoint();
    s.unit(hide).cast(slam).until_cast();
    s.observe_unit(hide).mana.assert_in(Interval::data(
        "Thunderhide mana 400 - 50 = 350 (+cast-point regen)",
        350..=351,
    ));

    // Timeline across the 3 Slam waves (0.0s, 0.3s, 0.6s):
    s.advance(150.ms());
    s.observe_damage_since(m_slam, sven)
        .by_ability(slam)
        .assert_eq(sven_l1_magic(175));
    s.observe(sven)
        .move_speed
        .assert_ratio(325, 2, "Sven slowed -50% by Thunderhide Slam");
    s.advance(300.ms());
    s.observe_damage_since(m_slam, sven)
        .by_ability(slam)
        .assert_eq(sven_l1_magic(175) * 2);
    s.advance(450.ms());
    s.observe_damage_since(m_slam, sven)
        .by_ability(slam)
        .assert_eq(sven_l1_magic(175) * 3);
    s.advance(500.ms());
    s.observe_damage_since(m_slam, sven)
        .by_ability(slam)
        .assert_eq(sven_l1_magic(175) * 3);

    // Move Thunderhide outside its 525u attack range from Sven (still within 1200u Drum aura of BM)
    // while Slam decays so idle auto-attacks cannot add stacks.
    s.unit(hide).at(arena_east(900)).hold();
    s.advance(4.5.s());
    s.observe_unit(hide).max_hp.assert_eq(2100);
    s.advance(0.8.s());

    // 1 BM attack -> +1% max HP (2100 -> 2121); then 1 Thunderhide attack -> +2% (2142).
    land_one_hit(&mut s, bm, sven);
    s.advance(100.ms());
    s.observe_unit(hide).max_hp.assert_eq(2121);
    s.unit(hide)
        .at(arena_east(300))
        .attack(sven)
        .until_hit_on(sven);
    s.unit(hide).at(arena_east(900)).hold();
    s.advance(100.ms());
    s.observe_unit(hide).max_hp.assert_eq(2142);

    // Resummon lock: hero damage on Thunderhide locks resummon for 3.0s.
    s.unit(hide).at(arena_east(120)).hold();
    s.hero(sven).attack(hide).until_hit_on(hide);
    s.hero(sven).stop();
    s.hero(bm).refresh_hero(true, true);
    s.hero(bm).try_cast(Ab::SUMMON_THUNDERHIDE).allow_rejected();
    s.advance(200.ms());
    s.observe(bm)
        .ability(Ab::SUMMON_THUNDERHIDE)
        .cooldown
        .assert_eq(0.s());

    // After 3.1s, resummon succeeds (CD starts at 60s).
    s.advance(3.1.s());
    s.hero(bm).cast(Ab::SUMMON_THUNDERHIDE).until_cast();
    s.observe(bm)
        .ability(Ab::SUMMON_THUNDERHIDE)
        .cooldown
        .assert_in(Interval::data(
            "Thunderhide resummon 60s CD",
            59.8.s()..=60.0.s(),
        ));
}

#[test]
fn thunderhide_drum_radius_1200_exclusion() {
    // Thunderhide Drum neither builds nor grants max-HP bonus to BM outside 1200u.
    // Assert via max_hp (2100 -> 2121 on 1 stack) rather than `_drum_aura` (which is permanent on Thunderhide in Dota!).
    let (mut s, [bm, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::BEASTMASTER)
            .level(10)
            .item("item_ultimate_scepter")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(140)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(1500)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());
    // L10 BM + Scepter (STR 50 + 10 = 60 -> 200 + 1200 + 175 = 1575 max HP).
    s.observe(bm).max_hp.assert_eq(1575);

    s.hero(bm).cast(Ab::SUMMON_THUNDERHIDE).until_cast();
    let hide = s.summoned(
        bm,
        Ab::SUMMON_THUNDERHIDE,
        "npc_dota_beastmaster_thunderhide",
        0,
    );
    s.unit(hide).at(arena_east(1300)).hold();
    s.hero(bm)
        .control(hide, dotaoss_proto::ControlKind::Disarm, 1.5.s());
    s.advance(100.ms());

    // BM attacks foe1 while 1300u away from Thunderhide -> neither gains Drum HP bonus.
    land_one_hit(&mut s, bm, foe1);
    s.advance(100.ms());
    s.observe(bm).max_hp.assert_eq(1575);
    s.observe_unit(hide).max_hp.assert_eq(2100);

    // Wait for Thunderhide disarm to end, then Thunderhide attacks foe2 while 1300u from BM -> 2121 HP, BM stays 1575!
    s.advance(1.5.s());
    s.unit(hide).attack(foe2).until_hit_on(foe2);
    s.unit(hide).stop();
    s.advance(100.ms());
    s.observe_unit(hide).max_hp.assert_eq(2121);
    s.observe(bm).max_hp.assert_eq(1575);
}

#[test]
fn thunderhide_survives_dropping_scepter() {
    // Control: Boar stays alive when Scepter is dropped, and BM max_mana drops 766 -> 471 (proving
    // Scepter left the inventory). Live Dota 7029 keeps Thunderhide in play: alive, full 2100 HP,
    // and still standing on its parked spot (not hidden off-map).
    let (mut s, [bm, _lion]) = TestServer::arena([
        Seat::rad(HeroId::BEASTMASTER)
            .level(10)
            .learn(Ab::SUMMON_RAZORBACK, 4)
            .item("item_ultimate_scepter")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(1200)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());
    s.observe(bm).max_mana.assert_eq(766);
    let parked = offset(ARENA_WEST, 0, 250);

    s.hero(bm)
        .cast(Ab::SUMMON_RAZORBACK)
        .until_cast()
        .cast(Ab::SUMMON_THUNDERHIDE)
        .until_cast();
    let boar = s.summoned(bm, Ab::SUMMON_RAZORBACK, "npc_dota_beastmaster_boar", 0);
    let hide = s.summoned(
        bm,
        Ab::SUMMON_THUNDERHIDE,
        "npc_dota_beastmaster_thunderhide",
        0,
    );
    s.unit(boar).hold();
    s.unit(hide).at(parked).hold();
    s.advance(100.ms());

    // Drop Scepter adjacent at ARENA_WEST; wait 300ms and verify Scepter truly left (max_mana 766 -> 471).
    s.hero(bm).drop_item("item_ultimate_scepter", ARENA_WEST);
    s.advance(300.ms());
    s.observe(bm).max_mana.assert_eq(471);
    // Control: Boar survives.
    s.observe_unit(boar).alive.assert_true();

    // Thunderhide stays in play on live Dota 7029.
    s.observe_unit(hide).alive.assert_true();
    s.observe_unit(hide).hp.assert_eq(2100);
    s.observe_unit(hide).pos.assert_within(
        parked,
        Interval::data(
            "Thunderhide still holds its parked spot (one hero hull, 24u)",
            fx(0)..=fx(24),
        ),
    );
}

#[test]
fn thunderhide_resummon_replaces_the_existing_thunderhide() {
    // Re-summoning Thunderhide (refreshed) removes the previous Thunderhide in both engines
    // (live Dota 7029: old Thunderhide alive=false, hp 0) and starts the 60s cooldown again.
    let (mut s, [bm, _axe]) = TestServer::arena([
        Seat::rad(HeroId::BEASTMASTER)
            .level(10)
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE).east(1500).held().no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());
    s.hero(bm).cast(Ab::SUMMON_THUNDERHIDE).until_cast();
    let old = s.summoned(
        bm,
        Ab::SUMMON_THUNDERHIDE,
        "npc_dota_beastmaster_thunderhide",
        0,
    );
    s.unit(old).at(offset(ARENA_WEST, 0, 250)).hold();
    s.advance(300.ms());
    s.observe_unit(old).alive.assert_true();

    s.hero(bm)
        .refresh_hero(true, true)
        .cast(Ab::SUMMON_THUNDERHIDE)
        .until_cast();
    s.observe(bm)
        .ability(Ab::SUMMON_THUNDERHIDE)
        .cooldown
        .assert_in(Interval::data(
            "re-summon starts Thunderhide 60s CD",
            59.8.s()..=60.0.s(),
        ));
    s.advance(300.ms());
    s.observe_unit(old).alive.assert_false();
}

#[test]
fn thunderhide_creep_hero_immunity_to_persuasion_midas_overlord_and_hero_damage() {
    // Thunderhide is ConsideredHero (CreepHero):
    //   Refused by Chen Holy Persuasion, Hand of Midas, and Helm of the Overlord.
    //   Also probe Thunderhide attack damage against ranged Lion (3.0 armor, zero melee block):
    //   Hero attack class -> 90 * 100/118 = 76; Basic attack class -> 90 * 0.75 * 100/118 = 57.
    let (mut s, [bm, chen, lion]) = TestServer::arena([
        Seat::rad(HeroId::BEASTMASTER)
            .level(18)
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::CHEN)
            .east(350)
            .level(18)
            .learn(Ab::HOLY_PERSUASION, 4)
            .shard()
            .items([ItemId::HAND_OF_MIDAS, ItemId::HELM_OF_THE_OVERLORD])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(220, 120)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());
    s.hero(bm).cast(Ab::SUMMON_THUNDERHIDE).until_cast();
    let hide = s.summoned(
        bm,
        Ab::SUMMON_THUNDERHIDE,
        "npc_dota_beastmaster_thunderhide",
        0,
    );
    s.unit(hide).hold();
    s.advance(100.ms());

    s.hero(chen)
        .try_cast_on(Ab::HOLY_PERSUASION, hide)
        .allow_rejected();
    s.hero(chen)
        .try_use_item_on(ItemId::HAND_OF_MIDAS, hide)
        .allow_rejected();
    s.hero(chen)
        .try_use_item_on(ItemId::HELM_OF_THE_OVERLORD, hide)
        .allow_rejected();
    s.advance(300.ms());
    s.observe_unit(hide).alive.assert_true();
    s.observe(chen)
        .ability(Ab::HOLY_PERSUASION)
        .cooldown
        .assert_eq(0.s());
    s.observe(chen)
        .item(ItemId::HAND_OF_MIDAS)
        .cooldown
        .assert_eq(0.s());

    // Thunderhide attacks 3-armor ranged Lion: 90 * 100/118 = 76.27 -> 76..=77 (100% vs Hero in both engines!).
    let m_lion = s.checkpoint();
    s.unit(hide).attack(lion).until_hit_on(lion);
    s.unit(hide).stop();
    s.observe_damage_since(m_lion, lion)
        .by_attack()
        .assert_in(Interval::data(
            "Thunderhide 100% vs 3-armor Lion (90 * 100/118 = 76.27)",
            76..=77,
        ));
}

#[test]
fn thunderhide_deals_basic_class_seventy_percent_damage_to_siege_creep() {
    // Control: Hero Beastmaster (L1 avg 51 dmg, range 49..53) deals 50% to 0-armor Siege creep (25..27).
    // Keep Thunderhide disarmed during BM's control attack and far enough / wait Drum decay so Drum=0.
    // Thunderhide (90 dmg, Basic attack class) deals 70% = 63, not a hero's 50% = 45.
    let (mut s, [bm, _axe]) = TestServer::arena([
        Seat::rad(HeroId::BEASTMASTER)
            .level(1)
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE).east(1500).held().no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());
    s.hero(bm).cast(Ab::SUMMON_THUNDERHIDE).until_cast();
    let hide = s.summoned(
        bm,
        Ab::SUMMON_THUNDERHIDE,
        "npc_dota_beastmaster_thunderhide",
        0,
    );
    s.unit(hide).at(arena_east(800)).hold();
    s.hero(bm)
        .control(hide, dotaoss_proto::ControlKind::Disarm, 3.0.s());

    let siege = s.spawn_demo_lane_creep(
        bm,
        Team::Dire,
        dotaoss_proto::UnitKind::CreepSiege,
        dotaoss_proto::CreepTier::Normal,
        arena_east(130),
    );
    s.advance(100.ms());
    s.unit(siege).hold();

    // Control: Hero Beastmaster deals 50% to Siege creep (49..53 * 0.5 = 24.5..26.5 -> 25..27).
    let m_bm = s.checkpoint();
    s.hero(bm).attack(siege).until_hit_on(siege);
    s.hero(bm).stop();
    s.observe_damage_since(m_bm, siege)
        .by_attack()
        .assert_in(Interval::data(
            "control: Hero BM 50% vs 0-armor Siege (49..53 * 0.5)",
            24..=27,
        ));

    // Wait 3.2s so Thunderhide disarm and BM's 1 Drum stack both expire cleanly (Thunderhide HP = 2100).
    s.advance(3.2.s());
    s.observe_unit(hide).max_hp.assert_eq(2100);
    s.unit(hide).at(arena_east(400)).hold();
    s.advance(100.ms());
    let m_hide = s.checkpoint();
    s.unit(hide).attack(siege).until_hit_on(siege);
    s.unit(hide).stop();
    s.observe_damage_since(m_hide, siege)
        .by_attack()
        .assert_in(Interval::data(
            "Thunderhide 70% Basic vs 0-armor Siege (90 * 0.70)",
            63..=63,
        ));
}

#[test]
fn thunderhide_creep_damage_does_not_lock_resummon() {
    // Live Dota 7029: only hero damage on Thunderhide triggers the 3.0s resummon lockout.
    // Damage from an enemy lane creep leaves `beastmaster_summon_thunderhide` immediately usable.
    // Control (same trigger): an attack from enemy hero Sven locks resummon for 3.0s.
    let (mut s, [bm, sven]) = TestServer::arena([
        Seat::rad(HeroId::BEASTMASTER)
            .level(10)
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(1200)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());
    s.hero(bm).cast(Ab::SUMMON_THUNDERHIDE).until_cast();
    let hide = s.summoned(
        bm,
        Ab::SUMMON_THUNDERHIDE,
        "npc_dota_beastmaster_thunderhide",
        0,
    );
    s.unit(hide).at(arena_east(120)).hold();
    s.hero(bm)
        .control(hide, dotaoss_proto::ControlKind::Disarm, 10.s());

    // Control: hero attack locks resummon (CD stays 0 after try_cast).
    s.hero(sven).at(arena_east(220)).hold();
    s.advance(100.ms());
    s.hero(sven).attack(hide).until_hit_on(hide);
    s.hero(sven).at(arena_east(1200)).hold();
    s.hero(bm).refresh_hero(true, true);
    s.hero(bm).try_cast(Ab::SUMMON_THUNDERHIDE).allow_rejected();
    s.advance(200.ms());
    s.observe(bm)
        .ability(Ab::SUMMON_THUNDERHIDE)
        .cooldown
        .assert_eq(0.s());

    // Wait past the 3s hero lockout, then let a Dire lane melee creep hit Thunderhide.
    s.advance(3.2.s());
    let creep = s.spawn_demo_melee_creep(bm, Team::Dire, arena_east(210));
    s.advance(100.ms());
    s.unit(creep).attack(hide).until_hit_on(hide);
    s.unit(creep).hold();
    s.hero(bm).refresh_hero(true, true);
    s.hero(bm).try_cast(Ab::SUMMON_THUNDERHIDE).allow_rejected();
    s.advance(500.ms());
    s.observe(bm)
        .ability(Ab::SUMMON_THUNDERHIDE)
        .cooldown
        .assert_in(Interval::data(
            "Creep damage does not lock Thunderhide resummon (60s CD starts)",
            59.0.s()..=60.0.s(),
        ));
}

#[test]
fn thunderhide_drum_single_stack_decays_after_one_second() {
    // KV 7029 `beastmaster_thunderhide_drum`: `stack_decay_time = 1.0`, `bonus_pct_per_stack = 1.0`.
    // Control: 0.5s after 1 attack, Thunderhide max HP is boosted +1% (2100 -> 2121).
    // Subject: 1.25s after 1 attack (past 1.0s decay), Thunderhide max HP returns to 2100 on live 7029.
    let (mut s, [bm, sven]) = TestServer::arena([
        Seat::rad(HeroId::BEASTMASTER)
            .level(10)
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(140)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());
    s.hero(bm).cast(Ab::SUMMON_THUNDERHIDE).until_cast();
    let hide = s.summoned(
        bm,
        Ab::SUMMON_THUNDERHIDE,
        "npc_dota_beastmaster_thunderhide",
        0,
    );
    s.unit(hide).at(arena_east(800)).hold();
    s.hero(bm)
        .control(hide, dotaoss_proto::ControlKind::Disarm, 10.s());
    s.advance(100.ms());
    s.observe_unit(hide).max_hp.assert_eq(2100);

    // 1 BM attack adds 1 Drum stack (+1% max HP -> 2121).
    land_one_hit(&mut s, bm, sven);
    s.advance(500.ms());
    s.observe_unit(hide).max_hp.assert_eq(2121);

    // 1.25s total elapsed (past 1.0s `stack_decay_time`): live returns to 2100.
    s.advance(750.ms());
    s.observe_unit(hide).max_hp.assert_eq(2100);
}

#[test]
fn thunderhide_is_ancient_creep_hero_immune_to_hand_of_midas() {
    // Live Dota 7029 `npc_dota_beastmaster_thunderhide`: `IsAncient = 1`, `ConsideredHero = 1`.
    // Control: Hand of Midas transmutes Beastmaster's Boar cleanly (kills it, starts 110s CD).
    // Subject: Hand of Midas targeting Beastmaster's Thunderhide is refused and leaves it alive.
    let (mut s, [bm, foe]) = TestServer::arena([
        Seat::rad(HeroId::BEASTMASTER)
            .level(10)
            .learn(Ab::SUMMON_RAZORBACK, 4)
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(350)
            .item("item_hand_of_midas")
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());
    s.hero(bm)
        .cast(Ab::SUMMON_RAZORBACK)
        .until_cast()
        .cast(Ab::SUMMON_THUNDERHIDE)
        .until_cast();
    let boar = s.summoned(bm, Ab::SUMMON_RAZORBACK, "npc_dota_beastmaster_boar", 0);
    let hide = s.summoned(
        bm,
        Ab::SUMMON_THUNDERHIDE,
        "npc_dota_beastmaster_thunderhide",
        0,
    );
    s.unit(boar).at(arena_east(180)).hold();
    s.unit(hide).at(arena_east(120)).hold();
    s.advance(100.ms());

    // Control: Hand of Midas transmutes Boar cleanly.
    s.hero(foe)
        .use_item_on("item_hand_of_midas", boar)
        .until_cast();
    s.advance(200.ms());
    s.observe_unit(boar).alive.assert_false();

    // Subject: Hand of Midas on Thunderhide must fail (CD stays 0) and leave Thunderhide alive.
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(foe)
        .try_use_item_on("item_hand_of_midas", hide)
        .allow_rejected();
    s.advance(300.ms());
    s.observe_unit(hide).alive.assert_true();
    s.observe(foe)
        .item("item_hand_of_midas")
        .cooldown
        .assert_eq(0.s());
}

#[test]
fn summon_raptor_ignores_player_move_orders() {
    // Live Dota 7029: Summon Raptor is an uncontrollable orbiting unit (`IsControllableByAnyPlayer = false`).
    // Control: Beastmaster's Boar obeys a move order to east(700).
    // Subject: ordering Raptor to move east(700) does not pull it away from Beastmaster's 280u orbit.
    let (mut s, [bm, _axe]) = bm_passive_vs_axe(
        10,
        &[(Ab::SUMMON_RAZORBACK, 4), (Ab::SUMMON_RAPTOR, 4)],
        1500,
    );
    s.advance(100.ms());
    s.hero(bm)
        .cast(Ab::SUMMON_RAZORBACK)
        .until_cast()
        .cast(Ab::SUMMON_RAPTOR)
        .until_cast();
    let boar = s.summoned(bm, Ab::SUMMON_RAZORBACK, "npc_dota_beastmaster_boar", 0);
    let raptor = s.summoned(bm, Ab::SUMMON_RAPTOR, "npc_dota_beastmaster_hawk", 0);
    s.advance(100.ms());

    // Control: Boar obeys move order east(700).
    s.unit(boar).move_to(arena_east(700));
    s.unit(raptor)
        .try_move_to(arena_east(700))
        .expect_rejected(dotaoss_proto::RejectReason::NotYourUnit);
    s.advance(2.5.s());
    s.observe_unit(boar).pos.assert_within(
        arena_east(700),
        Interval::data("Control: Boar walks to east(700)", fx(0)..=fx(40)),
    );
    s.observe_unit(raptor).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "Raptor ignores move order and stays in its 280u orbit around BM",
            fx(0)..=fx(340),
        ),
    );
}

fn arena<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats).passive().build()
}

/// A Beastmaster of level 20 calls raptors beside Axe: the times of each raptor's dives on him in
/// the next 20 s, counted from the cast.
fn raptor_dives() -> Vec<Vec<Duration>> {
    let (mut s, [beastmaster, foe]) = arena([
        Seat::rad(HeroId::BEASTMASTER)
            .level(20)
            .learn(Ab::SUMMON_RAPTOR, 4),
        Seat::dire(HeroId::AXE)
            .east(150)
            .level(25)
            .items(["item_heart", "item_heart"]),
    ]);
    s.hero(beastmaster).cast(Ab::SUMMON_RAPTOR).until_cast();
    let (mark, called) = (s.checkpoint(), s.game_time());
    s.advance(20.s());
    let raptors = s.summons_of(beastmaster);
    raptors
        .iter()
        .map(|raptor| {
            s.events_for(beastmaster)
                .since(mark)
                .damaged(foe)
                .by_source(raptor.id())
                .times()
                .into_iter()
                .map(|at| at - called)
                .collect()
        })
        .collect()
}

/// Live: a raptor hovers through the 0.4 s cast point of Dive Bomb, then flies for 0.4 s however
/// far its target is. Its first dive struck 25 ticks after it was called, with Axe already there.
#[test]
#[ignore = "pv3 RED: a raptor dives the moment it is called, without the cast point of Dive Bomb"]
fn raptor_winds_up_before_its_first_dive() {
    let first = raptor_dives()[0][0];
    assert!(
        (700.ms()..=1100.ms()).contains(&first),
        "first dive expected about 0.83 s after the call, got {first:?}"
    );
}

/// Live: with 167 attack speed a raptor dives every 3.2 to 3.3 s, with 100 every 4.9 s: its attack
/// interval of 4 s starts once a dive has struck, not as it begins.
#[test]
#[ignore = "pv3 RED: the attack interval of a raptor runs while it dives"]
fn raptor_waits_its_attack_interval_out_after_each_dive() {
    for dives in raptor_dives() {
        assert!(dives.len() >= 3, "control: dives at {dives:?}");
        let gaps: Vec<Duration> = dives.windows(2).map(|at| at[1] - at[0]).collect();
        assert!(
            gaps.iter().all(|gap| *gap >= 3.s()),
            "dives expected 3.2 to 3.3 s apart, got {gaps:?}"
        );
    }
}

/// Live: both raptors are gone on the tick Beastmaster dies, and one that was yet to come did not.
/// The rule is as old as the bird: "is killed upon Beastmaster's death".
#[test]
#[ignore = "pv3 RED: raptors outlive Beastmaster"]
fn raptors_die_with_beastmaster() {
    let (mut s, [beastmaster, foe]) = arena([
        Seat::rad(HeroId::BEASTMASTER)
            .level(20)
            .learn(Ab::SUMMON_RAPTOR, 4),
        Seat::dire(HeroId::AXE).offset(0, 1500).level(20),
    ]);
    s.hero(beastmaster).cast(Ab::SUMMON_RAPTOR).until_cast();
    s.advance(1.5.s());
    assert_eq!(s.summons_of(beastmaster).len(), 2, "control: two raptors");
    s.hero(foe).hit(beastmaster, 100_000, DamageKind::Pure);
    s.advance(500.ms());
    assert!(!s.is_alive(beastmaster), "control: Beastmaster is dead");
    assert_eq!(s.summons_of(beastmaster).len(), 0, "raptors left");
}

fn neutral(s: &mut TestServer, seat: SeatHandle, kind: NeutralKind, at: Vec2) -> UnitHandle {
    s.spawn_unit(seat, Team::Neutral, DemoUnit::Neutral { id: kind.id() }, at)
}

/// Live: with Beastmaster attacking a dragon all six dives of 9 s went for it, with two heroes in
/// reach; attacking the farther hero, five of six for that one. "Hawks will now prioritize
/// Beastmaster's current attack target when selecting their Dive target".
#[test]
#[ignore = "pv3 RED: raptors do not look at what Beastmaster attacks"]
fn raptors_dive_on_the_attack_target_of_beastmaster() {
    let (mut s, [beastmaster, near]) = arena([
        Seat::rad(HeroId::BEASTMASTER)
            .level(20)
            .learn(Ab::SUMMON_RAPTOR, 4),
        Seat::dire(HeroId::AXE)
            .offset(200, 200)
            .level(25)
            .item("item_heart"),
    ]);
    let dragon = neutral(
        &mut s,
        near,
        NeutralKind::BlackDragon,
        arena_offset(-150, -100),
    );
    s.hero(beastmaster).attack(dragon).until_hit();
    s.hero(beastmaster).cast(Ab::SUMMON_RAPTOR).until_cast();
    let mark = s.checkpoint();
    s.hero(beastmaster).attack(dragon).until_hit();
    s.advance(700.ms());
    s.observe_damage_since(mark, near).assert_eq(0);
}

/// The Thunderhide of a Beastmaster with the Scepter, disarmed.
fn thunderhide(s: &mut TestServer, beastmaster: SeatHandle) -> UnitHandle {
    s.hero(beastmaster)
        .cast(Ab::SUMMON_THUNDERHIDE)
        .until_cast();
    let hide = s.summoned(
        beastmaster,
        Ab::SUMMON_THUNDERHIDE,
        "npc_dota_beastmaster_thunderhide",
        0,
    );
    s.hero(beastmaster)
        .control(hide, dotaoss_proto::ControlKind::Disarm, 11.5.s());
    hide
}

/// Live: Beastmaster's attack on a creep of his own side put a stack on the drum as one on a hero
/// does. The ability gains a stack whenever he "make[s] an attack".
#[test]
#[ignore = "pv3 RED: an attack on an allied creep adds no stack to the Thunderhide's drum"]
fn thunderhide_drum_gains_a_stack_from_a_denying_attack() {
    let (mut s, [beastmaster, _]) = arena([
        Seat::rad(HeroId::BEASTMASTER)
            .level(20)
            .learn(ab_key("beastmaster_primal_roar"), 1)
            .scepter(),
        Seat::dire(HeroId::AXE).offset(0, 2500),
    ]);
    let hide = thunderhide(&mut s, beastmaster);
    let creep = s.spawn_demo_melee_creep(beastmaster, Team::Radiant, arena_east(150));
    s.unit(creep).set_vitals(Some(200), None);
    s.hero(beastmaster).attack(creep).until_hit();
    s.advance(66.ms());
    s.observe(hide)
        .has_effect(Ef::THUNDERHIDE_DRUM)
        .assert_true();
}

/// Live: the boar of rank 1 slowed by 10% before and after the ability was raised to 4, its other
/// numbers staying as they were summoned too.
#[test]
#[ignore = "pv3 RED: a razorback already out bites with the rank its ability has now"]
fn razorback_poison_keeps_the_rank_it_was_summoned_at() {
    let (mut s, [beastmaster, foe]) = arena([
        Seat::rad(HeroId::BEASTMASTER)
            .level(25)
            .learn(Ab::SUMMON_RAZORBACK, 1),
        Seat::dire(HeroId::AXE).east(300).level(25),
    ]);
    s.hero(beastmaster).cast(Ab::SUMMON_RAZORBACK).until_cast();
    let boar = s.summons_of(beastmaster)[0];
    for _ in 0..3 {
        s.hero(beastmaster).learn(Ab::SUMMON_RAZORBACK, 1);
    }
    s.unit(boar).attack(foe).until_hit();
    s.advance(66.ms());
    s.observe(foe)
        .move_speed
        .assert_ratio(315 * 90, 100, "315 less the 10% of rank 1");
}
