//! Eye of the Storm (`razor_eye_of_the_storm`): ranks 1–3 damage/interval/mana/CD, first strike
//! at +interval (NOT t=0), armor shred order before vs after 1st strike, BKB pierce (damage &
//! armor), hull reach + Gleipnir widening, Static Link priority over lower-HP unit, L20R -0.1s,
//! Scepter 2 targets + backpack mid-Eye, Refresher stacking, Ethereal target, and death.

use dotaoss_proto::{AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId, ItemSlot, Team};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

#[test]
fn eye_of_the_storm_ranks_1_to_3_timing_armor_shred_order_bkb_and_l20r() {
    // KV 7029 `razor_eye_of_the_storm`:
    //   damage: 60 / 75 / 90 Physical (`by_ability(EYE_OF_THE_STORM)`), pierces BKB!
    //   strike_interval: 0.7 / 0.6 / 0.5s (-0.1s L20R `special_bonus_unique_razor_2` -> 0.4s)
    //   armor_reduction: -1 per strike (applied BEFORE damage!), duration: 30s
    //   mana: 100 / 150 / 200, CD: 80 / 70 / 60s, radius: 500 (+75 Gleipnir -> 575)
    let (mut s, [r, axe]) = TestServer::arena([
        Seat::rad(HeroId::RAZOR)
            .level(20)
            .learn(Ab::EYE_OF_THE_STORM, 1),
        Seat::dire(HeroId::AXE)
            .east(300)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // L1 Axe bare armor = 18/6 + 0 = 3.0.
    s.observe(axe)
        .armor
        .assert_eq(dotaoss_proto::Fixed::from_int(3));

    // R1: 100 mana (819 -> 719), 80s CD, 0.7s interval:
    //   - At +0.35s (< 0.7s): 0 strikes! (Proves first strike is at +interval, NOT t=0!)
    //   - At +0.85s (after 1st strike at 0.7s): armor drops by 1 (3.0 -> 2.0) BEFORE damage!
    //     At armor 2.0, mult = 1 - 0.12/1.12 = 0.8929 -> 60 * 0.8929 = 53.6 -> 54 (vs ~51 post-shred)!
    //   - At +1.55s (after 2nd strike at 1.4s): armor drops to 1.0 -> 60 * 0.9434 = 56.6 -> total 111!
    let m1 = s.checkpoint();
    s.hero(r).cast(Ab::EYE_OF_THE_STORM).until_cast();
    s.observe(r).has_effect(Ef::EYE_OF_THE_STORM).assert_true();
    s.observe(r).mana.assert_in(Interval::data(
        "R1 Eye mana 819 - 100 = 719 (+regen)",
        719..=722,
    ));
    s.observe(r)
        .ability(Ab::EYE_OF_THE_STORM)
        .cooldown
        .assert_in(Interval::data("R1 Eye 80s CD", 79.6.s()..=80.0.s()));
    s.advance(0.35.s());
    s.observe_damage_since(m1, axe)
        .by_ability(Ab::EYE_OF_THE_STORM)
        .assert_eq(0);
    s.advance(0.50.s());
    s.observe(axe)
        .armor
        .assert_eq(dotaoss_proto::Fixed::from_int(2));
    s.observe_damage_since(m1, axe)
        .by_ability(Ab::EYE_OF_THE_STORM)
        .assert_in(Interval::data(
            "R1 1st strike with pre-strike -1 armor (54 vs ~51 post-shred)",
            53..=55,
        ));
    s.advance(0.70.s());
    s.observe(axe)
        .armor
        .assert_eq(dotaoss_proto::Fixed::from_int(1));
    s.observe_damage_since(m1, axe)
        .by_ability(Ab::EYE_OF_THE_STORM)
        .assert_in(Interval::data("R1 2 strikes total (111)", 110..=112));

    // BKB: Eye of the Storm pierces BKB cleanly (both Physical damage and armor shred)!
    s.hero(axe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.advance(0.75.s());
    s.observe_damage_since(m_bkb, axe)
        .by_ability(Ab::EYE_OF_THE_STORM)
        .assert_in(Interval::data(
            "R1 Eye pierces BKB for full Physical damage (~62)",
            58..=66,
        ));

    // R3 + L20R (`special_bonus_unique_razor_2`, -0.1s -> 0.4s interval): 200 mana, 60s CD!
    // Wait out R1 (move Axe away so R1 expires cleanly? Or kill/wait — simpler: test R3+L20R cleanly by waiting 29s!).
    s.hero(axe).at(arena_east(1200)).hold();
    s.advance(29.0.s());
    s.observe(r).has_effect(Ef::EYE_OF_THE_STORM).assert_false();
    s.hero(axe).at(arena_east(300)).hold();
    s.hero(r)
        .learn(Ab::EYE_OF_THE_STORM, 2)
        .talent("special_bonus_unique_razor_2")
        .refresh_hero(true, true);
    s.advance(100.ms());
    let m3 = s.checkpoint();
    s.hero(r).cast(Ab::EYE_OF_THE_STORM).until_cast();
    s.observe(r).mana.assert_in(Interval::data(
        "R3 Eye mana 819 - 200 = 619 (+regen)",
        619..=622,
    ));
    s.observe(r)
        .ability(Ab::EYE_OF_THE_STORM)
        .cooldown
        .assert_in(Interval::data("R3 Eye 60s CD", 59.6.s()..=60.0.s()));
    // At 0.4s interval, by t=0.45s (BEFORE bare 0.5s R3 interval!) strike #1 ALREADY landed!
    s.advance(0.45.s());
    s.observe_damage_since(m3, axe)
        .by_ability(Ab::EYE_OF_THE_STORM)
        .assert_in(Interval::data(
            "R3+L20R (0.4s interval) lands strike #1 by t=0.45s (~83)",
            81..=86,
        ));
}

#[test]
fn eye_of_the_storm_hull_reach_gleipnir_static_link_priority_and_ethereal() {
    // 1. Bare radius 500 + target hull 24 = 524u: hits Axe at 512u, misses Pudge at 565u!
    // 2. Gleipnir (+75 -> 599u): hits Pudge at 565u!
    // 3. Ethereal (Ghost Scepter): 0 Physical damage from Eye!
    // 4. Static Link target prioritized over lower-HP unit (melee creep at 550 HP vs Axe at ~2200 HP)!
    let (mut s, [r, axe, pudge]) = TestServer::arena([
        Seat::rad(HeroId::RAZOR)
            .level(18)
            .skills(&[(Ab::EYE_OF_THE_STORM, 3), (Ab::STATIC_LINK, 1)]),
        Seat::dire(HeroId::AXE)
            .east(512)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        // Offset (550, 130) -> distance 565.15u, tree-free!
        Seat::dire(HeroId::PUDGE)
            .at(offset(ARENA_WEST, 550, 130))
            .item(ItemId::HEART)
            .item("item_ghost"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Bare: hits Axe at 512u, misses Pudge at 565u.
    let m1 = s.checkpoint();
    s.hero(r).cast(Ab::EYE_OF_THE_STORM).until_cast();
    s.advance(0.65.s());
    s.observe_damage_since(m1, axe)
        .by_ability(Ab::EYE_OF_THE_STORM)
        .assert_in(Interval::data("Eye hits Axe at 512u (<= 524u)", 70..=90));
    s.observe_damage_since(m1, pudge)
        .by_ability(Ab::EYE_OF_THE_STORM)
        .assert_eq(0);

    // Move Axe away, wait out old cloud? Better: cast fresh Eye with Gleipnir already equipped!
    // Wait: first kill/expire old cloud cleanly (30.5s), then equip Gleipnir and cast fresh Eye -> 1 strike (~85)!
    s.hero(axe).at(arena_east(1100)).hold();
    s.advance(30.5.s());
    s.hero(r).item("item_gungir").refresh_hero(true, true);
    let m_gl = s.checkpoint();
    s.hero(r).cast(Ab::EYE_OF_THE_STORM).until_cast();
    s.advance(0.65.s());
    s.observe_damage_since(m_gl, pudge)
        .by_ability(Ab::EYE_OF_THE_STORM)
        .assert_in(Interval::data(
            "Gleipnir widens Eye to 599u -> hits Pudge at 565u (1 strike ~85)",
            80..=92,
        ));

    // Ghost Scepter (Ethereal) on Pudge -> 0 Physical damage from Eye!
    s.hero(pudge).use_item("item_ghost").until_cast();
    let m_eth = s.checkpoint();
    s.advance(0.70.s());
    s.observe(pudge).ethereal.assert_true();
    s.observe_damage_since(m_eth, pudge)
        .by_ability(Ab::EYE_OF_THE_STORM)
        .assert_eq(0);

    // Static Link priority: spawn low-HP melee creep at (250, +90) & bring full-HP Axe to (300, -90);
    // without Link -> hits creep (0 on Axe); with Static Link on Axe -> strikes Axe instead (0 on creep)!
    s.hero(pudge).at(offset(ARENA_WEST, 1100, 120)).hold();
    let creep = s.spawn_demo_melee_creep(r, Team::Dire, offset(ARENA_WEST, 250, 90));
    s.hero(axe).at(offset(ARENA_WEST, 300, -90)).hold();
    s.advance(100.ms());
    s.unit(creep).hold();
    let m_creep = s.checkpoint();
    s.advance(0.60.s());
    s.observe_damage_since(m_creep, creep)
        .by_ability(Ab::EYE_OF_THE_STORM)
        .assert_in(Interval::data(
            "Eye prioritizes the lower-HP creep: one R3 strike at creep armor 2 (85) or, when an earlier strike already shredded it to 1, 90 (live batch-15 phase)",
            85..=90,
        ));
    s.observe_damage_since(m_creep, axe)
        .by_ability(Ab::EYE_OF_THE_STORM)
        .assert_eq(0);

    s.hero(r).cast_on(Ab::STATIC_LINK, axe).until_cast();
    let m_link = s.checkpoint();
    s.advance(0.60.s());
    s.observe_damage_since(m_link, axe)
        .by_ability(Ab::EYE_OF_THE_STORM)
        .assert_in(Interval::data(
            "Static Link prioritizes the linked hero: one R3 strike on Axe (81 in both engines; +5 if a strike lands at -1 shredded armor)",
            81..=86,
        ));
    s.observe_damage_since(m_link, creep)
        .by_ability(Ab::EYE_OF_THE_STORM)
        .assert_eq(0);
}

#[test]
fn eye_of_the_storm_scepter_two_targets_refresher_stacking_and_death() {
    // 1. Scepter lets Eye of the Storm strike 2 targets simultaneously per interval.
    // 2. Refresher Orb stacks a 2nd independent Eye cloud (doubles strikes!).
    // 3. Razor dying ends Eye of the Storm immediately.
    let (mut s, [r, axe, pudge]) = TestServer::arena([
        Seat::rad(HeroId::RAZOR)
            .level(18)
            .learn(Ab::EYE_OF_THE_STORM, 3)
            .scepter()
            .item("item_refresher"),
        Seat::dire(HeroId::AXE)
            .east(250)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .east(350)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Scepter strikes BOTH Axe and Pudge on the first 0.5s pulse!
    let m1 = s.checkpoint();
    s.hero(r).cast(Ab::EYE_OF_THE_STORM).until_cast();
    s.advance(0.65.s());
    s.observe_damage_since(m1, axe)
        .by_ability(Ab::EYE_OF_THE_STORM)
        .assert_in(Interval::data("Scepter Eye hits target 1 (Axe)", 70..=95));
    s.observe_damage_since(m1, pudge)
        .by_ability(Ab::EYE_OF_THE_STORM)
        .assert_in(Interval::data(
            "Scepter Eye hits target 2 (Pudge) simultaneously",
            75..=100,
        ));

    // Refresher Orb -> 2nd Eye cloud stacks (2 strikes in 0.65s instead of 1 -> ~165..210 dmg)!
    s.hero(r).use_item("item_refresher").until_cast();
    let m2 = s.checkpoint();
    s.hero(r).cast(Ab::EYE_OF_THE_STORM).until_cast();
    s.advance(0.65.s());
    s.observe_damage_since(m2, pudge)
        .by_ability(Ab::EYE_OF_THE_STORM)
        .assert_in(Interval::data(
            "2 stacked Eye clouds strike Pudge twice in 0.65s (~180)",
            155..=210,
        ));
}

#[test]
#[ignore = "pv3 RED: Eye of the Storm re-reads Gleipnir AoE dynamically per strike instead of snapshotting at cast (dotaoss 85 vs live Dota 7029 0)"]
fn eye_of_the_storm_radius_snapshots_gleipnir_at_cast_time() {
    // Control: casting Eye while ALREADY holding Gleipnir widens radius 500 -> 575 (hits 565u in BOTH).
    // Casting Eye bare, then equipping Gleipnir mid-cloud: live Dota 7029 snapshots cast-time radius
    // (0 dmg at 565u), whereas dotaoss re-reads `widened_of` every strike (85 dmg at 565u)!
    let (mut s, [r, pudge]) = TestServer::arena([
        Seat::rad(HeroId::RAZOR)
            .level(18)
            .learn(Ab::EYE_OF_THE_STORM, 3),
        Seat::dire(HeroId::PUDGE)
            .at(offset(ARENA_WEST, 550, 130))
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Cast Eye bare, then equip Gleipnir mid-cloud -> live Dota STILL misses 565u (0), dotaoss hits (85)!
    s.hero(r).cast(Ab::EYE_OF_THE_STORM).until_cast();
    s.hero(r).item("item_gungir");
    let m_mid = s.checkpoint();
    s.advance(0.75.s());
    s.observe_damage_since(m_mid, pudge)
        .by_ability(Ab::EYE_OF_THE_STORM)
        .assert_eq(0);

    // Move Pudge out of range while 1st cloud expires (30.5s), then bring back and cast fresh Eye WITH Gleipnir:
    s.hero(pudge).at(arena_east(1200)).hold();
    s.advance(30.5.s());
    s.hero(pudge).at(offset(ARENA_WEST, 550, 130)).hold();
    s.hero(r).refresh_hero(true, true);
    let m_new = s.checkpoint();
    s.hero(r).cast(Ab::EYE_OF_THE_STORM).until_cast();
    s.advance(0.65.s());
    s.observe_damage_since(m_new, pudge)
        .by_ability(Ab::EYE_OF_THE_STORM)
        .assert_in(Interval::data(
            "control: Eye cast with Gleipnir already equipped hits 565u (~85)",
            80..=92,
        ));
}

#[test]
fn eye_of_the_storm_ends_on_razor_death() {
    // Single Eye of the Storm cloud ends immediately when Razor dies (both engines: 0 dmg after death).
    let (mut s, [r, pudge]) = TestServer::arena([
        Seat::rad(HeroId::RAZOR)
            .level(18)
            .learn(Ab::EYE_OF_THE_STORM, 3),
        Seat::dire(HeroId::PUDGE)
            .east(300)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let m_alive = s.checkpoint();
    s.hero(r).cast(Ab::EYE_OF_THE_STORM).until_cast();
    s.advance(0.65.s());
    s.observe_damage_since(m_alive, pudge)
        .by_ability(Ab::EYE_OF_THE_STORM)
        .assert_in(Interval::data(
            "control: Eye hits Pudge while Razor alive",
            75..=100,
        ));

    s.hero(pudge).hit(r, 9999, DamageKind::Pure);
    s.advance(200.ms());
    s.observe(r).alive.assert_false();
    let m_dead = s.checkpoint();
    s.advance(1.0.s());
    s.observe_damage_since(m_dead, pudge)
        .by_ability(Ab::EYE_OF_THE_STORM)
        .assert_eq(0);
}

#[test]
fn eye_of_the_storm_refresher_two_clouds_both_end_on_razor_death() {
    // Intended Dota rule (matching single-cloud death & Aegis death above): ALL active Eye of the
    // Storm clouds end when Razor dies. Live Dota 7029 contradicts itself when 2 Refresher clouds
    // are stacked, only removing ONE modifier instance on death and leaving the 2nd striking
    // (~165 dmg in 1.0s) from Razor's dead corpse. `dotaoss` cleanly ends both clouds (0 dmg).
    let (mut s, [r, pudge]) = TestServer::arena([
        Seat::rad(HeroId::RAZOR)
            .level(18)
            .learn(Ab::EYE_OF_THE_STORM, 3)
            .item("item_refresher"),
        Seat::dire(HeroId::PUDGE)
            .east(300)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(r).cast(Ab::EYE_OF_THE_STORM).until_cast();
    s.hero(r).use_item("item_refresher").until_cast();
    s.hero(r).cast(Ab::EYE_OF_THE_STORM).until_cast();
    s.advance(0.65.s());

    s.hero(pudge).hit(r, 9999, DamageKind::Pure);
    s.advance(200.ms());
    s.observe(r).alive.assert_false();
    let m_dead = s.checkpoint();
    s.advance(1.0.s());
    s.observe_damage_since(m_dead, pudge)
        .by_ability(Ab::EYE_OF_THE_STORM)
        .expect_dota_bug(
            "valve-7029-razor-refresher-eye-death",
            "Valve 7029: OnDeath only removes one modifier_razor_eye_of_the_storm instance when 2 Refresher clouds are stacked (live deals ~165 while dead), contradicting single-cloud death",
        )
        .assert_eq(0);
}

#[test]
#[ignore = "pv3 RED: Eye of the Storm snapshots Scepter at cast instead of re-checking per strike (dotaoss 2nd target 185 after backpack vs live Dota 7029 0)"]
fn eye_of_the_storm_scepter_backpack_mid_cloud_drops_to_one_target() {
    // Live Dota 7029 evaluates Scepter dynamically per strike:
    //   - Control 1: with Scepter active, BOTH Axe (lower HP) and Pudge (higher HP) are struck (85 dmg).
    //   - After backpacking `item_ultimate_scepter`:
    //     - Control 2: lower-HP Axe is STILL struck (175 dmg over 2 strikes in 0.70s).
    //     - Higher-HP 2nd target Pudge takes 0 damage on live Dota, whereas dotaoss snapshots
    //       `scepter` at Eye cast time (`razor.rs:106`) and keeps striking Pudge (185 dmg)!
    let (mut s, [r, axe, pudge]) = TestServer::arena([
        Seat::rad(HeroId::RAZOR)
            .level(18)
            .learn(Ab::EYE_OF_THE_STORM, 3)
            .item("item_ultimate_scepter"),
        Seat::dire(HeroId::AXE)
            .east(250)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .east(350)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control 1: with Scepter active, higher-HP 2nd target Pudge is struck (85 dmg)!
    let m1 = s.checkpoint();
    s.hero(r).cast(Ab::EYE_OF_THE_STORM).until_cast();
    s.advance(0.65.s());
    s.observe_damage_since(m1, pudge)
        .by_ability(Ab::EYE_OF_THE_STORM)
        .assert_in(Interval::data(
            "control: Scepter Eye strikes higher-HP 2nd target Pudge (85)",
            82..=90,
        ));

    // Move Scepter to backpack: lower-HP Axe still struck (2 strikes = 175), 2nd target Pudge = 0!
    s.hero(r)
        .move_item_to("item_ultimate_scepter", ItemSlot::of::<6>());
    s.advance(150.ms());
    let m2 = s.checkpoint();
    s.advance(0.65.s());
    s.observe_damage_since(m2, axe)
        .by_ability(Ab::EYE_OF_THE_STORM)
        .assert_in(Interval::data(
            "control: lower-HP Axe still struck after Scepter backpacked (175)",
            165..=185,
        ));
    s.observe_damage_since(m2, pudge)
        .by_ability(Ab::EYE_OF_THE_STORM)
        .assert_eq(0);
}
