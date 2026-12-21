//! Great Cleave (W) and Warcry (E) tests for Sven:
//! - Great Cleave: ranks 1..=4 (60/70/80/90%), L15L (+25% -> 115%), cone geometry (behind misses),
//!   pierces BKB, Break disables, Gleipnir `cleave_distance` (700 -> 775u), stacks with Battle Fury,
//!   Manta illusion does NOT cleave.
//! - Warcry: ranks 1..=4 armor (+5/8/11/14) & MS (+6/9/12/15%) & CD (36/32/28/24s), heroes-only
//!   (not lane creeps), L10R (+3.5s -> 11.5s), L20L (+8 armor -> +22), basic dispellable without Shard,
//!   Shard (+200r -> 900u, +3% MS -> 18%, undispellable, 350 physical barrier check before/after dispel),
//!   IMMEDIATE cast during TP Scroll (`pv3 RED`).

use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, StatusFlags, TalentSlot, Team, Vec2,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

use dotaoss_scenarios::helpers::fx;

#[test]
fn great_cleave_ranks_geometry_bkb_break_l15l_gleipnir_battle_fury_and_manta() {
    // Use ranged Crystal Maiden for cleave targets so melee innate damage block (50% 16-block) never adds noise!
    let (mut s, [sven, primary, in_cone, far_cone, behind]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(18)
            .item(ItemId::MANTA)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(120)
            .level(15)
            .items([ItemId::HEART; 2])
            .passive(),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .at(arena_offset(320, -40))
            .level(15)
            .items([ItemId::HEART; 2])
            .item("item_black_king_bar")
            .passive(),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .at(arena_east(755))
            .level(15)
            .items([ItemId::HEART; 2])
            .passive(),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .at(arena_east(-200))
            .level(15)
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .facing_each_other()
    .build();

    // L18 Sven + Manta (+10 STR -> STR=93): attack dmg ~161 (160..162).
    // L15 CM armor = 0 + (16 + 14*1.8)/6 = 6.867 -> phys mult = 1 - (0.06*6.867)/(1+0.06*6.867) = 0.708.
    // Ranks 1..=4 (60/70/80/90%): 161 * 0.708 * pct -> ~68/80/91/103.
    for (lo, hi) in [(64, 73), (75, 85), (86, 96), (97, 108)] {
        s.hero(sven).learn(Ab::GREAT_CLEAVE, 1);
        let m = s.checkpoint();
        s.hero(sven).attack(primary).until_hit_on(primary);
        s.hero(sven).stop();
        s.observe_damage_since(m, in_cone)
            .total()
            .assert_in(Interval::data(
                "Great Cleave rank damage on ranged in_cone",
                lo..=hi,
            ));
        s.observe_damage_since(m, behind).total().assert_eq(0);
    }

    // Pierces BKB on in_cone!
    s.hero(in_cone).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(sven).attack(primary).until_hit_on(primary);
    s.hero(sven).stop();
    s.observe_damage_since(m_bkb, in_cone)
        .total()
        .assert_in(Interval::data("Great Cleave pierces BKB (~103)", 97..=108));

    // Bare R4 cleave_distance = 700 (+24 hull = 724 < 755): misses far_cone at 755u.
    s.observe_damage_since(m_bkb, far_cone).total().assert_eq(0);

    // Break disables Great Cleave completely!
    s.apply_silver_edge_break(sven);
    s.observe(sven).broken.assert_true();
    let m_brk = s.checkpoint();
    s.hero(sven).attack(primary).until_hit_on(primary);
    s.hero(sven).stop();
    s.observe_damage_since(m_brk, in_cone).total().assert_eq(0);
    s.wait_status_end(sven, StatusFlags::BROKEN);

    // L15L (+25% -> 115%: 161*0.708*1.15 = ~131) + Gleipnir (+75 distance -> 775u hits far_cone at 755u!).
    s.hero(sven)
        .talent(TalentSlot::of::<2>())
        .item("item_gungir");
    let m_gl = s.checkpoint();
    s.hero(sven).attack(primary).until_hit_on(primary);
    s.hero(sven).stop();
    s.observe_damage_since(m_gl, in_cone)
        .total()
        .assert_in(Interval::data("L15L Great Cleave 115% (~131)", 125..=138));
    s.observe_damage_since(m_gl, far_cone)
        .total()
        .assert_in(Interval::data(
            "Gleipnir Great Cleave reaches 755u (~131)",
            125..=138,
        ));

    // Battle Fury (+50 dmg in 7.42a -> 211 dmg, +70% cleave) stacks with Great Cleave 115%!
    // 211 * 0.708 * (1.15 + 0.70) = ~276!
    s.hero(sven).item(ItemId::BATTLE_FURY);
    let m_bf = s.checkpoint();
    s.hero(sven).attack(primary).until_hit_on(primary);
    s.hero(sven).stop();
    s.observe_damage_since(m_bf, in_cone)
        .total()
        .assert_in(Interval::data(
            "Great Cleave 115% + Battle Fury 70% stacks (~276)",
            262..=290,
        ));

    // Manta illusion does NOT cleave! (Keep primary clear at east(180) so illusions at ARENA_WEST don't collide.)
    s.hero(primary).at(arena_east(950)).hold();
    s.hero(sven).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let illu0 = s.illusion(sven, 0);
    let illu1 = s.illusion(sven, 1);
    s.unit(illu0).hold();
    s.unit(illu1).hold();
    s.hero(primary).at(arena_east(180)).hold();
    s.advance(100.ms());
    let m_illu = s.checkpoint();
    s.unit(illu0).attack(primary).until_hit_on(primary);
    s.unit(illu0).stop();
    s.observe_damage_since(m_illu, in_cone).total().assert_eq(0);
}

#[test]
fn warcry_ranks_1_to_4_heroes_only_talents_dispel_and_shard_barrier_check() {
    let (mut s, [sven, near_ally, far_ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).level(20).passive(),
        Seat::rad(HeroId::AXE).east(300).level(10).passive(),
        Seat::rad(HeroId::AXE).east(820).level(10).passive(),
        Seat::dire(HeroId::SVEN)
            .east(120)
            .level(15)
            .item(ItemId::DAGON)
            .held()
            .no_auto_attack(),
    ])
    .facing_each_other()
    .build();

    // L20 Sven bare AGI = 18 + 19*2.2 = 59.8 -> armor = 59.8 / 6 = 9.9667.
    // Ranks 1..=4: armor +5/8/11/14, MS +6/9/12/15% (325 -> 344.5 / 354.25 / 364 / 373.75), CD 36/32/28/24s.
    let base_armor = 59.8_f64 / 6.0;
    for (cd_secs, add_arm, ms_pct) in [(36u64, 5, 6), (32, 8, 9), (28, 11, 12), (24, 14, 15)] {
        s.hero(sven).learn(Ab::WARCRY, 1).refresh_hero(true, true);
        s.hero(sven).cast(Ab::WARCRY).until_effect(sven, Ef::WARCRY);
        s.observe(sven)
            .ability(Ab::WARCRY)
            .cooldown
            .assert_in(Interval::data(
                "Warcry rank CD",
                (cd_secs * 1000 - 300).ms()..=(cd_secs * 1000).ms(),
            ));
        let arm_raw = ((base_armor + f64::from(add_arm)) * 65536.0).round() as i32;
        let ms_raw = ((325.0_f64 * (100.0 + f64::from(ms_pct)) / 100.0) * 65536.0).round() as i32;
        s.observe(sven).armor.assert_in(Interval::data(
            "Warcry rank armor",
            Fixed { raw: arm_raw - 300 }..=Fixed { raw: arm_raw + 300 },
        ));
        s.observe(sven).move_speed.assert_in(Interval::data(
            "Warcry rank MS",
            Fixed { raw: ms_raw - 400 }..=Fixed { raw: ms_raw + 400 },
        ));
        s.observe(near_ally).has_effect(Ef::WARCRY).assert_true();
        s.observe(far_ally).has_effect(Ef::WARCRY).assert_false();
        // Basic dispellable without Shard!
        s.dispel(sven, false, true);
        s.observe(sven).has_effect(Ef::WARCRY).assert_false();
    }

    // Heroes only: Radiant lane creep within 200u does NOT receive Warcry.
    let creep = s.spawn_demo_melee_creep(sven, Team::Radiant, arena_offset(0, -180));
    s.advance(100.ms());
    s.hero(sven).refresh_hero(true, true);
    s.hero(sven).cast(Ab::WARCRY).until_effect(sven, Ef::WARCRY);
    s.observe(creep).has_effect(Ef::WARCRY).assert_false();
    s.dispel(sven, false, true);

    // L10R (+3.5s -> 11.5s) + L20L (+8 armor -> +22) + Shard (+200r -> 900u reaches far_ally at 820u,
    // +3% MS -> +18% = 383.5, undispellable, 350 physical barrier!).
    s.hero(sven)
        .talent(TalentSlot::of::<1>())
        .talent(TalentSlot::of::<4>())
        .shard()
        .refresh_hero(true, true)
        .cast(Ab::WARCRY)
        .until_effect(far_ally, Ef::WARCRY);
    let arm_l20_raw = ((base_armor + 22.0) * 65536.0).round() as i32;
    let ms_sh_raw = ((325.0_f64 * 1.18) * 65536.0).round() as i32;
    s.observe(sven).armor.assert_in(Interval::data(
        "L20L Warcry +22 armor",
        Fixed {
            raw: arm_l20_raw - 300,
        }..=Fixed {
            raw: arm_l20_raw + 300,
        },
    ));
    s.observe(sven).move_speed.assert_in(Interval::data(
        "Shard Warcry +18% MS (383.5)",
        Fixed {
            raw: ms_sh_raw - 400,
        }..=Fixed {
            raw: ms_sh_raw + 400,
        },
    ));
    // Physical barrier (350) absorbs enemy physical attack (0 HP damage; timed swing because
    // 0-damage barrier hits do not fire entity_hurt on live Dota).
    s.observe(sven).has_effect(Ef::WARCRY_BARRIER).assert_true();
    let m_phys_pre = s.checkpoint();
    s.hero(foe).attack(sven);
    s.advance(1.0.s());
    s.hero(foe).stop();
    s.observe_damage_since(m_phys_pre, sven)
        .total()
        .assert_eq(0);

    // Magical Dagon 1 bypasses physical barrier (~280 dmg)!
    let m_mag = s.checkpoint();
    s.hero(foe).use_item_on(ItemId::DAGON, sven).until_cast();
    s.advance(150.ms());
    s.observe_damage_since(m_mag, sven)
        .total()
        .assert_in(Interval::data(
            "Magical Dagon 1 bypasses Shard Warcry physical barrier (~280)",
            265..=295,
        ));

    // Basic dispel on Shard Warcry: WARCRY stays undispellable (WARCRY_BARRIER dispel gap pinned by
    // `warcry_shard_barrier_is_basic_dispellable`).
    s.dispel(sven, false, true);
    s.observe(sven).has_effect(Ef::WARCRY).assert_true();

    // L10R duration = 11.5s (~1.2s elapsed so far): still active at ~9.5s, ended by ~12.5s.
    s.advance(8.3.s());
    s.observe(sven).has_effect(Ef::WARCRY).assert_true();
    s.advance(3.0.s());
    s.observe(sven).has_effect(Ef::WARCRY).assert_false();
}

#[test]
#[ignore = "pv3 RED: Shard Warcry barrier (modifier_sven_warcry_barrier) is basic-dispellable on live 7029 (act=false) while dotaoss hardcodes Dispel::No (got true)"]
fn warcry_shard_barrier_is_basic_dispellable() {
    let (mut s, [sven, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(10)
            .learn(Ab::WARCRY, 4)
            .shard()
            .passive(),
        Seat::dire(HeroId::PUDGE).east(1000).passive(),
    ])
    .build();

    // Control: casting Shard Warcry grants BOTH modifier_sven_warcry and modifier_sven_warcry_barrier.
    s.hero(sven).cast(Ab::WARCRY).until_effect(sven, Ef::WARCRY);
    s.observe(sven).has_effect(Ef::WARCRY_BARRIER).assert_true();

    // Basic dispel keeps modifier_sven_warcry (undispellable) but strips modifier_sven_warcry_barrier on live 7029!
    s.dispel(sven, false, true);
    s.observe(sven).has_effect(Ef::WARCRY).assert_true();
    s.observe(sven)
        .has_effect(Ef::WARCRY_BARRIER)
        .assert_false();
}

#[test]
#[ignore = "pv3 RED: Warcry (IMMEDIATE without IGNORE_CHANNEL) ordered mid-TP Scroll keeps the channel and casts on landing on live 7029 (t=1.0s CD=0 and no Warcry; lands d=0 at (2200,2600); CD=23.3s + Warcry at t=3.7s) vs dotaoss casting at once and cancelling the TP (CD=23.3s + Warcry at t=1.0s; stays at ARENA_WEST)"]
fn warcry_immediate_during_tp_scroll() {
    let (mut s, [sven, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(10)
            .learn(Ab::WARCRY, 4)
            .item("item_tpscroll")
            .passive(),
        Seat::dire(HeroId::PUDGE).east(1000).passive(),
    ])
    .build();
    let landing = Vec2::from_ints(2200, 2600);
    s.hero(sven).refresh_hero(true, true);
    s.hero(sven)
        .use_item_on("item_tpscroll", landing)
        .until_cast();
    s.advance(300.ms());
    s.hero(sven).cast(Ab::WARCRY);
    s.advance(700.ms());
    // Control: 1.0s into the 3.0s channel the hero has not moved in either engine.
    s.observe(sven).pos.assert_within(
        ARENA_WEST,
        Interval::data("Mid-TP Sven still at ARENA_WEST", fx(0)..=fx(1)),
    );
    // Live defers Warcry behind the channel: no cooldown and no Warcry yet.
    s.observe(sven)
        .ability(Ab::WARCRY)
        .cooldown
        .assert_eq(0.s());
    s.observe(sven).has_effect(Ef::WARCRY).assert_false();
    s.advance(2.7.s());
    s.observe(sven).pos.assert_within(
        landing,
        Interval::data("TP Scroll lands exactly at (2200,2600)", fx(0)..=fx(1)),
    );
    s.observe(sven).has_effect(Ef::WARCRY).assert_true();
    s.observe(sven)
        .ability(Ab::WARCRY)
        .cooldown
        .assert_in(Interval::data(
            "Warcry cast on landing at t=3.0s (24s CD -> 23.3s at t=3.7s)",
            23.2.s()..=23.4.s(),
        ));
}
