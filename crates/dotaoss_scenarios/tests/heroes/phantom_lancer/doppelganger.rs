//! Doppelganger (W) scenarios for Phantom Lancer.

use dotaoss_proto::{AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::fx;

#[test]
fn pl_doppelganger_all_ranks_cd_vanish_dispel_illusions_and_talents() {
    // Doppelganger R1..R4:
    // mana: 70, cd: 22/18/14/10 (-3s L25R TalentSlot::of::<7>() -> 7s),
    // cast_range: 575 (+125 L10L TalentSlot::of::<0>() -> 700), target_aoe: 325, delay: 1.0s,
    // Basic Dispel + 1.0s vanish (invulnerable=true, stunned=true, ethereal=true),
    // spawns 2 illusions: bright (100% dmg taken) + fragile (600% dmg taken)!
    let (mut s, [pl, ns]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_LANCER).level(25),
        Seat::dire(HeroId::NIGHT_STALKER)
            .east(350)
            .level(10)
            .learn(Ab::VOID, 4),
    ])
    .passive()
    .build();

    // 1. Apply Night Stalker Void BEFORE any illusions exist -> R1 Doppelganger Basic Dispels Void, 22s CD,
    //    vanishes with invulnerable+stunned+ethereal, lands within 325u, spawns 100% + 600% illusions!
    s.hero(pl).learn(Ab::DOPPELGANGER, 1);
    s.advance(100.ms());
    s.hero(ns).cast_on(Ab::VOID, pl).until_cast();
    s.advance(0.3.s());
    s.observe(pl)
        .has_effect(Ef::NIGHT_STALKER_VOID)
        .assert_true();

    let dest = offset(ARENA_WEST, 0, 200);
    s.hero(pl).cast_on(Ab::DOPPELGANGER, dest).until_cast();
    s.observe(pl)
        .ability(Ab::DOPPELGANGER)
        .cooldown
        .assert_in(Interval::data(
            "Doppelganger R1 22s CD",
            21.7.s()..=22.0.s(),
        ));
    s.observe(pl)
        .has_effect(Ef::NIGHT_STALKER_VOID)
        .assert_false();
    s.advance(0.4.s());
    s.observe(pl).invulnerable.assert_true();
    s.observe(pl).stunned.assert_true();
    s.observe(pl).ethereal.assert_true();
    s.advance(0.9.s());
    s.observe(pl).invulnerable.assert_false();
    s.observe(pl).pos.assert_within(
        dest,
        Interval::data(
            "325 target_aoe and a step to a free cell",
            fx(0)..=fx(325 + 24),
        ),
    );

    // Verify both Doppelganger illusions spawn alive! (100% vs 600% dmg-taken pair verified in legacy_non_vscript.)
    let ill0 = s.illusion(pl, 0);
    let ill1 = s.illusion(pl, 1);
    s.unit(ill0).stop();
    s.unit(ill1).stop();
    s.observe(ill0).alive.assert_true();
    s.observe(ill1).alive.assert_true();
    let _ = DamageKind::Pure;

    // 2. R2..R4 CD sweep (18 / 14 / 10s), keeping illusions centered at dest (0, 200)!
    for cd_s in [18u64, 14, 10] {
        s.hero(pl)
            .learn(Ab::DOPPELGANGER, 1)
            .refresh_hero(true, true);
        s.advance(100.ms());
        s.hero(pl).cast_on(Ab::DOPPELGANGER, dest).until_cast();
        s.observe(pl)
            .ability(Ab::DOPPELGANGER)
            .cooldown
            .assert_in(Interval::data(
                "Doppelganger rank CD",
                (cd_s * 1000 - 200).ms()..=(cd_s * 1000).ms(),
            ));
        s.advance(1.3.s());
    }

    // 3. L25R (-3s CD -> 7s) + L10L (+125 cast range: 575 -> 700, casts 680u east from clear south lane)!
    let start_south = offset(ARENA_WEST, 0, -250);
    let target_680 = offset(start_south, 680, 0);
    s.hero(pl)
        .at(start_south)
        .hold()
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<7>())
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(pl)
        .cast_on(Ab::DOPPELGANGER, target_680)
        .until_cast();
    s.observe(pl)
        .ability(Ab::DOPPELGANGER)
        .cooldown
        .assert_in(Interval::data(
            "L25R -3s Doppelganger CD (7s)",
            6.7.s()..=7.0.s(),
        ));
    s.advance(1.3.s());
    s.observe(pl).pos.assert_within(
        target_680,
        Interval::data(
            "325 target_aoe and a step to a free cell, live up to 342",
            fx(0)..=fx(325 + 24),
        ),
    );
    let _ = (ItemId::HEART, arena_east(0));
}

#[test]
fn pl_doppelganger_root_disables_cast() {
    let (mut s, [pl, ns]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_LANCER)
            .level(10)
            .learn(Ab::DOPPELGANGER, 4),
        Seat::dire(HeroId::NIGHT_STALKER)
            .east(350)
            .level(10)
            .item("item_rod_of_atos"),
    ])
    .passive()
    .build();

    s.hero(ns).use_item_on("item_rod_of_atos", pl).until_cast();
    s.advance(0.6.s());
    s.observe(pl).rooted.assert_true();
    s.hero(pl)
        .try_cast_on(Ab::DOPPELGANGER, arena_east(300))
        .expect_any_rejected();
}

#[test]
fn pl_doppelganger_gathers_and_relocates_manta_illusions() {
    // Live Dota 7.42a build 7029: Doppelganger gathers PL's Manta illusions within 900u search
    // radius and relocates them together with PL to the target area.
    let (mut s, [pl, _axe]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_LANCER)
            .level(10)
            .learn(Ab::DOPPELGANGER, 4)
            .item(ItemId::MANTA),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .passive()
    .build();
    s.hero(pl).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill0 = s.illusion(pl, 0);
    s.unit(ill0).at(arena_east(750)).hold();
    s.advance(100.ms());

    let dest = offset(ARENA_WEST, 0, 500);
    s.hero(pl).cast_on(Ab::DOPPELGANGER, dest).until_cast();
    s.advance(1.3.s());
    s.observe(pl).pos.assert_within(
        dest,
        Interval::data("PL lands in 325u target_aoe", fx(0)..=fx(400)),
    );
    s.observe(ill0).pos.assert_within(
        dest,
        Interval::data(
            "Manta illusion gathered from 901u to target_aoe",
            fx(0)..=fx(400),
        ),
    );
}
