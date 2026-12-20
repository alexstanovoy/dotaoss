//! Quill Spray (W) rank sweep, travel wave, stacking, cap, AoE, interactions, and autocast (build 7029).

use dotaoss_proto::{AbilityId as Ab, ControlKind, EffectId as Ef, HeroId, ItemId, StatusFlags};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset, item,
};

use super::{bb_vs, fx};

#[test]
fn quill_spray_rank_sweep_mana_cd_and_base_damage() {
    // Build 7029: mana 35, CD 3.0s, cast point 0.0, base Physical damage 25/45/65/85.
    // Dire Lion L1: armor 3.0 -> phys mult = 100/118 = 0.847458 (ceiled integer dmg: 22/39/56/73).
    let (mut s, [b, foe]) = bb_vs(HeroId::LION, 200, 10, &[]);
    s.hero(b).face_toward(foe);

    let expected: [i32; 4] = [22, 39, 56, 73];
    for exp_dmg in expected {
        s.hero(b).learn(Ab::QUILL_SPRAY, 1).refresh_hero(true, true);
        s.hero(foe).set_pools(100, 100);
        s.set_mana(b, 200);
        let m = s.checkpoint();
        s.hero(b).cast(Ab::QUILL_SPRAY).until_cast();
        s.observe(b)
            .mana
            .assert_in(Interval::data("Quill Spray 35 mana", 164..=166));
        s.observe(b)
            .ability(Ab::QUILL_SPRAY)
            .cooldown
            .assert_in(Interval::data("Quill Spray 3.0s CD", 2850.ms()..=3000.ms()));
        s.advance(150.ms());
        s.observe_damage_since(m, foe)
            .by(Ab::QUILL_SPRAY)
            .assert_eq(exp_dmg);
        s.advance(14.3.s());
        s.observe(foe)
            .has_effect(Ef::BRISTLEBACK_QUILL_SPRAY)
            .assert_false();
    }
}

#[test]
#[ignore = "pv3 RED: BRISTLEBACK_QUILL_SPRAY_V.projectile_speed (2400) is unwired in dotaoss (instant AoE at t=0), whereas live Dota 7029 expands a 2400 u/s wave reaching 650u at ~271ms (0 dmg at 70ms, Force Staff dodges it)"]
fn quill_spray_wave_travel_speed_2400_and_force_staff_dodge() {
    // Build 7029: projectile_speed = 2400, radius = 700 -> wave reaches 650u at ~271ms.
    // Control: close_foe (100u -> 42ms) is already hit at 70ms (73 dmg) in both engines.
    // far_foe (650u) has 0 dmg at 70ms and 73 dmg at 420ms on live Dota 7029;
    // dodge_foe (670u, facing east) uses Force Staff at 70ms to push out past 700u and takes 0 dmg!
    let (mut s, [b, close_foe, far_foe, dodge_foe]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(7)
            .skills(&[(Ab::QUILL_SPRAY, 4)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(100).held().no_auto_attack(),
        Seat::dire(HeroId::LION).east(650).held().no_auto_attack(),
        Seat::dire(HeroId::LION)
            .at(arena_offset(650, 120))
            .items([item("item_force_staff")])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(b).face_toward(close_foe);
    s.hero(dodge_foe).face_toward(arena_offset(1200, 120));
    let m0 = s.checkpoint();
    s.hero(b).cast(Ab::QUILL_SPRAY).until_cast();
    s.advance(70.ms());
    // In-test control passing in both engines: close_foe (100u) already hit.
    s.observe_damage_since(m0, close_foe)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(73);
    // Live Dota 7029: 2400 u/s wave has not reached 650u yet (0 dmg); dotaoss hits instantly (73).
    s.observe_damage_since(m0, far_foe)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(0);
    // Force Staff pushes dodge_foe out of 700u before wave arrives!
    s.hero(dodge_foe)
        .use_item_on("item_force_staff", dodge_foe)
        .until_cast();

    s.advance(400.ms());
    s.observe_damage_since(m0, far_foe)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(73);
    s.observe_damage_since(m0, dodge_foe)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(0);
}

#[test]
fn quill_spray_stacking_l20_talent_500_cap_and_warcry_preservation() {
    // R4 base 85, stack 30 (+20 w/ L20L -> 50), max_damage 500 before armor.
    // Dire Lion L1 (armor 3.0, mult 100/118 = 0.847458) with 2 Hearts:
    //   0 stacks: 73; 1 stack: 98; with L20L (2 existing stacks): 185 * 0.8475 = 157;
    //   >=9 stacks: capped at 500 -> 424.
    let (mut s, [b, foe, sven]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(20)
            .skills(&[(Ab::QUILL_SPRAY, 4)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(200)
            .level(1)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(350)
            .level(7)
            .skills(&[(Ab::WARCRY, 4)])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(b).face_toward(foe);

    let m1 = s.checkpoint();
    s.hero(b).cast(Ab::QUILL_SPRAY).until_cast();
    s.advance(150.ms());
    s.observe_damage_since(m1, foe)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(73);

    s.hero(b).refresh_hero(true, true);
    let m2 = s.checkpoint();
    s.hero(b).cast(Ab::QUILL_SPRAY).until_cast();
    s.advance(150.ms());
    s.observe_damage_since(m2, foe)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(98);

    // Learn L20L (+20 stack dmg -> 50/stack): existing 2 stacks immediately deal 85+100=185 -> 157.
    s.hero(b)
        .talent("special_bonus_unique_bristleback_2")
        .refresh_hero(true, true);
    let m3 = s.checkpoint();
    s.hero(b).cast(Ab::QUILL_SPRAY).until_cast();
    s.advance(150.ms());
    s.observe_damage_since(m3, foe)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(157);

    // 12 more rapid casts with Warcry active: caps at 500 and never evicts Warcry.
    s.hero(sven).cast(Ab::WARCRY).until_cast();
    s.observe(foe).has_effect(Ef::WARCRY).assert_true();
    for _ in 0..12 {
        s.hero(foe).set_pools(100, 100);
        s.hero(b).refresh_hero(true, true);
        s.hero(b).cast(Ab::QUILL_SPRAY).until_cast();
        s.advance(50.ms());
    }
    s.observe(foe).has_effect(Ef::WARCRY).assert_true();

    // Wait for Warcry (8s) to expire so armor returns to 3.0, confirm exact 500 raw cap (424).
    s.advance(8.2.s());
    s.observe(foe).has_effect(Ef::WARCRY).assert_false();
    s.hero(foe).set_pools(100, 100);
    s.hero(b).refresh_hero(true, true);
    let mcap = s.checkpoint();
    s.hero(b).cast(Ab::QUILL_SPRAY).until_cast();
    s.advance(150.ms());
    s.observe_damage_since(mcap, foe)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(424);
}

#[test]
fn quill_spray_independent_14s_stack_expiration_timeline() {
    // Cast 1 at t=0 (73), Cast 2 at t=4s (98), Cast 3 at t=13s (2 stacks -> 123).
    // At t=15s: Cast 1 expired at 14s -> only Cast 2 & 3 remain (2 stacks) -> Cast 4 deals 123.
    let (mut s, [b, foe]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(7)
            .skills(&[(Ab::QUILL_SPRAY, 4)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(200)
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.hero(b).face_toward(foe);

    let m1 = s.checkpoint();
    s.hero(b).cast(Ab::QUILL_SPRAY).until_cast();
    s.advance(150.ms());
    s.observe_damage_since(m1, foe)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(73);

    s.advance(3.85.s());
    s.hero(b).refresh_hero(true, true);
    let m2 = s.checkpoint();
    s.hero(b).cast(Ab::QUILL_SPRAY).until_cast();
    s.advance(150.ms());
    s.observe_damage_since(m2, foe)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(98);

    s.advance(8.85.s());
    s.hero(b).refresh_hero(true, true);
    let m3 = s.checkpoint();
    s.hero(b).cast(Ab::QUILL_SPRAY).until_cast();
    s.advance(150.ms());
    s.observe_damage_since(m3, foe)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(123);

    s.advance(1.85.s());
    s.hero(b).refresh_hero(true, true);
    let m4 = s.checkpoint();
    s.hero(b).cast(Ab::QUILL_SPRAY).until_cast();
    s.advance(150.ms());
    s.observe_damage_since(m4, foe)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(123);
}

#[test]
fn quill_spray_radius_boundary_700_and_gleipnir_aoe_bonus() {
    // Radius = 700 (affected_by_aoe_increase = 1 -> Gleipnir +75 = 775).
    let (mut s, [b, inside, mid_foe, outside]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(7)
            .skills(&[(Ab::QUILL_SPRAY, 4)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(690).held().no_auto_attack(),
        Seat::dire(HeroId::LION).east(745).held().no_auto_attack(),
        Seat::dire(HeroId::LION).east(825).held().no_auto_attack(),
    ])
    .build();

    s.hero(b).face_toward(inside);
    let m0 = s.checkpoint();
    s.hero(b).cast(Ab::QUILL_SPRAY).until_cast();
    s.advance(400.ms());
    s.observe_damage_since(m0, inside)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(73);
    s.observe_damage_since(m0, mid_foe)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(0);
    s.observe_damage_since(m0, outside)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(0);

    s.hero(b).item("item_gungir").refresh_hero(true, true);
    let m1 = s.checkpoint();
    s.hero(b).cast(Ab::QUILL_SPRAY).until_cast();
    s.advance(400.ms());
    s.observe_damage_since(m1, mid_foe)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(73);
    s.observe_damage_since(m1, outside)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(0);
}

#[test]
fn quill_spray_bkb_ethereal_vanguard_kaya_dispel_and_invis() {
    // Dire L1 Lion holding Ghost Scepter (+5 AGI -> 3.833 armor, mult 0.8130):
    //   0 stacks (85): 70 (Vanguard does NOT block physical spell damage)
    //   1 stack (115) through BKB: 94
    //   Ethereal (Ghost Scepter): 0
    //   Invisible (Shadow Blade) + Kaya (+8% spell amp, 0 stacks): 74
    let (mut s, [b, foe]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(10)
            .skills(&[(Ab::QUILL_SPRAY, 4)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(200)
            .level(1)
            .items([
                ItemId::HEART,
                item("item_black_king_bar"),
                ItemId::GHOST_SCEPTER,
                ItemId::VANGUARD,
                ItemId::SHADOW_BLADE,
            ])
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.hero(b).face_toward(foe);

    let m1 = s.checkpoint();
    s.hero(b).cast(Ab::QUILL_SPRAY).until_cast();
    s.advance(150.ms());
    s.observe_damage_since(m1, foe)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(70);

    s.basic_dispel_debuffs(foe);
    s.observe(foe)
        .has_effect(Ef::BRISTLEBACK_QUILL_SPRAY)
        .assert_true();
    s.strong_dispel_debuffs(foe);
    s.observe(foe)
        .has_effect(Ef::BRISTLEBACK_QUILL_SPRAY)
        .assert_true();

    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(b).refresh_hero(true, true);
    let m2 = s.checkpoint();
    s.hero(b).cast(Ab::QUILL_SPRAY).until_cast();
    s.advance(150.ms());
    s.observe_damage_since(m2, foe)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(94);

    s.wait_status_end(foe, StatusFlags::DEBUFF_IMMUNE);
    s.hero(foe).use_item(ItemId::GHOST_SCEPTER).until_cast();
    s.observe(foe).ethereal.assert_true();
    s.hero(b).refresh_hero(true, true);
    let m3 = s.checkpoint();
    s.hero(b).cast(Ab::QUILL_SPRAY).until_cast();
    s.advance(150.ms());
    s.observe_damage_since(m3, foe)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(0);

    s.advance(15.s());
    s.hero(foe).use_item(ItemId::SHADOW_BLADE).until_cast();
    s.advance(400.ms());
    s.observe(foe).invisible.assert_true();
    s.hero(b).item(ItemId::KAYA).refresh_hero(true, true);
    let m4 = s.checkpoint();
    s.hero(b).cast(Ab::QUILL_SPRAY).until_cast();
    s.advance(150.ms());
    s.observe_damage_since(m4, foe)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(74);
}

#[test]
fn quill_spray_autocast_and_silence_gating() {
    let (mut s, [b, foe]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(7)
            .skills(&[(Ab::QUILL_SPRAY, 4)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(250).held().no_auto_attack(),
    ])
    .build();

    s.hero(b).toggle_auto(Ab::QUILL_SPRAY);
    s.wait_effect(foe, Ef::BRISTLEBACK_QUILL_SPRAY);
    s.observe(b)
        .ability(Ab::QUILL_SPRAY)
        .cooldown
        .assert_in(Interval::data("Quill Spray autocast CD", 2.s()..=3.s()));

    s.hero(b).toggle_auto(Ab::QUILL_SPRAY);
    s.advance(3.2.s());
    s.hero(foe).control(b, ControlKind::Silence, 2.s());
    s.hero(b).toggle_auto(Ab::QUILL_SPRAY);
    s.advance(500.ms());
    s.observe(b)
        .ability(Ab::QUILL_SPRAY)
        .cooldown
        .assert_eq(0.s());
    s.hero(b).toggle_auto(Ab::QUILL_SPRAY);
    s.wait_status_end(b, StatusFlags::SILENCED);
}

#[test]
#[ignore = "pv3 RED: casting immediate Quill Spray while channeling TP Scroll cancels TP and fires Quill Spray (73 dmg) in dotaoss, whereas live Dota 7029 completes TP without casting Quill Spray (0 dmg, hero teleports)"]
fn quill_spray_cast_during_tp_scroll_channel() {
    // In-test control passing in both engines: normal Quill Spray hits L1 Lion for 73 dmg.
    // During TP Scroll channel: live Dota 7029 completes TP (pos moves >500u from ARENA_WEST) and
    // deals 0 Quill Spray damage; dotaoss cancels TP and fires Quill Spray (73+ dmg).
    let (mut s, [b, foe]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(7)
            .skills(&[(Ab::QUILL_SPRAY, 4)])
            .items([ItemId::TOWN_PORTAL_SCROLL])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(250).held().no_auto_attack(),
    ])
    .build();

    // Control: Quill Spray works normally before TP.
    s.hero(b).face_toward(foe);
    let m_ctrl = s.checkpoint();
    s.hero(b).cast(Ab::QUILL_SPRAY).until_cast();
    s.advance(200.ms());
    s.observe_damage_since(m_ctrl, foe)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(73);

    s.hero(b).refresh_hero(true, true);
    s.hero(b)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, arena_east(-4000))
        .until_cast();
    s.advance(500.ms());
    let m_tp = s.checkpoint();
    s.hero(b).cast(Ab::QUILL_SPRAY);
    s.advance(3.s());
    s.observe(b).pos.assert_outside(ARENA_WEST, fx(500));
    s.observe_damage_since(m_tp, foe)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(0);
}
