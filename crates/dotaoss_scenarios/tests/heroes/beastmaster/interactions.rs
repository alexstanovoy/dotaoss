//! Cross-mechanics & edge-case tests for Beastmaster: TP Scroll channels & interrupts,
//! backpack swaps, Aegis death persistence, Silence/Root cast rules, flat + % CDR stacking.

use dotaoss_proto::{AbilityId as Ab, ControlKind, DamageKind, HeroId, ItemId, ItemSlot, Team};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{bm_passive_vs_axe, fx};

#[test]
fn beastmaster_primal_roar_primary_and_secondary_shove_interrupt_tp_scroll() {
    // Primary stun cancels enemy TP Scroll; secondary forced shove also interrupts enemy TP Scroll!
    // Orient NORTH-SOUTH so secondary shove goes cleanly +X into the open clearing.
    let (mut s, [bm, primary, secondary]) = TestServer::arena([
        Seat::rad(HeroId::BEASTMASTER)
            .offset(200, -100)
            .level(18)
            .learn(Ab::PRIMAL_ROAR, 3),
        Seat::dire(HeroId::AXE)
            .offset(200, 100)
            .item(ItemId::TOWN_PORTAL_SCROLL)
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .offset(230, 0)
            .item(ItemId::TOWN_PORTAL_SCROLL)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    let dire_f = s.fountain_pos(Team::Dire);
    s.hero(primary).refresh_hero(true, true);
    s.hero(secondary).refresh_hero(true, true);
    s.advance(100.ms());

    s.hero(primary)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, dire_f);
    s.hero(secondary)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, dire_f);
    s.advance(0.6.s());

    s.hero(bm).cast_on(Ab::PRIMAL_ROAR, primary).until_cast();
    s.advance(3.5.s());

    // Neither enemy teleported to Dire fountain: primary stays at (200, 100), secondary pushed +450 X to (680, 0).
    s.observe(primary).pos.assert_within(
        offset(ARENA_WEST, 200, 100),
        Interval::data("Primary TP cancelled by Primal Roar stun", fx(0)..=fx(20)),
    );
    s.observe(secondary).pos.assert_within(
        offset(ARENA_WEST, 680, 0),
        Interval::data(
            "Secondary TP cancelled by Primal Roar 450u shove (+one 15u push frame)",
            fx(0)..=fx(15),
        ),
    );
}

#[test]
#[ignore = "pv3 RED: ordering Summon Razorback mid-TP Scroll channel completes TP and casts at fountain in Dota 7029 (live: arrives at fountain & CD 29.8s, dotaoss: cancels TP at ARENA_WEST & CD 27.1s)"]
fn beastmaster_tp_scroll_completes_when_summon_razorback_ordered_mid_channel() {
    // Control: ordering Summon Razorback with no TP active casts immediately at ARENA_WEST (CD ~29.8s) in both engines.
    // When ordered mid-TP Scroll channel, live Dota 7029 lets TP complete to Radiant fountain and casts
    // Razorback upon arrival (CD 29.8s), whereas dotaoss immediately cancels TP at ARENA_WEST (CD 27.1s).
    let (mut s, [bm, _axe]) = bm_passive_vs_axe(7, &[(Ab::SUMMON_RAZORBACK, 1)], 1200);
    let rad_f = s.fountain_pos(Team::Radiant);
    s.hero(bm)
        .item(ItemId::TOWN_PORTAL_SCROLL)
        .refresh_hero(true, true);
    s.advance(100.ms());

    // Control: normal cast works identically in both engines.
    s.hero(bm).cast(Ab::SUMMON_RAZORBACK).until_cast();
    s.observe(bm)
        .ability(Ab::SUMMON_RAZORBACK)
        .cooldown
        .assert_in(Interval::data(
            "control: Razorback 30s CD",
            29.7.s()..=30.0.s(),
        ));
    s.hero(bm).refresh_hero(true, true);

    s.hero(bm).use_item_on(ItemId::TOWN_PORTAL_SCROLL, rad_f);
    s.advance(0.5.s());
    s.hero(bm).try_cast(Ab::SUMMON_RAZORBACK).allow_rejected();
    s.advance(3.2.s());

    s.observe(bm).pos.assert_within(
        rad_f,
        Interval::data("BM arrives at Radiant fountain after TP", fx(0)..=fx(600)),
    );
    s.observe(bm)
        .ability(Ab::SUMMON_RAZORBACK)
        .cooldown
        .assert_in(Interval::data(
            "Razorback cast after TP arrival (CD ~29.8s in live, 27.1s in dotaoss)",
            29.0.s()..=30.0.s(),
        ));
}

#[test]
fn beastmaster_aegis_reincarnation_preserves_summons() {
    // Dying with Aegis keeps active Boar alive through the 5s reincarnation window!
    let (mut s, [bm, axe]) = bm_passive_vs_axe(18, &[(Ab::SUMMON_RAZORBACK, 4)], 400);
    s.hero(bm).item("item_aegis");
    s.advance(100.ms());

    s.hero(bm).cast(Ab::SUMMON_RAZORBACK).until_cast();
    let boar = s.summoned(bm, Ab::SUMMON_RAZORBACK, "npc_dota_beastmaster_boar", 0);
    s.unit(boar).at(arena_east(-150)).hold();
    s.advance(100.ms());

    s.hero(axe).hit(bm, 5000, DamageKind::Pure);
    s.advance(1.5.s());
    s.observe_unit(boar).alive.assert_true();
    s.advance(4.5.s());
    s.observe(bm).alive.assert_true();
    s.observe(bm).item("item_aegis").has.assert_false();
    s.observe_unit(boar).alive.assert_true();
}

#[test]
#[ignore = "pv3 RED: backpacking Aghanim's Scepter keeps the existing Thunderhide in play in Dota 7029 (live: alive=true, hp 2100, 0u from its parked spot; dotaoss: despawns it, alive=false, hp 0)"]
fn thunderhide_survives_backpacking_scepter() {
    // Control: Boar survives backpacking Scepter in both engines, and max_mana drops 766 -> 471
    // (proving Scepter is in the backpack).
    // Live Dota 7029 keeps Thunderhide in play (alive, full 2100 HP, on its parked spot, not hidden
    // off-map); dotaoss despawns it immediately.
    let (mut s, [bm, _axe]) = bm_passive_vs_axe(10, &[(Ab::SUMMON_RAZORBACK, 4)], 1200);
    s.hero(bm).item("item_ultimate_scepter");
    s.advance(100.ms());
    s.observe(bm).max_mana.assert_eq(766);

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
    let parked = offset(ARENA_WEST, 0, 250);
    s.unit(boar).hold();
    s.unit(hide).at(parked).hold();
    s.advance(100.ms());

    s.hero(bm)
        .move_item_to("item_ultimate_scepter", ItemSlot::of::<6>());
    s.advance(300.ms());
    s.observe(bm).max_mana.assert_eq(471);
    s.observe_unit(boar).alive.assert_true();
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
fn beastmaster_cdr_flat_plus_octarine_and_silence_root_cast_rules() {
    // Octarine Core (20% CDR in 7.42a): Wild Axes 8s -> 6.4s, Primal Roar R3 60s -> 48.0s.
    // Flat + % CDR: L25L (-20s Primal Roar CD) + Octarine 20% -> (60 - 20) * 0.80 = 32.0s.
    // Root does NOT block Wild Axes; Silence DOES block Wild Axes.
    let (mut s, [bm, axe]) = TestServer::arena([
        Seat::rad(HeroId::BEASTMASTER)
            .level(25)
            .skills(&[(Ab::WILD_AXES, 4), (Ab::PRIMAL_ROAR, 3)])
            .item(ItemId::OCTARINE_CORE),
        Seat::dire(HeroId::AXE).east(380).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(bm)
        .cast_on(Ab::WILD_AXES, arena_east(380))
        .until_cast();
    s.observe(bm)
        .ability(Ab::WILD_AXES)
        .cooldown
        .assert_in(Interval::data(
            "Wild Axes with Octarine 20% CDR = 6.4s",
            6.2.s()..=6.4.s(),
        ));

    // Primal Roar R3 before L25L: 60s * 0.80 = 48.0s.
    s.hero(bm).cast_on(Ab::PRIMAL_ROAR, axe).until_cast();
    s.observe(bm)
        .ability(Ab::PRIMAL_ROAR)
        .cooldown
        .assert_in(Interval::data(
            "Primal Roar R3 with Octarine 20% CDR (60 * 0.80 = 48.0s)",
            47.7.s()..=48.0.s(),
        ));

    // Learn L25L (-20s Primal Roar CD): (60 - 20) * 0.80 = 32.0s.
    s.hero(bm)
        .refresh_hero(true, true)
        .talent("special_bonus_unique_beastmaster_7");
    s.advance(100.ms());
    s.hero(bm).cast_on(Ab::PRIMAL_ROAR, axe).until_cast();
    s.observe(bm)
        .ability(Ab::PRIMAL_ROAR)
        .cooldown
        .assert_in(Interval::data(
            "Primal Roar R3 with L25L -20s flat + Octarine 20% ((60 - 20) * 0.80 = 32.0s)",
            31.7.s()..=32.0.s(),
        ));

    // Root does NOT block Wild Axes; Silence DOES block Wild Axes.
    s.hero(bm).refresh_hero(true, true);
    s.hero(axe).control(bm, ControlKind::Root, 2.s());
    s.advance(100.ms());
    s.observe(bm).rooted.assert_true();
    s.hero(bm)
        .cast_on(Ab::WILD_AXES, arena_east(380))
        .until_cast();
    s.observe(bm)
        .ability(Ab::WILD_AXES)
        .cooldown
        .assert_in(Interval::data(
            "Wild Axes cast while rooted (6.4s Octarine CD)",
            6.1.s()..=6.4.s(),
        ));

    s.advance(2.2.s());
    s.hero(bm).refresh_hero(true, true);
    s.hero(axe).control(bm, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.observe(bm).silenced.assert_true();
    s.hero(bm)
        .try_cast_on(Ab::WILD_AXES, arena_east(380))
        .allow_rejected();
    s.advance(500.ms());
    s.observe(bm)
        .ability(Ab::WILD_AXES)
        .cooldown
        .assert_eq(0.s());
}
