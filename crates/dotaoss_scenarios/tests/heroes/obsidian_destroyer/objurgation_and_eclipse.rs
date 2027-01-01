//! Objurgation (E) and Sanity's Eclipse (R) scenarios for Outworld Destroyer.

use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId, TalentSlot, Team, Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset, offset,
};

use super::{fx, od_passive_vs_axe, od_vs_axe, use_bkb};

#[test]
fn od_objurgation_passive_mana_active_barrier_stacking_break_dispel_and_l20r() {
    // Objurgation R1..R4:
    // bonus_mana passive: +80/160/240/320 (Break suppresses!),
    // active: 175 mana, cd: 36/33/30/27 (-7s L20R TalentSlot::of::<5>() -> 20s), duration 10s,
    // All-damage barrier: 150/200/250/300 + 9/10/11/12% max_mana, stacks across recasts (Refresher),
    // Basic-dispellable by enemy Eul's Cyclone!
    // L20 OD base max_mana = 1383 + 320 (R4 Objurgation) = 1703!
    let (mut s, [od, foe]) = TestServer::arena([
        Seat::rad(HeroId::OBSIDIAN_DESTROYER)
            .level(20)
            .item("item_refresher"),
        Seat::dire(HeroId::AXE)
            .east(140)
            .level(1)
            .item(ItemId::SILVER_EDGE)
            .item("item_cyclone")
            .item("item_mystic_staff"),
    ])
    .passive()
    .build();

    s.observe(od).max_mana.assert_eq(1383);
    s.hero(od).learn(Ab::OBJURGATION, 1);
    s.advance(100.ms());
    s.observe(od).max_mana.assert_eq(1463);
    s.hero(od).learn(Ab::OBJURGATION, 3);
    s.advance(200.ms());
    // Trigger stat refresh cleanly via Break -> restore -> proves full R4 +320 passive max_mana (1703) AND Break suppression (1383)!
    s.hero(foe).use_item(ItemId::SILVER_EDGE).until_cast();
    s.wait_for_effect(foe, Ef::SILVER_EDGE_INVIS, 0.8.s());
    s.hero(foe).attack(od).until_hit_on(od);
    s.hero(foe).stop();
    s.observe(od).broken.assert_true();
    s.observe(od).max_mana.assert_eq(1383);
    s.advance(5.2.s());
    s.observe(od).broken.assert_false();
    s.observe(od).max_mana.assert_eq(1703);

    // 2. Active R4 Objurgation: 27s CD, barrier = 300 + 1703 * 12% = 504; Refresher double-cast stacks to ~1008!
    s.hero(od).set_pools(100, 100);
    s.advance(100.ms());
    s.hero(od).cast(Ab::OBJURGATION).until_cast();
    s.observe(od)
        .ability(Ab::OBJURGATION)
        .cooldown
        .assert_in(Interval::data("R4 Objurgation 27s CD", 26.7.s()..=27.0.s()));
    s.observe(od)
        .has_effect(Ef::OBJURGATION_BARRIER)
        .assert_true();

    // Refresher Orb + 2nd Objurgation -> stacked barrier (~1008) absorbs 900 Pure damage with 0 HP lost!
    s.hero(od).use_item("item_refresher").until_cast();
    s.hero(od).cast(Ab::OBJURGATION).until_cast();
    let m_bar = s.checkpoint();
    s.hit(foe, od, 900, DamageKind::Pure);
    s.advance(100.ms());
    s.observe_damage_since(m_bar, od).total().assert_eq(0);

    // 3. L20R (-7s CD -> 20s) + enemy Eul's Cyclone Basic Dispel removes Objurgation barrier!
    s.advance(10.5.s());
    s.observe(od)
        .has_effect(Ef::OBJURGATION_BARRIER)
        .assert_false();
    s.hero(od)
        .talent(TalentSlot::of::<5>())
        .refresh_hero(true, true)
        .cast(Ab::OBJURGATION)
        .until_cast();
    s.observe(od)
        .ability(Ab::OBJURGATION)
        .cooldown
        .assert_in(Interval::data(
            "L20R -7s Objurgation CD (20s)",
            19.7.s()..=20.0.s(),
        ));
    s.hero(foe).use_item_on("item_cyclone", od).until_cast();
    s.advance(2.7.s());
    s.observe(od)
        .has_effect(Ef::OBJURGATION_BARRIER)
        .assert_false();
}

#[test]
fn od_objurgation_scepter_auto_trigger_strong_dispel_and_death_refresh() {
    // Scepter:
    // 1. Auto-triggers when damage drops OD below 20% HP, prevents the threshold blow, grants barrier
    //    (300 + 15% max_mana), AND applies Strong Dispel (clears stun!).
    // 2. Internal 80s CD refreshes on death & respawn!
    let (mut s, [od, foe]) = TestServer::arena([
        Seat::rad(HeroId::OBSIDIAN_DESTROYER)
            .level(20)
            .learn(Ab::OBJURGATION, 4)
            .item("item_ultimate_scepter"),
        Seat::dire(HeroId::SVEN)
            .east(300)
            .level(7)
            .learn(Ab::STORM_BOLT, 4),
    ])
    .passive()
    .build();

    // Stun OD with Sven Storm Bolt (300u -> ~0.3s flight), set OD to 25% HP, deal 400 Pure -> auto-trigger saves OD & Strong Dispels stun!
    s.hero(foe).cast_on(Ab::STORM_BOLT, od).until_cast();
    s.advance(0.6.s());
    s.observe(od).stunned.assert_true();
    s.hero(od).set_pools(25, 100);
    s.advance(100.ms());
    s.hit(foe, od, 400, DamageKind::Pure);
    s.advance(150.ms());
    s.observe(od).alive.assert_true();
    s.observe(od).stunned.assert_false();
    s.observe(od)
        .has_effect(Ef::OBJURGATION_BARRIER)
        .assert_true();

    // Kill OD (blow past barrier), respawn, clear fountain invulnerability, and prove Scepter trigger refreshed!
    s.advance(10.5.s());
    s.set_hp(od, 10);
    s.hit(foe, od, 5000, DamageKind::Pure);
    s.wait_death(od);
    s.hero(od).respawn();
    s.advance(100.ms());
    s.observe(od).alive.assert_true();
    s.hero(od).at(ARENA_WEST).hold();
    s.hero(od).move_to(offset(ARENA_WEST, 30, 0));
    s.advance(300.ms());
    s.hero(od).stop();
    s.hero(od).set_pools(25, 100);
    s.advance(100.ms());

    s.hit(foe, od, 400, DamageKind::Pure);
    s.advance(150.ms());
    s.observe(od).alive.assert_true();
    s.observe(od)
        .has_effect(Ef::OBJURGATION_BARRIER)
        .assert_true();
}

#[test]
fn od_objurgation_immediate_does_not_cancel_tp_scroll() {
    // Objurgation is NO_TARGET | IMMEDIATE WITHOUT IGNORE_CHANNEL!
    // Control: bare TP Scroll completes (>800u from ARENA_WEST).
    // Test: ordering Objurgation mid-TP Scroll keeps TP channeling on live.
    let (mut s, [od, _foe]) = od_passive_vs_axe(10, &[(Ab::OBJURGATION, 4)], 800);
    s.hero(od).item("item_tpscroll").refresh_hero(true, true);
    s.advance(100.ms());

    // Control: bare TP Scroll completes!
    s.hero(od)
        .use_item_on("item_tpscroll", arena_east(-1800))
        .until_cast();
    s.advance(3.6.s());
    s.observe(od).pos.assert_outside(ARENA_WEST, fx(800));

    // Return to ARENA_WEST, 2nd TP Scroll to Radiant fountain (2200,2200), order Objurgation mid-TP!
    s.hero(od)
        .at(ARENA_WEST)
        .hold()
        .item("item_tpscroll")
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(od)
        .use_item_on("item_tpscroll", Vec2::from_ints(2200, 2200))
        .until_cast();
    s.advance(0.6.s());
    s.hero(od).try_cast(Ab::OBJURGATION).allow_rejected();
    s.advance(3.6.s());
    s.observe(od).pos.assert_outside(ARENA_WEST, fx(800));
    // Live defers the order: the ability casts right after the 3.0s TP completes (27 - 1.1 = 25.9s
    // left at +3.6s).
    s.observe(od)
        .ability(Ab::OBJURGATION)
        .cooldown
        .assert_in(Interval::data(
            "Objurgation deferred until the TP completes: 27s CD cast ~3.1s after the TP order (live act 25.9s in 2 runs)",
            25700.ms()..=26000.ms(),
        ));

    // Positive control (same order outside a channel): it casts and enters its 27s cooldown in BOTH engines.
    s.hero(od).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(od).cast(Ab::OBJURGATION).until_cast();
    s.observe(od)
        .ability(Ab::OBJURGATION)
        .cooldown
        .assert_in(Interval::data(
            "Control: R4 Objurgation 27s CD right after the cast",
            26800.ms()..=27000.ms(),
        ));
}

#[test]
fn od_sanity_eclipse_all_ranks_mana_diff_astral_hit_bkb_gleipnir_and_l25l() {
    // Sanity's Eclipse R1..R3:
    // mana: 200/300/400, cd: 140/130/120 (-60s L25L TalentSlot::of::<6>() -> 60s),
    // radius: 500/525/550 (+60 Gleipnir -> 610),
    // damage: (180/270/360) + 0.35 * (caster_max_mp - target_max_mp).max(0) Magical!
    // Hits enemies inside Astral Imprisonment; mitigated 60% by BKB!
    // L25 OD INT = 130 -> max_mana = 1635 (+320 R4 Objurgation = 1955).
    // L1 Axe (18 INT -> max_mana 291, MR 27.25% -> 0.7275): diff = 1955 - 291 = 1664 -> bonus = 582.4!
    //   R1: (180 + 582.4) * 0.7275 = 555; R2: (270 + 582.4) * 0.7275 = 620; R3: (360 + 582.4) * 0.7275 = 686!
    let (mut s, [od, foe]) = od_vs_axe(
        25,
        &[(Ab::ASTRAL_IMPRISONMENT, 4), (Ab::OBJURGATION, 4)],
        450,
    );
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());
    s.observe(od).max_mana.assert_eq(1955);
    s.observe(foe).max_mana.assert_eq(291);

    for (mana, cd_s, exp_dmg) in [(200i32, 140u64, 555i32), (300, 130, 620), (400, 120, 686)] {
        s.hero(od)
            .learn(Ab::SANITY_ECLIPSE, 1)
            .refresh_hero(true, true);
        s.hero(foe).set_pools(100, 100);
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(od)
            .cast_on(Ab::SANITY_ECLIPSE, arena_east(450))
            .until_cast();
        s.observe(od)
            .ability(Ab::SANITY_ECLIPSE)
            .cooldown
            .assert_in(Interval::data(
                "Sanity's Eclipse rank CD",
                (cd_s * 1000 - 200).ms()..=(cd_s * 1000).ms(),
            ));
        s.observe_damage_since(m, foe)
            .by_ability(Ab::SANITY_ECLIPSE)
            .assert_in(Interval::data(
                "Sanity's Eclipse rank Magical dmg",
                (exp_dmg - 6)..=(exp_dmg + 6),
            ));
        let _ = mana;
    }

    // BKB mitigates Sanity's Eclipse by 60% MR (test BEFORE Astral mana steal so BKB suppression RED doesn't confound):
    // R3 bare = 686 -> vs BKB 60% MR = 686 * 0.40 = ~274!
    s.hero(od).refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.advance(100.ms());
    use_bkb(&mut s, foe);
    let m_bkb = s.checkpoint();
    s.hero(od)
        .cast_on(Ab::SANITY_ECLIPSE, arena_east(450))
        .until_cast();
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::SANITY_ECLIPSE)
        .assert_in(Interval::data(
            "Sanity's Eclipse R3 vs BKB 60% MR (~274)",
            270..=280,
        ));
    s.advance(9.5.s());

    // L25L (-60s CD -> 60s) + hits enemy currently banished in Astral Imprisonment!
    // R4 Astral steals 25% of 291 = 73 max_mana (OD 1955+73=2028, Axe 291-73=218 -> diff=1810 -> bonus=633.5 -> raw 993.5 -> ~723)!
    s.hero(od)
        .talent(TalentSlot::of::<6>())
        .refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.advance(100.ms());
    s.hero(od)
        .cast_on(Ab::ASTRAL_IMPRISONMENT, foe)
        .until_cast();
    s.advance(200.ms());
    s.observe(foe).invulnerable.assert_true();

    let m_ast = s.checkpoint();
    s.hero(od)
        .cast_on(Ab::SANITY_ECLIPSE, arena_east(450))
        .until_cast();
    s.observe(od)
        .ability(Ab::SANITY_ECLIPSE)
        .cooldown
        .assert_in(Interval::data(
            "L25L -60s Sanity's Eclipse CD (60s)",
            59.7.s()..=60.0.s(),
        ));
    s.observe_damage_since(m_ast, foe)
        .by_ability(Ab::SANITY_ECLIPSE)
        .assert_in(Interval::data(
            "Sanity's Eclipse hits Astral-banished Axe (~723)",
            714..=732,
        ));

    // Gleipnir widens R3 radius from 550 (+24 hull = 574) to 610 (+24 = 634) AND adds +440 max_mana (2028 -> 2468, ~835 dmg)!
    s.advance(4.2.s());
    s.hero(foe).at(arena_east(595)).hold().set_pools(100, 100);
    s.hero(od).refresh_hero(true, true);
    s.advance(100.ms());
    let m_miss = s.checkpoint();
    s.hero(od)
        .cast_on(Ab::SANITY_ECLIPSE, ARENA_WEST)
        .until_cast();
    s.observe_damage_since(m_miss, foe)
        .by_ability(Ab::SANITY_ECLIPSE)
        .assert_eq(0);

    s.hero(od).item("item_gungir").refresh_hero(true, true);
    s.advance(100.ms());
    let m_gleip = s.checkpoint();
    s.hero(od)
        .cast_on(Ab::SANITY_ECLIPSE, ARENA_WEST)
        .until_cast();
    s.observe_damage_since(m_gleip, foe)
        .by_ability(Ab::SANITY_ECLIPSE)
        .assert_in(Interval::data(
            "Gleipnir 610u Sanity's Eclipse hits at 595u (~835)",
            828..=842,
        ));
}

/// Live Dota 7029 (1x): Aghanim's Scepter Objurgation auto-trigger is disabled by Break
/// (`IsBreakable = 1`) when OD is Broken BEFORE dropping below 20% HP, matching DotaOSS.
#[test]
fn od_scepter_objurgation_is_blocked_by_break() {
    let (mut s, [od_ctrl, od_broken, viper]) = TestServer::arena([
        Seat::rad(HeroId::OBSIDIAN_DESTROYER)
            .level(18)
            .learn(Ab::OBJURGATION, 4)
            .scepter()
            .item(ItemId::HEART),
        Seat::rad(HeroId::OBSIDIAN_DESTROYER)
            .offset(0, 300)
            .level(18)
            .learn(Ab::OBJURGATION, 4)
            .scepter()
            .item(ItemId::HEART),
        Seat::dire(HeroId::VIPER)
            .east(300)
            .level(18)
            .learn(Ab::VIPER_STRIKE, 3),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: without Break, dropping Scepter OD below 20% HP auto-triggers Objurgation barrier.
    s.hero(od_ctrl).set_vitals(Some(500), None);
    s.advance(100.ms());
    s.hero(viper).hit(od_ctrl, 300, DamageKind::Pure);
    s.advance(150.ms());
    s.observe(od_ctrl)
        .has_effect(Ef::OBJURGATION_BARRIER)
        .assert_true();

    // Subject: apply Viper Strike Break at full HP FIRST so Viper Strike itself cannot trigger the
    // barrier, then drop OD below 20% HP while Broken -> barrier does NOT trigger on either engine.
    s.hero(viper)
        .cast_on(Ab::VIPER_STRIKE, od_broken)
        .until_cast();
    s.advance(500.ms());
    s.observe(od_broken).broken.assert_true();
    s.observe(od_broken)
        .has_effect(Ef::OBJURGATION_BARRIER)
        .assert_false();
    s.hero(od_broken).set_vitals(Some(500), None);
    s.hero(viper).hit(od_broken, 300, DamageKind::Pure);
    s.advance(150.ms());
    s.observe(od_broken)
        .has_effect(Ef::OBJURGATION_BARRIER)
        .assert_false();
}

/// Parity contract (code audit): Outworld Destroyer's Manta illusions inherit Objurgation's passive
/// `+320` max mana.
#[test]
fn od_manta_illusion_inherits_objurgation_passive_max_mana() {
    let (mut s, [od, _foe]) = TestServer::arena([
        Seat::rad(HeroId::OBSIDIAN_DESTROYER)
            .level(18)
            .learn(Ab::OBJURGATION, 4)
            .item(ItemId::MANTA),
        Seat::dire(HeroId::AXE).east(800),
    ])
    .passive()
    .build();
    let real_max_mana = s.view(od).max_mana;
    s.hero(od).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill = s.illusion(od, 0);
    assert_eq!(
        s.unit_view(ill).max_mana,
        real_max_mana,
        "OD Manta illusion must inherit Objurgation passive max mana (real={real_max_mana}, ill={})",
        s.unit_view(ill).max_mana
    );
}

fn sturdy(seat: Seat) -> Seat {
    seat.level(20).items([ItemId::HEART; 3]).passive()
}

/// Sanity's Eclipse "deals damage to enemies", creeps among them.
#[test]
#[ignore = "pv3 RED: Sanity's Eclipse damages creeps (dotaoss heroes alone)"]
fn sanity_eclipse_damages_a_lane_creep() {
    let (mut s, [od, foe]) = TestServer::arena([
        Seat::rad(HeroId::OBSIDIAN_DESTROYER)
            .level(6)
            .learn(Ab::SANITY_ECLIPSE, 1)
            .passive(),
        sturdy(Seat::dire(HeroId::PUDGE).east(450)),
    ])
    .build();
    let creep = s.spawn_demo_melee_creep(od, Team::Dire, arena_offset(450, 150));
    s.unit(creep).hold();
    let mark = s.checkpoint();
    s.hero(od)
        .cast_on(Ab::SANITY_ECLIPSE, arena_east(450))
        .until_cast();
    s.advance(100.ms());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::SANITY_ECLIPSE)
        .assert_gt(0);
    s.observe_damage_since(mark, creep)
        .by_ability(Ab::SANITY_ECLIPSE)
        .assert_gt(0);
}
