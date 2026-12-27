//! Shadowraze (Q/W/E) tests for Shadow Fiend:
//! - All 4 ranks (85/150/215/280 + 20/40/60/80 per stack), exact Near/Mid/Far reaches (200/450/700u),
//!   misses behind, independent 9s CDs, 75 mana, 0% base slow, +2 dmg per soul, L10R (+30/stack),
//!   6s stack refresh, basic dispel, Cyclone, BKB suppresses stacks, Gleipnir radius (250->325),
//!   Shard (-2s CD per real hero ignoring illusions, 12% stacking slow, S&Y status resist),
//!   L25L attack damage (unamped by Kaya; does NOT proc Desolator/Diffusal on live 7029),
//!   cast-point cancel by Stop/Stun, 0-mana reject, and silenced cast rejection RED.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

use dotaoss_scenarios::helpers::fx;

#[test]
fn shadowraze_ranks_1_to_4_reaches_shared_stacks_souls_l10r_refresh_dispel_bkb_and_gleipnir() {
    let (mut s, [sf, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(15)
            .item(ItemId::DAGON_5)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(450)
            .level(15)
            .items([ItemId::HEART; 2])
            .item("item_black_king_bar")
            .item(ItemId::CYCLONE)
            .passive(),
    ])
    .facing_each_other()
    .build();

    // L15 Pudge + Cyclone (+20 MS, +10 INT): MS = 300, MR ~31.3% (0.687 mult).
    // Ranks 1..=4 on 0-soul SF:
    // Hit 1 raw: 85/150/215/280 -> ~58/103/148/192.
    // Hit 2 raw (+1 stack): 105/190/275/360 -> ~72/131/189/247.
    for (h1_lo, h1_hi, h2_lo, h2_hi) in [
        (55, 63, 69, 77),
        (99, 109, 126, 138),
        (143, 155, 183, 196),
        (187, 200, 242, 256),
    ] {
        s.hero(sf).learn(Ab::RAZE_NEAR, 1).refresh_hero(true, true);
        s.dispel(foe, false, false);
        let m1 = s.checkpoint();
        s.hero(sf).cast(Ab::RAZE_MID).until_cast();
        s.observe_damage_since(m1, foe)
            .by_ability(Ab::RAZE_MID)
            .assert_in(Interval::data("Raze hit 1 damage", h1_lo..=h1_hi));
        s.observe(foe).has_effect(Ef::SHADOWRAZE).assert_true();
        // Base Raze has 0% slow (Pudge + Cyclone = 300 MS)!
        s.observe(foe).move_speed.assert_eq(fx(300));
        // 9s CD on Raze Mid, 0s on Raze Near & Far (independent CDs!).
        s.observe(sf)
            .ability(Ab::RAZE_MID)
            .cooldown
            .assert_in(Interval::data("Raze Mid 9s CD", 8.6.s()..=9.0.s()));
        s.observe(sf)
            .ability(Ab::RAZE_NEAR)
            .cooldown
            .assert_eq(0.ms());
        s.observe(sf)
            .ability(Ab::RAZE_FAR)
            .cooldown
            .assert_eq(0.ms());

        s.hero(sf).refresh_hero(true, true);
        let m2 = s.checkpoint();
        s.hero(sf).cast(Ab::RAZE_MID).until_cast();
        s.observe_damage_since(m2, foe)
            .by_ability(Ab::RAZE_MID)
            .assert_in(Interval::data("Raze hit 2 (+1 stack)", h2_lo..=h2_hi));
    }

    // Exact Near (200u) & Far (700u) reaches + misses behind (-200u).
    s.dispel(foe, false, false);
    s.hero(foe).at(arena_east(200)).hold();
    s.hero(sf).refresh_hero(true, true);
    let m_near = s.checkpoint();
    s.hero(sf).cast(Ab::RAZE_NEAR).until_cast();
    s.observe_damage_since(m_near, foe)
        .by_ability(Ab::RAZE_NEAR)
        .assert_in(Interval::data("R4 Raze Near at 200u (~192)", 187..=200));

    s.hero(foe).at(arena_east(700)).hold();
    let m_far = s.checkpoint();
    s.hero(sf).cast(Ab::RAZE_FAR).until_cast();
    // Shared stack from Raze Near -> Hit 2 damage (~247)!
    s.observe_damage_since(m_far, foe)
        .by_ability(Ab::RAZE_FAR)
        .assert_in(Interval::data(
            "R4 Raze Far at 700u shares Near stack (~247)",
            242..=256,
        ));

    // Refresh duration: wait 4.0s (< 6.0s), cast Raze Mid (foe at 450u), wait 4.0s more -> still active!
    s.hero(foe).at(arena_east(450)).hold();
    s.advance(4.0.s());
    s.hero(sf)
        .refresh_hero(true, true)
        .cast(Ab::RAZE_MID)
        .until_cast();
    s.advance(4.0.s());
    s.observe(foe).has_effect(Ef::SHADOWRAZE).assert_true();
    s.advance(2.3.s());
    s.observe(foe).has_effect(Ef::SHADOWRAZE).assert_false();

    // Misses behind (-200u):
    s.hero(foe).at(arena_east(-200)).hold();
    let m_beh = s.checkpoint();
    s.hero(sf)
        .refresh_hero(true, true)
        .cast(Ab::RAZE_NEAR)
        .until_cast();
    s.observe_damage_since(m_beh, foe)
        .by_ability(Ab::RAZE_NEAR)
        .assert_eq(0);

    // +2 dmg per soul (kill 4 creeps -> 4 souls -> +8 raw) + L10R (+30/stack -> 110/stack at R4):
    for _ in 0..4 {
        let c = s.spawn_demo_melee_creep(sf, Team::Dire, arena_east(250));
        s.advance(100.ms());
        s.hero(sf)
            .refresh_hero(true, true)
            .use_item_on(ItemId::DAGON_5, c)
            .until_cast();
        s.advance(150.ms());
    }
    s.hero(foe).at(arena_east(450)).hold();
    s.hero(sf)
        .talent(TalentSlot::of::<1>())
        .refresh_hero(true, true);
    // Hit 1: (280 + 8) * 0.687 = ~198. Hit 2 (+110 stack): (280 + 8 + 110) * 0.687 = ~273!
    let ms1 = s.checkpoint();
    s.hero(sf).cast(Ab::RAZE_MID).until_cast();
    s.observe_damage_since(ms1, foe)
        .by_ability(Ab::RAZE_MID)
        .assert_in(Interval::data("R4 Raze + 4 souls hit 1 (~198)", 192..=206));
    let ms2 = s.checkpoint();
    s.hero(sf)
        .refresh_hero(true, true)
        .cast(Ab::RAZE_MID)
        .until_cast();
    s.observe_damage_since(ms2, foe)
        .by_ability(Ab::RAZE_MID)
        .assert_in(Interval::data(
            "R4 Raze + 4 souls + L10R hit 2 (~273)",
            266..=284,
        ));

    // BKB suppresses existing Raze stacks (2 stacks active, yet BKB target takes base 288 * 0.687 * 0.40 = ~79).
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(sf)
        .refresh_hero(true, true)
        .cast(Ab::RAZE_MID)
        .until_cast();
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::RAZE_MID)
        .assert_in(Interval::data(
            "BKB suppresses Raze stacks (~79 base vs ~140 stacked)",
            73..=86,
        ));
    s.wait_status_end(foe, dotaoss_proto::StatusFlags::DEBUFF_IMMUNE);

    // Basic dispel clears SHADOWRAZE; Cyclone dispels SHADOWRAZE.
    s.dispel(foe, false, false);
    s.observe(foe).has_effect(Ef::SHADOWRAZE).assert_false();
    s.hero(sf)
        .refresh_hero(true, true)
        .cast(Ab::RAZE_MID)
        .until_cast();
    s.observe(foe).has_effect(Ef::SHADOWRAZE).assert_true();
    s.hero(foe)
        .use_item_on(ItemId::CYCLONE, foe)
        .until_effect(foe, Ef::CYCLONE);
    s.observe(foe).has_effect(Ef::SHADOWRAZE).assert_false();
    s.wait_effect_end(foe, Ef::CYCLONE);

    // Gleipnir (+75 AoE -> 325 radius): foe at (450, -300) misses bare (300 > 250+24), hits w/ Gleipnir!
    s.hero(foe).at(arena_offset(450, -300)).hold();
    let m_miss = s.checkpoint();
    s.hero(sf)
        .refresh_hero(true, true)
        .cast(Ab::RAZE_MID)
        .until_cast();
    s.observe_damage_since(m_miss, foe)
        .by_ability(Ab::RAZE_MID)
        .assert_eq(0);

    s.hero(sf).item("item_gungir").refresh_hero(true, true);
    let m_hit = s.checkpoint();
    s.hero(sf).cast(Ab::RAZE_MID).until_cast();
    s.observe_damage_since(m_hit, foe)
        .by_ability(Ab::RAZE_MID)
        .assert_in(Interval::data(
            "Gleipnir widened Raze hits at -300u offset (~198)",
            190..=208,
        ));
}

#[test]
fn shadowraze_shard_cd_reduction_ignores_illusions_stacking_slow_and_status_resist() {
    let (mut s, [sf, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(10)
            .learn(Ab::RAZE_NEAR, 1)
            .shard()
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(200)
            .level(10)
            .item(ItemId::MANTA)
            .passive(),
    ])
    .facing_each_other()
    .build();

    // Spawn 2 Pudge Manta illusions clear of Pudge's hull (200, ±80), drop Manta so base MS is 280.
    s.hero(foe).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let i0 = s.illusion(foe, 0);
    let i1 = s.illusion(foe, 1);
    // Park the illusions clear of Manta's random spread first so no placement lands on a unit.
    s.unit(i0).at(arena_offset(200, 320)).hold();
    s.unit(i1).at(arena_offset(200, -320)).hold();
    s.hero(foe)
        .at(arena_east(200))
        .hold()
        .drop_item(ItemId::MANTA, arena_east(260));
    s.advance(100.ms());
    s.hero(foe).at(arena_east(200)).hold();
    s.unit(i0).at(arena_offset(200, 80)).hold();
    s.unit(i1).at(arena_offset(200, -80)).hold();

    // 1 real hero + 2 illusions: Shard reduces 9s CD by 2s (NOT 6s!) -> 7.0s, and slows 12% (280 -> 246.4)!
    s.hero(sf).cast(Ab::RAZE_NEAR).until_cast();
    s.observe(sf)
        .ability(Ab::RAZE_NEAR)
        .cooldown
        .assert_in(Interval::data(
            "Shard Raze CD = 7.0s (real hero only)",
            6.7.s()..=7.1.s(),
        ));
    s.observe(foe).move_speed.assert_in(Interval::data(
        "Shard Raze 1 stack 12% slow (280 * 0.88 = 246.4)",
        Fixed::from_ratio(2460, 10)..=Fixed::from_ratio(2468, 10),
    ));

    // Hit 2 stacks slow to 24% (280 * 0.76 = 212.8)!
    s.hero(sf)
        .refresh_hero(true, true)
        .cast(Ab::RAZE_NEAR)
        .until_cast();
    s.observe(foe).move_speed.assert_in(Interval::data(
        "Shard Raze 2 stacks 24% slow (280 * 0.76 = 212.8)",
        Fixed::from_ratio(2124, 10)..=Fixed::from_ratio(2132, 10),
    ));

    // S&Y status resistance shortens 6.0s slow duration (expires before 5.5s).
    s.dispel(foe, false, false);
    s.hero(foe).item(ItemId::SANGE_AND_YASHA);
    s.hero(sf)
        .refresh_hero(true, true)
        .cast(Ab::RAZE_NEAR)
        .until_cast();
    s.advance(5.4.s());
    s.observe(foe).has_effect(Ef::SHADOWRAZE).assert_false();
}

#[test]
fn shadowraze_l25l_attack_damage_not_amped_by_kaya_and_does_not_proc_desolator_or_diffusal() {
    let (mut s, [sf, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(25)
            .learn(Ab::RAZE_NEAR, 4)
            .talent(TalentSlot::of::<6>()) // L25L: Shadowraze deals raw attack damage (no attack modifiers!)
            .item(ItemId::KAYA)
            .item(ItemId::DESOLATOR)
            .item(ItemId::DIFFUSAL_BLADE)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(200)
            .level(15)
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .facing_each_other()
    .build();

    // Live 7029: L25L Shadowraze deals raw physical attack damage (unamped by Kaya) and does NOT
    // proc Desolator armor corrupt (armor stays 5.43) or Diffusal mana burn (mana stays 567).
    let arm_raw = ((5.43333_f64 * 65536.0).round()) as i32;
    s.observe(foe).mana.assert_eq(567);
    let m = s.checkpoint();
    s.hero(sf).cast(Ab::RAZE_NEAR).until_cast();
    s.advance(150.ms());
    s.observe_damage_since(m, foe)
        .total()
        .assert_in(Interval::data(
            "L25L R4 Raze + Kaya + Deso/Diffusal dmg (~215 magic + ~145 phys = ~360)",
            335..=390,
        ));
    s.observe(foe).armor.assert_in(Interval::data(
        "L25L Raze does NOT proc Desolator (armor stays 5.43)",
        Fixed { raw: arm_raw - 300 }..=Fixed { raw: arm_raw + 300 },
    ));
    s.observe(foe).mana.assert_eq(567);
}

#[test]
fn shadowraze_cast_point_cancel_and_no_mana_rejected() {
    let (mut s, [sf, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(6)
            .learn(Ab::RAZE_NEAR, 1)
            .passive(),
        Seat::dire(HeroId::PUDGE).east(200).level(6).passive(),
    ])
    .facing_each_other()
    .build();

    // 1. Stop during 0.55s cast point cancels cleanly (0 damage, 0 CD, full mana).
    let m1 = s.checkpoint();
    s.hero(sf).cast(Ab::RAZE_NEAR);
    s.advance(200.ms());
    s.hero(sf).stop();
    s.advance(600.ms());
    s.observe_damage_since(m1, foe).total().assert_eq(0);
    s.observe(sf)
        .ability(Ab::RAZE_NEAR)
        .cooldown
        .assert_eq(0.ms());

    // 2. Stun during cast point cancels cleanly (0 damage, 0 CD).
    let m2 = s.checkpoint();
    s.hero(sf).cast(Ab::RAZE_NEAR);
    s.advance(200.ms());
    s.hero(sf).stun_self(1.s());
    s.advance(1.1.s());
    s.observe_damage_since(m2, foe).total().assert_eq(0);
    s.observe(sf)
        .ability(Ab::RAZE_NEAR)
        .cooldown
        .assert_eq(0.ms());

    // 3. 0 mana rejects Raze (hard check last!).
    s.hero(sf).set_vitals(None, Some(0));
    s.hero(sf).try_cast(Ab::RAZE_NEAR).expect_any_rejected();
    let _ = ARENA_WEST;
}

#[test]
fn shadowraze_silenced_cast_rejected() {
    let (mut s, [sf, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(6)
            .learn(Ab::RAZE_NEAR, 1)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .item("item_orchid")
            .passive(),
    ])
    .build();

    // Control: unsilenced, the same order is taken in both engines.
    s.hero(sf).cast(Ab::RAZE_NEAR).until_cast();
    s.hero(sf).refresh_hero(true, true);
    s.observe(sf)
        .ability(Ab::RAZE_NEAR)
        .cooldown
        .assert_eq(0.s());
    s.hero(foe).use_item_on("item_orchid", sf).until_cast();
    s.observe(sf).silenced.assert_true();
    s.hero(sf).try_cast(Ab::RAZE_NEAR).expect_any_rejected();
}

#[test]
#[ignore = "pv3 RED: L25L Shadowraze physical attack hit ignores Damage Block (live act Crimson Guard target takes 222..225; dotaoss SOFT 281)"]
fn shadowraze_l25l_attack_damage_blocked_by_crimson_guard() {
    // L25L Shadowraze applies SF's physical attack damage alongside the magical Raze burn.
    // Control: on a ranged hero (Lina, no innate melee block) without Crimson Guard, both engines
    // deal full Raze magic + full physical attack damage.
    // Test: with Crimson Guard active (100% chance to block 75 + 2.2% max HP physical attack dmg),
    // live Dota 7029 blocks the physical attack hit from L25L Shadowraze.
    let (mut s, [sf, bare_lina, guard_lina]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(25)
            .learn(Ab::RAZE_NEAR, 4)
            .talent(TalentSlot::of::<6>())
            .passive(),
        Seat::dire(HeroId::LINA)
            .east(200)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART])
            .passive(),
        Seat::dire(HeroId::LINA)
            .offset(200, 80)
            .level(1)
            .items(["item_heart", "item_heart", "item_crimson_guard"])
            .passive(),
    ])
    .facing_each_other()
    .build();

    // Activate Crimson Guard on guard_lina (covers only dire allies near guard_lina; move bare_lina
    // away first so only guard_lina carries the Crimson Guard active barrier buff).
    s.hero(bare_lina).at(arena_east(1600)).hold();
    s.hero(guard_lina)
        .use_item("item_crimson_guard")
        .until_cast();
    s.hero(bare_lina).at(arena_east(200)).hold();
    s.hero(sf).face_toward(arena_east(200));
    s.advance(100.ms());

    // L25 SF casts R4 Near Raze (200u east, 250u radius -> hits both bare_lina at (200,0) and
    // guard_lina at (200,80)):
    // - bare_lina takes magic + unblocked physical attack (~300 on live 7029).
    // - guard_lina with Crimson Guard active blocks the physical attack hit completely (~225 magic
    //   only on live 7029, vs ~282 unblocked in dotaoss).
    let m = s.checkpoint();
    s.hero(sf).cast(Ab::RAZE_NEAR).until_cast();
    s.advance(150.ms());
    s.observe_damage_since(m, bare_lina)
        .total()
        .assert_in(Interval::data(
            "Control: bare Lina takes magic + unblocked phys (~300)",
            292..=315,
        ));
    s.observe_damage_since(m, guard_lina)
        .total()
        .assert_in(Interval::data(
            "Crimson Guard blocks L25L Raze physical attack (~225)",
            218..=232,
        ));
}
