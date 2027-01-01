//! Quas/Wex invoked spells: Cold Snap, Ghost Walk, Tornado, EMP, and Alacrity.

use dotaoss_proto::{
    AbilityId as Ab, CreepTier, EffectId as Ef, HeroId, ItemId, TalentSlot, Team, UnitKind,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    DurationExt, Interval, Seat, SeatHandle, SeatSpec, TestServer, arena_east, arena_offset,
};

use super::{E, Q, W, fx, invoke_orbs, invoker_passive_vs, press_invoke, press_orb};

#[test]
fn invoker_cold_snap_rank_scaling_timeline_threshold_and_l15l_cd() {
    // Cold Snap (QQQ): 100 mana, 19s CD (13s with L15L `TalentSlot::of::<2>()`), 1000 range.
    // L1 Sven MR = 27.0% (0.73x). Q1: 28 magic (20..=21), 3.0s dur, 0.4s freeze, 0.8s freeze CD.
    // Q8: 84 magic (61..=62), 5.8s dur, 0.4s freeze, 0.59s freeze CD.
    // Trigger threshold: strictly > 10 post-reduction damage (tested with real Q1/E1 Ice Wall ticks:
    //   15 * 0.73 = 10.95 > 10 DOES trigger; with Cloak +20% MR -> 15 * 0.584 = 8.76 <= 10 does NOT).
    let (mut s, [inv, foe]) = invoker_passive_vs(HeroId::SVEN, 200, 25, &[(Q, 1), (W, 1), (E, 1)]);
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);
    invoke_orbs(&mut s, inv, [Q, Q, E]); // Ice Wall into slot 1 -> moves to slot 2 on Cold Snap invoke
    invoke_orbs(&mut s, inv, [Q, Q, Q]); // [Cold Snap, Ice Wall]

    s.set_mana(inv, 300);
    let m1 = s.checkpoint();
    s.hero(inv)
        .cast_on(Ab::COLD_SNAP, foe)
        .until_effect(foe, Ef::COLD_SNAP);
    s.observe(inv).mana.assert_in(Interval::data(
        "Cold Snap costs 100 mana (300 -> ~200)",
        198..=204,
    ));
    s.observe(inv)
        .ability(Ab::COLD_SNAP)
        .cooldown
        .assert_in(Interval::data(
            "Cold Snap base CD = 19s",
            18750.ms()..=19050.ms(),
        ));
    s.observe(foe).stunned.assert_true();
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::COLD_SNAP)
        .assert_in(Interval::data("Q1 Cold Snap 28 * 0.73 = 20.44", 20..=21));

    // After 0.5s: initial 0.4s stun ended, freeze CD (0.8s) still active -> attack must NOT re-stun.
    s.advance(500.ms());
    s.observe(foe).stunned.assert_false();

    // After 0.5s more (1.0s > 0.8s freeze CD): real attack (~140+ dmg) DOES re-trigger Cold Snap!
    s.advance(500.ms());
    let m_atk = s.checkpoint();
    s.hero(inv).attack(foe).until_hit_on(foe);
    s.hero(inv).stop();
    s.observe(foe).stunned.assert_true();
    s.observe_damage_since(m_atk, foe)
        .by_ability(Ab::COLD_SNAP)
        .assert_in(Interval::data(
            "Q1 Cold Snap re-proc 28 * 0.73 = 20.44",
            20..=21,
        ));

    // Q1 duration = 3.0s: wait for Cold Snap to expire cleanly.
    s.wait_effect_end(foe, Ef::COLD_SNAP);
    s.observe(foe).has_effect(Ef::COLD_SNAP).assert_false();

    // Threshold check with Q1/E1 Ice Wall (15 raw magic / tick):
    // With Cloak (+20% MR): 15 * 0.73 * 0.80 = 8.76 <= 10 -> must NOT re-trigger Cold Snap!
    s.hero(foe).item(ItemId::CLOAK);
    s.hero(inv)
        .refresh_hero(true, true)
        .face_toward(arena_east(200));
    s.hero(inv)
        .cast_on(Ab::COLD_SNAP, foe)
        .until_effect(foe, Ef::COLD_SNAP);
    s.advance(1.s()); // initial stun & 0.8s freeze CD both over
    let m_sub10 = s.checkpoint();
    s.hero(inv).cast(Ab::ICE_WALL).until_cast();
    s.advance(1.2.s()); // 3 Ice Wall ticks of ~8.76 dmg each -> 0 Cold Snap procs!
    s.observe(foe).stunned.assert_false();
    s.observe_damage_since(m_sub10, foe)
        .by_ability(Ab::COLD_SNAP)
        .assert_eq(0);
    s.wait_effect_end(foe, Ef::COLD_SNAP);
    s.advance(2.5.s()); // let 3s Ice Wall expire

    // Q8 + L15L (`TalentSlot::of::<2>()` -6s CD -> 13s): drop Cloak, 84 * 0.73 = 61.32, 5.8s duration.
    s.hero(foe).drop_item(ItemId::CLOAK, arena_east(200));
    s.hero(inv)
        .skills(&[(Q, 7)])
        .talent(TalentSlot::of::<2>())
        .refresh_hero(true, true);
    let m8 = s.checkpoint();
    s.hero(inv)
        .cast_on(Ab::COLD_SNAP, foe)
        .until_effect(foe, Ef::COLD_SNAP);
    s.observe(inv)
        .ability(Ab::COLD_SNAP)
        .cooldown
        .assert_in(Interval::data(
            "L15L Cold Snap CD = 13s",
            12750.ms()..=13050.ms(),
        ));
    s.observe_damage_since(m8, foe)
        .by_ability(Ab::COLD_SNAP)
        .assert_in(Interval::data("Q8 Cold Snap 84 * 0.73 = 61.32", 61..=62));
    s.advance(5.4.s());
    s.observe(foe).has_effect(Ef::COLD_SNAP).assert_true();
    s.advance(700.ms());
    s.observe(foe).has_effect(Ef::COLD_SNAP).assert_false();
}

#[test]
fn invoker_cold_snap_linkens_lotus_dispel_and_bkb_pauses_procs() {
    // 1. Linken's Sphere blocks Cold Snap completely.
    // 2. Lotus Orb reflects Cold Snap onto Invoker while still applying to target.
    // 3. Basic dispel (Lotus self-cast) removes Cold Snap.
    // 4. BKB popped mid-Cold Snap keeps the debuff dormant (0 freeze procs on attacks while BKB active).
    let (mut s, [inv, foe]) = invoker_passive_vs(HeroId::SVEN, 450, 25, &[(Q, 8), (W, 8), (E, 8)]);
    s.hero(inv).item(ItemId::HEART);
    s.hero(foe)
        .item(ItemId::HEART)
        .item(ItemId::LINKENS_SPHERE)
        .item(ItemId::LOTUS_ORB)
        .item("item_black_king_bar");
    invoke_orbs(&mut s, inv, [Q, Q, Q]);

    // Linken's blocks cast.
    s.hero(inv).cast_on(Ab::COLD_SNAP, foe).until_cast();
    s.advance(100.ms());
    s.observe(foe).has_effect(Ef::COLD_SNAP).assert_false();
    s.observe(foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "Linken's Sphere: 14 s of cooldown, less the time since",
            13.7.s()..=14.0.s(),
        ));

    // Drop Linken's at foe's own spot (instant) so Lotus Orb reflects Cold Snap onto Invoker.
    s.hero(foe)
        .drop_item(ItemId::LINKENS_SPHERE, arena_east(450));
    s.advance(100.ms());
    s.hero(inv).refresh_hero(true, true);
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.hero(inv)
        .cast_on(Ab::COLD_SNAP, foe)
        .until_effect(foe, Ef::COLD_SNAP);
    s.observe(inv).has_effect(Ef::COLD_SNAP).assert_true();
    s.observe(inv).stunned.assert_true();

    // Wait out Lotus & Cold Snap, then verify Basic dispel (Lotus self-cast) removes Cold Snap!
    s.advance(6.2.s());
    s.hero(foe).refresh_hero(true, true);
    s.hero(inv).refresh_hero(true, true);
    s.hero(inv)
        .cast_on(Ab::COLD_SNAP, foe)
        .until_effect(foe, Ef::COLD_SNAP);
    s.wait_status_end(foe, dotaoss_proto::StatusFlags::STUNNED);
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.observe(foe).has_effect(Ef::COLD_SNAP).assert_false();

    // BKB activation performs a Basic dispel (removing Cold Snap), and casting Cold Snap onto
    // an already-BKB'd enemy fails to apply or damage.
    s.advance(6.2.s());
    s.hero(inv).refresh_hero(true, true);
    s.hero(inv)
        .cast_on(Ab::COLD_SNAP, foe)
        .until_effect(foe, Ef::COLD_SNAP);
    s.wait_status_end(foe, dotaoss_proto::StatusFlags::STUNNED);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.observe(foe).debuff_immune.assert_true();
    s.observe(foe).has_effect(Ef::COLD_SNAP).assert_false();
    let m_bkb = s.checkpoint();
    s.hero(inv).attack(foe).until_hit_on(foe);
    s.hero(inv).stop();
    s.observe(foe).stunned.assert_false();
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::COLD_SNAP)
        .assert_eq(0);
}

#[test]
fn invoker_cold_snap_duration_is_unaffected_by_status_resistance() {
    // Verified on live Dota 7029: Cold Snap debuff duration (Q8 = 5.8s) is NOT reduced by
    // Sange & Yasha (16% Status Resistance -> would be 4.872s if reduced; remains active at +5.2s).
    let (mut s, [inv, foe_ctrl, foe_sr]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .level(25)
            .skills(&[(Q, 8), (W, 8), (E, 8)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(400)
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .level(1)
            .offset(400, 150)
            .item(ItemId::HEART)
            .item(ItemId::SANGE_AND_YASHA),
    ])
    .passive()
    .build();
    invoke_orbs(&mut s, inv, [Q, Q, Q]);

    s.hero(inv)
        .cast_on(Ab::COLD_SNAP, foe_ctrl)
        .until_effect(foe_ctrl, Ef::COLD_SNAP);
    s.hero(inv).refresh_hero(true, true);
    s.hero(inv)
        .cast_on(Ab::COLD_SNAP, foe_sr)
        .until_effect(foe_sr, Ef::COLD_SNAP);

    // At +5.2s (> 4.872s, < 5.8s): BOTH still have Cold Snap; by +6.1s both expired.
    s.advance(5.2.s());
    s.observe(foe_ctrl).has_effect(Ef::COLD_SNAP).assert_true();
    s.observe(foe_sr).has_effect(Ef::COLD_SNAP).assert_true();
    s.advance(900.ms());
    s.observe(foe_ctrl).has_effect(Ef::COLD_SNAP).assert_false();
    s.observe(foe_sr).has_effect(Ef::COLD_SNAP).assert_false();
}

#[test]
fn invoker_ghost_walk_scaling_aura_linger_invis_break_true_sight_and_aoe_immunity() {
    // Ghost Walk (QQW): 175 mana, 40s CD, 50s dur, 450 AoE (NOT widened by Gleipnir +60).
    // Q1/W1: self MS -20% (280 -> 224), enemy slow -20% (325 -> 260), 2.0s aura linger.
    // Q8/W8: self MS +15% (280 -> 322), enemy slow -55% (325 -> 146.25).
    // Orbs & Invoke keep Ghost Walk invis; attacking breaks it; Dust reveals without breaking buff.
    let (mut s, [inv, foe]) = invoker_passive_vs(HeroId::SVEN, 300, 25, &[(Q, 1), (W, 1), (E, 1)]);
    s.hero(foe).item("item_dust");
    invoke_orbs(&mut s, inv, [Q, Q, W]);

    s.set_mana(inv, 400);
    s.hero(inv)
        .cast(Ab::GHOST_WALK)
        .until_effect(inv, Ef::GHOST_WALK);
    s.observe(inv).mana.assert_in(Interval::data(
        "Ghost Walk costs 175 mana (400 -> ~225)",
        223..=230,
    ));
    s.observe(inv)
        .ability(Ab::GHOST_WALK)
        .cooldown
        .assert_in(Interval::data(
            "Ghost Walk CD = 40s",
            39750.ms()..=40050.ms(),
        ));
    s.advance(150.ms());
    s.observe(inv).invisible.assert_true();
    s.observe(foe).has_effect(Ef::GHOST_WALK_SLOW).assert_true();
    s.observe(foe)
        .move_speed
        .assert_ratio(325 * 80, 100, "Q1 Ghost Walk enemy slow -20% (260)");

    // Orbs & Invoke do NOT break Ghost Walk; 3x Q removes Wex MS bonus -> pure -20% (224).
    for _ in 0..3 {
        press_orb(&mut s, inv, Q);
    }
    s.hero(inv).refresh_hero(true, true);
    press_invoke(&mut s, inv);
    s.observe(inv).has_effect(Ef::GHOST_WALK).assert_true();
    s.observe(inv).invisible.assert_true();
    s.observe(inv).move_speed.assert_eq(fx(224));

    // Aura fade linger = 2.0s after foe leaves 450 AoE (clears Q1 slow before Q8 test).
    s.hero(foe).at(arena_east(1000)).hold();
    s.advance(1.5.s());
    s.observe(foe).has_effect(Ef::GHOST_WALK_SLOW).assert_true();
    s.advance(800.ms());
    s.observe(foe)
        .has_effect(Ef::GHOST_WALK_SLOW)
        .assert_false();

    // Upgrade to Q8/W8 and recast Ghost Walk: 3x Q -> pure +15% self MS (322), fresh entry -> -55% slow (146.25).
    s.hero(inv)
        .skills(&[(Q, 7), (W, 7)])
        .refresh_hero(true, true);
    invoke_orbs(&mut s, inv, [Q, Q, W]);
    s.hero(inv)
        .cast(Ab::GHOST_WALK)
        .until_effect(inv, Ef::GHOST_WALK);
    for _ in 0..3 {
        press_orb(&mut s, inv, Q);
    }
    // Gleipnir (+60 AoE) does NOT widen Ghost Walk's 450 aura radius (494u > 474u -> not slowed).
    s.hero(inv).item("item_gungir");
    s.hero(foe).at(arena_east(494)).hold();
    s.advance(400.ms());
    s.observe(inv).move_speed.assert_eq(fx(322));
    s.observe(foe)
        .has_effect(Ef::GHOST_WALK_SLOW)
        .assert_false();

    // Move foe inside 450 AoE -> Q8 slow -55% (146.25); Dust reveals without removing Ghost Walk; attack breaks it.
    s.hero(foe)
        .at(arena_east(250))
        .hold()
        .use_item("item_dust")
        .until_cast();
    s.advance(300.ms());
    s.observe(foe)
        .move_speed
        .assert_ratio(325 * 45, 100, "Q8 Ghost Walk enemy slow -55% (146.25)");
    s.observe(inv).has_effect(Ef::GHOST_WALK).assert_true();
    s.hero(inv).attack(foe).until_hit_on(foe);
    s.observe(inv).has_effect(Ef::GHOST_WALK).assert_false();
    s.observe(inv).invisible.assert_false();
}

#[test]
fn invoker_tornado_rank_scaling_dispel_landing_damage_l10l_cd_and_aoe() {
    // Tornado (WWQ): 140 mana, 27s CD (22s with L10L `TalentSlot::of::<0>()`), 200 AoE (+60 Gleipnir).
    // Q1/W1: 1.2s lift, 95 * 0.73 = 69.35 (69..=70); Q8/W8 + Kaya: 410 * 1.06 * 0.73 = 317.26 (317..=318), 2.6s lift.
    let (mut s, [inv, foe]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .level(25)
            .skills(&[(Q, 1), (W, 1), (E, 1)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(450)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    invoke_orbs(&mut s, inv, [W, W, Q]);

    s.hero(foe)
        .learn(Ab::WARCRY, 1)
        .cast(Ab::WARCRY)
        .until_effect(foe, Ef::WARCRY);

    s.set_mana(inv, 400);
    let m1 = s.checkpoint();
    s.hero(inv)
        .cast_on(Ab::TORNADO, arena_east(450))
        .until_cast();
    s.observe(inv).mana.assert_in(Interval::data(
        "Tornado costs 140 mana (400 -> ~260)",
        258..=265,
    ));
    s.observe(inv)
        .ability(Ab::TORNADO)
        .cooldown
        .assert_in(Interval::data(
            "Tornado base CD = 27s",
            26750.ms()..=27050.ms(),
        ));
    s.wait_effect(foe, Ef::INVOKER_TORNADO);
    s.observe(foe).invulnerable.assert_true();
    s.observe(foe).has_effect(Ef::WARCRY).assert_false();
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::TORNADO)
        .assert_eq(0);
    s.advance(900.ms());
    s.observe(foe).has_effect(Ef::INVOKER_TORNADO).assert_true();
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::TORNADO)
        .assert_eq(0);
    s.advance(600.ms());
    s.observe(foe)
        .has_effect(Ef::INVOKER_TORNADO)
        .assert_false();
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::TORNADO)
        .assert_in(Interval::data("Q1/W1 Tornado 95 * 0.73 = 69.35", 69..=70));

    // Q8/W8 + L10L (`TalentSlot::of::<0>()` -5s CD -> 22s) + Kaya (+6%): 410 * 1.06 * 0.73 = 317.26, lift 2.6s.
    s.hero(inv)
        .skills(&[(Q, 7), (W, 7)])
        .talent(TalentSlot::of::<0>())
        .item("item_kaya")
        .refresh_hero(true, true);
    let m8 = s.checkpoint();
    s.hero(inv)
        .cast_on(Ab::TORNADO, arena_east(450))
        .until_cast();
    s.observe(inv)
        .ability(Ab::TORNADO)
        .cooldown
        .assert_in(Interval::data(
            "L10L Tornado CD = 22s",
            21750.ms()..=22050.ms(),
        ));
    s.wait_effect(foe, Ef::INVOKER_TORNADO);
    s.advance(2.3.s());
    s.observe(foe).has_effect(Ef::INVOKER_TORNADO).assert_true();
    s.advance(600.ms());
    s.observe(foe)
        .has_effect(Ef::INVOKER_TORNADO)
        .assert_false();
    s.observe_damage_since(m8, foe)
        .by_ability(Ab::TORNADO)
        .assert_in(Interval::data(
            "Q8/W8 Tornado + Kaya 410*1.06*0.73 = 317.26",
            317..=318,
        ));

    // Gleipnir (+60 AoE) widens Tornado width from 200 to 260 (+24 hull = 284).
    s.hero(inv).item("item_gungir").refresh_hero(true, true);
    s.hero(foe).at(arena_offset(500, 245)).hold();
    s.hero(inv)
        .cast_on(Ab::TORNADO, arena_east(800))
        .until_effect(foe, Ef::INVOKER_TORNADO);
    s.observe(foe).has_effect(Ef::INVOKER_TORNADO).assert_true();
}

#[test]
fn invoker_tornado_early_dispel_bkb_and_status_resistance() {
    // 1. BKB prevents Tornado lift (not invulnerable, 0 damage).
    // 2. Oracle Fortune's End dispelling Tornado early deals landing damage immediately (299..=300).
    // 3. Status Resistance (Sange & Yasha 16%) reduces Q8 Tornado lift from 2.6s to 2.184s:
    //    control hero at same x is still lifted at +2.35s while S&Y hero has already landed.
    let (mut s, [inv, foe, oracle, foe_sr]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .level(25)
            .skills(&[(Q, 8), (W, 8), (E, 8)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(350)
            .item(ItemId::HEART)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::ORACLE)
            .level(6)
            .offset(350, 260)
            .skills(&[(Ab::FORTUNES_END, 4)]),
        Seat::dire(HeroId::AXE)
            .level(1)
            .offset(350, -100)
            .item(ItemId::HEART)
            .item(ItemId::SANGE_AND_YASHA),
    ])
    .passive()
    .build();
    invoke_orbs(&mut s, inv, [W, W, Q]);

    // 1. BKB prevents lift & damage on foe; simultaneously test S&Y (foe_sr) landing at 2.184s vs control later.
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(inv)
        .cast_on(Ab::TORNADO, arena_east(500))
        .until_cast();
    s.advance(600.ms());
    s.observe(foe).invulnerable.assert_false();
    s.observe(foe).stunned.assert_false();
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::TORNADO)
        .assert_eq(0);
    // S&Y Axe (hit at ~0.2s) has 2.6 * 0.84 = 2.184s lift: still lifted at +1.5s, landed by +2.4s!
    s.observe(foe_sr).invulnerable.assert_true();
    s.advance(1.1.s()); // +1.7s after cast (~1.5s after hit)
    s.observe(foe_sr).invulnerable.assert_true();
    s.advance(900.ms()); // +2.6s after cast (~2.4s after hit > 2.184s, < 2.6s)
    s.observe(foe_sr).invulnerable.assert_false();

    // 2. Wait BKB off; cast Tornado on un-BKB'd Sven (control: 2.6s lift) and dispel early with Oracle!
    s.advance(7.5.s());
    s.hero(inv).refresh_hero(true, true);
    let m_disp = s.checkpoint();
    s.hero(inv)
        .cast_on(Ab::TORNADO, arena_east(500))
        .until_effect(foe, Ef::INVOKER_TORNADO);
    s.advance(400.ms());
    s.hero(oracle)
        .cast_on(Ab::FORTUNES_END, oracle)
        .until_cast();
    s.advance(300.ms());
    s.hero(oracle).stop();
    s.wait_effect_end(foe, Ef::INVOKER_TORNADO);
    s.observe_damage_since(m_disp, foe)
        .by_ability(Ab::TORNADO)
        .assert_in(Interval::data(
            "Early-dispelled Tornado lands for 299.3",
            299..=300,
        ));
}

#[test]
fn invoker_emp_rank_scaling_delay_mana_burn_restore_kaya_and_aoe() {
    // EMP (WWW): 125 mana, 27s CD, 2.9s delay, 675 AoE (+60 Gleipnir -> 735).
    // W1: 100 burn, 60 * 0.73 = 43.8 (43..=44), 25 mana restored.
    // W8 + Kaya: 625 burn, 375 * 1.06 * 0.73 = 290.18 (290..=291), 156.25 mana restored.
    let (mut s, [inv, foe]) = invoker_passive_vs(HeroId::SVEN, 400, 25, &[(Q, 1), (W, 1), (E, 1)]);
    s.hero(foe)
        .item(ItemId::HEART)
        .item("item_soul_booster")
        .item("item_soul_booster")
        .refresh_hero(true, true);
    invoke_orbs(&mut s, inv, [W, W, W]);

    s.set_mana(inv, 400);
    s.set_mana(foe, 800);
    let m1 = s.checkpoint();
    s.hero(inv).cast_on(Ab::EMP, arena_east(400)).until_cast();
    s.observe(inv).mana.assert_in(Interval::data(
        "EMP costs 125 mana (400 -> ~275)",
        273..=280,
    ));
    s.observe(inv)
        .ability(Ab::EMP)
        .cooldown
        .assert_in(Interval::data("EMP CD = 27s", 26750.ms()..=27050.ms()));
    s.set_mana(inv, 100);
    s.advance(2.4.s());
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::EMP)
        .assert_eq(0);
    s.observe(foe)
        .mana
        .assert_in(Interval::data("EMP not detonated at 2.4s", 800..=812));
    s.advance(700.ms());
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::EMP)
        .assert_in(Interval::data("W1 EMP 60 * 0.73 = 43.8", 43..=44));
    s.observe(foe).mana.assert_in(Interval::data(
        "W1 EMP burned 100 mana (800 -> ~702)",
        698..=712,
    ));
    s.observe(inv).mana.assert_in(Interval::data(
        "W1 EMP restored 25 mana (+ ~18.5 regen)",
        139..=149,
    ));

    // W8 + Kaya (+6%): 625 burn, 375 * 1.06 * 0.73 = 290.18 dmg, 156.25 mana restored.
    s.hero(inv)
        .skills(&[(W, 7)])
        .item("item_kaya")
        .refresh_hero(true, true);
    s.set_mana(foe, 800);
    let m8 = s.checkpoint();
    s.hero(inv).cast_on(Ab::EMP, arena_east(400)).until_cast();
    s.set_mana(inv, 100);
    s.advance(3.1.s());
    s.observe_damage_since(m8, foe)
        .by_ability(Ab::EMP)
        .assert_in(Interval::data(
            "W8 EMP + Kaya 375*1.06*0.73 = 290.18",
            290..=291,
        ));
    s.observe(foe).mana.assert_in(Interval::data(
        "W8 EMP burned 625 mana (800 -> ~178)",
        173..=190,
    ));
    s.observe(inv).mana.assert_in(Interval::data(
        "W8 EMP restored 156 mana (+ ~32 regen)",
        280..=298,
    ));

    // Gleipnir (+60 AoE) widens EMP from 675 to 735 (+24 hull = 759): target at 715u is hit!
    s.hero(inv).item("item_gungir").refresh_hero(true, true);
    s.hero(foe).at(arena_east(1115)).hold();
    s.set_mana(foe, 800);
    let m_aoe = s.checkpoint();
    s.hero(inv).cast_on(Ab::EMP, arena_east(400)).until_cast();
    s.advance(3.1.s());
    s.observe_damage_since(m_aoe, foe)
        .by_ability(Ab::EMP)
        .assert_in(Interval::data(
            "Gleipnir-widened EMP hits at 715u",
            290..=291,
        ));
}

#[test]
fn invoker_emp_creeps_zero_mana_and_bkb() {
    // 1. EMP burns ranged creep mana and damages it, but restores 0 mana to Invoker.
    // 2. Hero with 0 mana takes 0 EMP damage.
    // 3. BKB blocks EMP mana burn and damage.
    let (mut s, [inv, foe_zero, foe_bkb]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .level(25)
            .skills(&[(Q, 8), (W, 8), (E, 8)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(400)
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .level(1)
            .offset(400, 150)
            .item(ItemId::HEART)
            .item("item_soul_booster")
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();
    invoke_orbs(&mut s, inv, [W, W, W]);

    let creep = s.spawn_demo_lane_creep(
        inv,
        Team::Dire,
        UnitKind::CreepRanged,
        CreepTier::Normal,
        arena_offset(400, -150),
    );
    s.unit(creep)
        .root_self(10.s())
        .hold()
        .at(arena_offset(400, -150));
    s.set_mana(foe_zero, 0);
    s.set_mana(foe_bkb, 500);

    let m = s.checkpoint();
    s.hero(inv).cast_on(Ab::EMP, arena_east(400)).until_cast();
    s.advance(2.5.s());
    s.set_mana(inv, 10);
    s.set_mana(foe_zero, 0);
    s.hero(foe_bkb).use_item("item_black_king_bar").until_cast();
    s.advance(600.ms());

    s.observe(creep)
        .mana
        .assert_in(Interval::data("ranged creep mana burned to ~0", 0..=5));
    s.observe_damage_since(m, foe_zero)
        .by_ability(Ab::EMP)
        .assert_eq(0);
    s.observe_damage_since(m, foe_bkb)
        .by_ability(Ab::EMP)
        .assert_eq(0);
    s.observe(foe_bkb).mana.assert_in(Interval::data(
        "BKB kept Axe mana (500 - 50 BKB cost)",
        445..=465,
    ));
    s.observe(inv).mana.assert_in(Interval::data(
        "0 mana restored from creep/0-mana/BKB (~14)",
        10..=20,
    ));
}

#[test]
fn invoker_emp_does_not_hit_target_cycloned_by_tornado() {
    // Verified on live Dota 7029: EMP does NOT affect invulnerable units cycloned by Tornado
    // (0 damage, 0 mana burned), while a grounded control hero in the same EMP takes full burn & damage.
    let (mut s, [inv, foe_lifted, foe_ground]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .level(25)
            .skills(&[(Q, 8), (W, 8), (E, 8)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .offset(400, -100)
            .item(ItemId::HEART)
            .item("item_soul_booster")
            .item("item_soul_booster"),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .offset(400, 220)
            .item(ItemId::HEART)
            .item("item_soul_booster")
            .item("item_soul_booster"),
    ])
    .passive()
    .build();
    invoke_orbs(&mut s, inv, [W, W, Q]);
    invoke_orbs(&mut s, inv, [W, W, W]);
    s.set_mana(foe_lifted, 800);
    s.set_mana(foe_ground, 800);

    let m = s.checkpoint();
    s.hero(inv).cast_on(Ab::EMP, arena_east(400)).until_cast();
    s.advance(1.8.s());
    s.hero(inv)
        .cast_on(Ab::TORNADO, arena_offset(400, -100))
        .until_effect(foe_lifted, Ef::INVOKER_TORNADO);
    s.advance(1.s());
    s.observe(foe_lifted)
        .has_effect(Ef::INVOKER_TORNADO)
        .assert_true();
    // Control (grounded) takes 375 * 0.73 = 273.75 and loses 625 mana.
    s.observe_damage_since(m, foe_ground)
        .by_ability(Ab::EMP)
        .assert_in(Interval::data(
            "Control grounded Sven takes 273..=274 EMP dmg",
            273..=274,
        ));
    // Lifted Sven is invulnerable -> 0 EMP dmg and keeps ~800 mana.
    s.observe_damage_since(m, foe_lifted)
        .by_ability(Ab::EMP)
        .assert_eq(0);
    s.observe(foe_lifted).mana.assert_in(Interval::data(
        "Tornado-lifted Sven keeps ~800 mana",
        798..=812,
    ));
}

#[test]
fn invoker_alacrity_rank_scaling_l15r_duration_dispel_bkb_and_ally_or_spirit() {
    // Alacrity (WWE): 75 mana, 15s CD, 9.0s dur, pierces BKB, Basic dispellable.
    // W1/E1: +10 AS & +10 dmg. W8/E8: +94 AS & +94 dmg. L15R (`TalentSlot::of::<3>()`): +25 AS & +25 dmg (+119).
    // Works on self, BKB'd ally hero, and Forged Spirit.
    let (mut s, [inv, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .level(25)
            .skills(&[(Q, 1), (W, 1), (E, 1)]),
        Seat::rad(HeroId::SVEN).level(1).offset(0, 200),
        Seat::dire(HeroId::ORACLE)
            .level(6)
            .east(400)
            .skills(&[(Ab::FORTUNES_END, 4)]),
    ])
    .passive()
    .build();
    invoke_orbs(&mut s, inv, [W, W, E]);

    // L1 bare Sven avg dmg = 65 (base 38 + 24 STR + 3 Wrath of God innate) -> +10 Alacrity = 75.
    s.observe(ally).attack_damage.assert_eq(65);
    s.set_mana(inv, 400);
    s.hero(inv)
        .cast_on(Ab::ALACRITY, ally)
        .until_effect(ally, Ef::ALACRITY);
    s.observe(inv).mana.assert_in(Interval::data(
        "Alacrity costs 75 mana (400 -> ~325)",
        323..=330,
    ));
    s.observe(inv)
        .ability(Ab::ALACRITY)
        .cooldown
        .assert_in(Interval::data("Alacrity CD = 15s", 14750.ms()..=15050.ms()));
    s.observe(ally).attack_damage.assert_eq(75);

    // Duration = 9.0s: present at +8.5s, gone by +9.3s.
    s.advance(8.5.s());
    s.observe(ally).has_effect(Ef::ALACRITY).assert_true();
    s.advance(800.ms());
    s.observe(ally).has_effect(Ef::ALACRITY).assert_false();
    s.observe(ally).attack_damage.assert_eq(65);

    // W8/E8 + L15R (`TalentSlot::of::<3>()` +25 -> +119 dmg) pierces ally BKB (Sven + BKB = 101 -> 220).
    s.hero(inv)
        .skills(&[(Q, 7), (W, 7), (E, 7)])
        .talent(TalentSlot::of::<3>())
        .refresh_hero(true, true);
    s.hero(ally)
        .item("item_black_king_bar")
        .use_item("item_black_king_bar")
        .until_cast();
    s.observe(ally).debuff_immune.assert_true();
    s.hero(inv)
        .cast_on(Ab::ALACRITY, ally)
        .until_effect(ally, Ef::ALACRITY);
    s.observe(ally).attack_damage.assert_eq(220);

    // Enemy Basic dispel (Oracle Fortune's End) removes Alacrity once BKB fades.
    s.advance(9.2.s());
    s.hero(inv).refresh_hero(true, true);
    s.hero(inv)
        .cast_on(Ab::ALACRITY, ally)
        .until_effect(ally, Ef::ALACRITY);
    s.hero(foe).cast_on(Ab::FORTUNES_END, ally).until_cast();
    s.advance(300.ms());
    s.hero(foe).stop();
    s.wait_effect_end(ally, Ef::ALACRITY);
    s.observe(ally).attack_damage.assert_eq(101);

    // Alacrity works on Invoker's Forged Spirit (+119 dmg on top of 90 = 209).
    invoke_orbs(&mut s, inv, [E, E, Q]);
    s.hero(inv).cast(Ab::FORGE_SPIRIT).until_cast();
    let spirit = s.summoned(inv, Ab::FORGE_SPIRIT, super::FORGED_SPIRIT_KEY, 0);
    s.observe(spirit).attack_damage.assert_eq(90);
    s.hero(inv)
        .refresh_hero(true, true)
        .cast_on(Ab::ALACRITY, spirit)
        .until_effect(spirit, Ef::ALACRITY);
    s.observe(spirit).attack_damage.assert_eq(209);
}

#[test]
fn ghost_walk_lets_invoker_walk_through_units() {
    // Live, an invisible Invoker has no unit collision and walks straight through three Lions
    // who stand shoulder to shoulder. dotaoss takes him around them.
    let (mut s, [inv, _, _, _]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .level(25)
            .skills(&[(Q, 7), (W, 7), (E, 7)]),
        Seat::dire(HeroId::LION).at(arena_offset(200, 0)),
        Seat::dire(HeroId::LION).at(arena_offset(200, 60)),
        Seat::dire(HeroId::LION).at(arena_offset(200, -60)),
    ])
    .no_auto_attack()
    .build();
    invoke_orbs(&mut s, inv, [Q, Q, W]);
    // Control: seen, he collides in both engines.
    s.observe(inv).phased.assert_false();
    s.hero(inv)
        .cast(Ab::GHOST_WALK)
        .until_effect(inv, Ef::GHOST_WALK);
    s.observe(inv).phased.assert_true();
}

#[test]
fn emp_does_not_restore_mana_from_enemy_illusions() {
    let (mut s, [inv_illu, inv_ctrl, foe_illu, _foe_ctrl]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .level(25)
            .skills(&[(Q, 1), (W, 7), (E, 1)]),
        Seat::rad(HeroId::INVOKER)
            .offset(0, 1200)
            .level(25)
            .skills(&[(Q, 1), (W, 7), (E, 1)]),
        Seat::dire(HeroId::SVEN)
            .east(400)
            .level(1)
            .item(ItemId::MANTA)
            .item("item_soul_booster"),
        Seat::dire(HeroId::SVEN)
            .offset(400, 1200)
            .level(1)
            .item("item_soul_booster"),
    ])
    .passive()
    .build();
    invoke_orbs(&mut s, inv_illu, [W, W, W]);
    invoke_orbs(&mut s, inv_ctrl, [W, W, W]);

    // Spawn 2 Sven Manta illusions at east(400), then move real foe_illu far outside EMP radius first
    // so teleporting the illusions to (400, +/-80) never collides with the caster's hull.
    s.hero(foe_illu).use_item(ItemId::MANTA).until_cast();
    s.advance(250.ms());
    let ill0 = s.illusion(foe_illu, 0);
    let ill1 = s.illusion(foe_illu, 1);
    s.hero(foe_illu).at(arena_east(1500)).hold();
    s.unit(ill0).at(arena_offset(400, 80)).hold();
    s.unit(ill1).at(arena_offset(400, -80)).hold();
    s.advance(100.ms());

    // Set both Invokers to 300 mana and cast W7 EMP (125 mana -> 175 mana; burns 550 mana, 25% restore = +137 per real hero).
    s.set_mana(inv_ctrl, 300);
    s.set_mana(inv_illu, 300);
    s.hero(inv_ctrl)
        .cast_on(Ab::EMP, arena_offset(400, 1200))
        .until_cast();
    s.hero(inv_illu)
        .cast_on(Ab::EMP, arena_east(400))
        .until_cast();
    s.advance(3.1.s());

    // Control: 175 post-cast + ~137 restored from real Sven + ~25 natural regen (~335..350 mana).
    s.observe(inv_ctrl).mana.assert_in(Interval::data(
        "control: real hero EMP burn restores ~137 mana from 175 + 3.1s regen",
        315..=370,
    ));
    // Burning ONLY 2 enemy Manta illusions restores 0 mana (175 + ~25 natural regen = ~195..215, NOT ~470!).
    s.observe(inv_illu).mana.assert_in(Interval::data(
        "illusions restore 0 EMP mana (175 + natural regen only over 3.1s)",
        185..=230,
    ));
}

/// Invoker with level 7 orbs, and what he is to invoke ready in his first slot.
fn invoker_with(orbs: [Ab; 3], foe: SeatSpec) -> (TestServer, [SeatHandle; 2]) {
    let (mut s, [invoker, foe]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .level(25)
            .skills(&[(Ab::QUAS, 7), (Ab::WEX, 7), (Ab::EXORT, 7)])
            .item(ItemId::HEART),
        foe,
    ])
    .facing_each_other()
    .passive()
    .build();
    for orb in orbs {
        s.hero(invoker).cast(orb);
        s.advance(66.ms());
    }
    s.hero(invoker).cast(Ab::INVOKE).until_cast();
    s.advance(100.ms());
    (s, [invoker, foe])
}

#[test]
#[ignore = "pv3 RED: a unit's own damage sets off the Cold Snap on it"]
fn cold_snap_is_not_set_off_by_the_damage_a_unit_deals_itself() {
    let pudge = Seat::dire(HeroId::PUDGE)
        .east(600)
        .level(20)
        .skills(&[(Ab::ROT, 4)])
        .item(ItemId::HEART);
    let (mut s, [invoker, pudge]) = invoker_with([Ab::QUAS, Ab::QUAS, Ab::QUAS], pudge);
    s.hero(invoker).cast_on(Ab::COLD_SNAP, pudge).until_cast();
    s.advance(900.ms());
    s.observe(pudge).stunned.assert_false();
    let mark = s.checkpoint();
    // Rot takes 24 magical damage from Pudge himself every 0.2 s, over the trigger of 10.
    s.hero(pudge).cast(Ab::ROT);
    s.advance(1.s());
    s.observe_damage_since(mark, pudge)
        .by_ability(Ab::ROT)
        .assert_gt(0);
    s.observe_damage_since(mark, pudge)
        .by_ability(Ab::COLD_SNAP)
        .assert_eq(0);
}
