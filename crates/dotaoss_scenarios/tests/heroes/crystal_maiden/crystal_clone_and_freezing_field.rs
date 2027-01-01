//! Section E: Shard Crystal Clone (`crystal_maiden_crystal_clone`) &
//! R — Freezing Field (`crystal_maiden_freezing_field` / `crystal_maiden_freezing_field_stop`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot, Team};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{cm_passive_vs_sven, fx};
use dotaoss_proto::UnitKind;
use dotaoss_testkit::arena_offset;

#[test]
fn crystal_clone_hop_phased_channel_safe_tp_safe_shatter_expiry_gleipnir_and_unlearned_frostbite() {
    // 1. Crystal Clone (Shard): mana 150, CD 12s, hop 275u over 0.3s, phased during slide,
    //    does NOT cancel Freezing Field channel OR TP Scroll (`IGNORE_CHANNEL`),
    //    shatters at 5.0s expiry to Frostbite enemies within 425u (+60 Gleipnir -> 485u)!
    let (mut s, [cm, near_foe, edge_foe]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .level(12)
            .skills(&[(Ab::FROSTBITE, 4), (Ab::FREEZING_FIELD, 2)])
            .shard()
            .item("item_tpscroll"),
        Seat::dire(HeroId::SVEN).east(400).item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE).east(460).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(cm).refresh_hero(true, true);
    s.advance(100.ms());

    // Cast Freezing Field, then Crystal Clone north: phased during slide, lands 275u north,
    // Freezing Field STILL active!
    s.hero(cm).cast(Ab::FREEZING_FIELD).until_cast();
    s.observe(cm).has_effect(Ef::FREEZING_FIELD).assert_true();
    s.hero(cm)
        .cast_on(Ab::CRYSTAL_CLONE, offset(ARENA_WEST, 0, 500))
        .until_cast();
    s.observe(cm)
        .ability(Ab::CRYSTAL_CLONE)
        .cooldown
        .assert_in(Interval::data("Crystal Clone CD = 12s", 11.s()..=12.s()));
    s.advance(100.ms());
    s.observe(cm).phased.assert_true();
    s.advance(400.ms());
    s.observe(cm).pos.assert_eq(offset(ARENA_WEST, 0, 275));
    s.observe(cm).has_effect(Ef::FREEZING_FIELD).assert_true();
    s.hero(cm).stop();

    // Fresh Crystal Clone (no Freezing Field explosions shattering it early) at ARENA_WEST:
    // at 5.0s expiry, bare 425u Frostbites near_foe (400u), misses edge_foe (460u)!
    s.hero(cm).at(ARENA_WEST).refresh_hero(true, true).hold();
    s.advance(100.ms());
    s.hero(cm)
        .cast_on(Ab::CRYSTAL_CLONE, offset(ARENA_WEST, 0, 500))
        .until_cast();
    s.advance(5.3.s());
    s.observe(near_foe).has_effect(Ef::FROSTBITE).assert_true();
    s.observe(edge_foe).has_effect(Ef::FROSTBITE).assert_false();

    // Wait Frostbite clear, equip Gleipnir (+60 -> 485u): clone expiry now Frostbites edge_foe (460u)!
    s.advance(3.2.s());
    s.hero(cm)
        .at(ARENA_WEST)
        .item("item_gungir")
        .refresh_hero(true, true)
        .hold();
    s.advance(100.ms());
    s.hero(cm)
        .cast_on(Ab::CRYSTAL_CLONE, offset(ARENA_WEST, 0, 500))
        .until_cast();
    s.advance(5.3.s());
    s.observe(edge_foe).has_effect(Ef::FROSTBITE).assert_true();

    // 2. Crystal Clone (`IGNORE_CHANNEL`) during TP Scroll preserves TP Scroll completion!
    s.hero(cm).at(ARENA_WEST).refresh_hero(true, true).hold();
    s.advance(100.ms());
    s.hero(cm).use_item_on(
        "item_tpscroll",
        dotaoss_scenarios::helpers::fountain(Team::Radiant),
    );
    s.advance(0.6.s());
    s.hero(cm)
        .cast_on(Ab::CRYSTAL_CLONE, offset(ARENA_WEST, 0, 500))
        .until_cast();
    s.advance(3.2.s());
    s.observe(cm).pos.assert_outside(ARENA_WEST, fx(1000));

    // 3. Unlearned Frostbite (level 0): clone expiry shatter does NOT apply Frostbite!
    let (mut s2, [cm2, foe2]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN).shard(),
        Seat::dire(HeroId::LINA).east(250),
    ])
    .passive()
    .build();
    s2.observe(cm2).ability(Ab::FROSTBITE).level.assert_eq(0);
    s2.hero(cm2)
        .cast_on(Ab::CRYSTAL_CLONE, offset(ARENA_WEST, -240, 0))
        .until_cast();
    s2.advance(5.4.s());
    s2.observe(foe2).has_effect(Ef::FROSTBITE).assert_false();
}

#[test]
fn crystal_clone_disjoints_ranged_attack_projectile() {
    let (mut s, [cm, lina]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .shard()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA).east(550).held().no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());
    let m = s.checkpoint();
    // Lina attack point 0.75s, projectile speed 1000 (0.55s flight): cast Clone at 0.90s mid-flight!
    s.hero(lina).attack(cm);
    s.advance(0.90.s());
    s.hero(lina).stop();
    s.hero(cm)
        .cast_on(Ab::CRYSTAL_CLONE, offset(ARENA_WEST, -300, 0))
        .until_cast();
    s.advance(0.8.s());
    s.observe_damage_since(m, cm).assert_eq(0);
}

#[test]
fn freezing_field_rank_sweep_mana_cd_slow_and_stop_cancel() {
    // Ranks 1..3 (Dota 7.42a build 7029):
    // Mana = 250 / 425 / 600, CD = 110 / 100 / 90s, cast_point = 0s, channel = 10s,
    // radius = 810, MS slow = -40% (Sven 325 -> 195), slow_duration = 1.0s!
    for (rank, mana_cost, cd_s) in [(1u8, 250, 110u64), (2, 425, 100), (3, 600, 90)] {
        let (mut s, [cm, sven]) = cm_passive_vs_sven(18, &[(Ab::FREEZING_FIELD, rank)], 400);
        s.hero(cm).set_vitals(None, Some(700));
        s.hero(sven).item(ItemId::HEART);
        s.advance(100.ms());

        s.hero(cm).cast(Ab::FREEZING_FIELD).until_cast();
        s.observe(cm).mana.assert_in(Interval::data(
            "700 - mana_cost + regen",
            (700 - mana_cost)..=(700 - mana_cost + 3),
        ));
        s.observe(cm)
            .ability(Ab::FREEZING_FIELD)
            .cooldown
            .assert_in(Interval::data(
                "Freezing Field CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));
        s.observe(cm).has_effect(Ef::FREEZING_FIELD).assert_true();

        s.advance(0.4.s());
        s.observe(sven)
            .has_effect(Ef::FREEZING_FIELD_SLOW)
            .assert_true();
        s.observe(sven).move_speed.assert_eq(fx(195));

        // Stopping cancels Freezing Field; slow lingers ~1.0s then clears!
        s.hero(cm).stop();
        s.advance(100.ms());
        s.observe(cm).has_effect(Ef::FREEZING_FIELD).assert_false();
        s.advance(1.2.s());
        s.observe(sven)
            .has_effect(Ef::FREEZING_FIELD_SLOW)
            .assert_false();
        s.observe(sven).move_speed.assert_eq(fx(325));
    }
}

#[test]
fn freezing_field_scepter_mobile_self_slow_stop_cd_frostbite_once_and_interrupts() {
    // Scepter Freezing Field:
    // - Mobile with -75% self MS (CM 280 * 0.25 -> floor 100 min MS cap!).
    // - `FREEZING_FIELD_STOP` starts on 1.0s cooldown!
    // - Moving keeps Freezing Field active!
    // - Applies Frostbite to enemy after 2.0s dwell ONCE per cast (dispelling does NOT reapply)!
    // - `FREEZING_FIELD_STOP` ends it cleanly once off CD!
    // - Global Silence / enemy Stun interrupts Scepter Freezing Field!
    let (mut s, [cm, sven, sil]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .level(20)
            .skills(&[(Ab::FROSTBITE, 4), (Ab::FREEZING_FIELD, 3)])
            .talent(TalentSlot::of::<4>())
            .scepter(),
        Seat::dire(HeroId::SVEN)
            .east(350)
            .level(25)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SILENCER)
            .east(900)
            .level(6)
            .learn(Ab::GLOBAL_SILENCE, 1),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(cm).cast(Ab::FREEZING_FIELD).until_cast();
    s.advance(166.ms());
    s.observe(cm).has_effect(Ef::FREEZING_FIELD).assert_true();
    s.observe(cm)
        .ability(Ab::FREEZING_FIELD_STOP)
        .cooldown
        .assert_in(Interval::data(
            "Scepter Stop starts on 1.0s CD",
            0.5.s()..=1.0.s(),
        ));
    // CM 280 * 0.25 = 70 -> clamped to Dota min move speed 100!
    s.observe(cm).move_speed.assert_eq(fx(100));

    // Move CM north: Freezing Field stays active! At 1.5s dwell: not Frostbitten yet.
    s.hero(cm).move_to(offset(ARENA_WEST, 0, 200));
    s.advance(1.3.s());
    s.observe(cm).pos.assert_outside(ARENA_WEST, fx(60));
    s.observe(cm).has_effect(Ef::FREEZING_FIELD).assert_true();
    s.observe(sven).has_effect(Ef::FROSTBITE).assert_false();

    // Past 2.0s dwell (total ~2.4s): Sven is Frostbitten!
    s.advance(1.0.s());
    s.observe(sven).has_effect(Ef::FROSTBITE).assert_true();

    // Dispel Frostbite from Sven and wait another 2.5s inside Freezing Field -> NEVER reapplied!
    s.hero(sven).dispel(false, false);
    s.advance(2.5.s());
    s.observe(cm).has_effect(Ef::FREEZING_FIELD).assert_true();
    s.observe(sven).has_effect(Ef::FROSTBITE).assert_false();

    // `FREEZING_FIELD_STOP` ends Scepter Freezing Field immediately!
    s.hero(cm).cast(Ab::FREEZING_FIELD_STOP).until_cast();
    s.advance(100.ms());
    s.observe(cm).has_effect(Ef::FREEZING_FIELD).assert_false();
    s.observe(cm).move_speed.assert_eq(fx(280));

    // Global Silence interrupts Scepter Freezing Field immediately!
    s.hero(cm)
        .refresh_hero(true, true)
        .cast(Ab::FREEZING_FIELD)
        .until_cast();
    s.observe(cm).has_effect(Ef::FREEZING_FIELD).assert_true();
    s.hero(sil).cast(Ab::GLOBAL_SILENCE).until_cast();
    s.advance(200.ms());
    s.observe(cm).has_effect(Ef::FREEZING_FIELD).assert_false();
}

#[test]
fn cm_crystal_nova_during_tp_scroll_completes_tp_and_defers_cast() {
    let (mut s, [cm, _sven]) = cm_passive_vs_sven(7, &[(Ab::CRYSTAL_NOVA, 4)], 400);
    s.hero(cm)
        .item("item_tpscroll")
        .refresh_hero(true, true)
        .set_vitals(None, Some(300));
    s.advance(100.ms());

    s.hero(cm).use_item_on(
        "item_tpscroll",
        dotaoss_scenarios::helpers::fountain(Team::Radiant),
    );
    s.advance(0.6.s());
    // In-test control: TP Scroll spent 75 mana and is channeling from ARENA_WEST in both engines.
    s.observe(cm).pos.assert_eq(ARENA_WEST);
    s.observe(cm)
        .mana
        .assert_in(Interval::data("TP Scroll spent 75 mana", 225..=229));

    s.hero(cm)
        .try_cast_on(Ab::CRYSTAL_NOVA, arena_east(400))
        .allow_rejected();
    s.advance(3.2.s());
    s.observe(cm).pos.assert_outside(ARENA_WEST, fx(1000));
    s.observe(cm)
        .ability(Ab::CRYSTAL_NOVA)
        .cooldown
        .assert_eq(Duration::ZERO);
}

/// Scepter Freezing Field (`can_move = 1`): can Crystal Maiden cast Frostbite / Crystal Nova /
/// Glimmer Cape while Scepter Freezing Field is active without cancelling Freezing Field?
#[test]
fn freezing_field_scepter_allows_casting_spells_and_items_without_canceling() {
    let (mut s, [cm, sven]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .level(18)
            .skills(&[
                (Ab::CRYSTAL_NOVA, 4),
                (Ab::FROSTBITE, 4),
                (Ab::FREEZING_FIELD, 3),
            ])
            .scepter()
            .item("item_glimmer_cape"),
        Seat::dire(HeroId::SVEN)
            .east(400)
            .level(20)
            .items([ItemId::HEART; 2]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(cm).cast(Ab::FREEZING_FIELD).until_cast();
    s.advance(300.ms());
    s.observe(cm).has_effect(Ef::FREEZING_FIELD).assert_true();

    // Cast Frostbite during Scepter Freezing Field -> does Freezing Field continue?
    s.hero(cm).cast_on(Ab::FROSTBITE, sven).until_cast();
    s.advance(300.ms());
    s.observe(sven).has_effect(Ef::FROSTBITE).assert_true();
    s.observe(cm).has_effect(Ef::FREEZING_FIELD).assert_true();

    // Cast Crystal Nova during Scepter Freezing Field -> does Freezing Field continue?
    s.hero(cm)
        .cast_on(Ab::CRYSTAL_NOVA, arena_east(400))
        .until_cast();
    s.advance(300.ms());
    s.observe(sven).has_effect(Ef::CRYSTAL_NOVA).assert_true();
    s.observe(cm).has_effect(Ef::FREEZING_FIELD).assert_true();
}

/// Enemy hero killing Crystal Clone early triggers Frostbite shatter, and Crystal Clone can be
/// cast while Rooted (sliding Crystal Maiden 275u away from the clone).
#[test]
fn crystal_clone_early_kill_shatter_and_casts_while_rooted() {
    let (mut s, [cm, sven]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .level(12)
            .learn(Ab::FROSTBITE, 4)
            .shard(),
        Seat::dire(HeroId::SVEN)
            .east(200)
            .item(ItemId::RAPIER)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Cast Crystal Clone north (leaves clone at ARENA_WEST, CM slides north to (0, 275)).
    s.hero(cm)
        .cast_on(Ab::CRYSTAL_CLONE, offset(ARENA_WEST, 0, 500))
        .until_cast();
    s.advance(150.ms());
    // Enemy Sven attack-moves onto ARENA_WEST to kill the 150 HP clone with 1 Rapier hit (< 2s, well before 5s).
    s.hero(sven).attack(ARENA_WEST);
    s.advance(1.8.s());
    s.hero(sven).hold();
    s.observe(sven).has_effect(Ef::FROSTBITE).assert_true();

    // Wait out Frostbite, root CM -> Crystal Clone still casts and slides 275u north.
    s.advance(3.5.s());
    s.hero(cm).at(ARENA_WEST).refresh_hero(true, true).hold();
    s.hero(cm).root_self(3.s());
    s.advance(100.ms());
    s.observe(cm).rooted.assert_true();
    s.hero(cm)
        .cast_on(Ab::CRYSTAL_CLONE, offset(ARENA_WEST, 0, 500))
        .until_cast();
    s.advance(400.ms());
    s.observe(cm).pos.assert_within(
        offset(ARENA_WEST, 0, 275),
        Interval::data(
            "Rooted Crystal Clone still slides 275u north",
            fx(0)..=fx(5),
        ),
    );
}

/// Crystal Clone shatter with Frostbite at level 0 applies no Frostbite, and backpacking Scepter
/// mid-channel of Freezing Field does not cancel the active Freezing Field.
#[test]
fn crystal_clone_unlearned_frostbite_and_scepter_backpack_mid_ult() {
    let (mut s, [cm, foe]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .level(10)
            .learn(Ab::FREEZING_FIELD, 2)
            .shard()
            .item("item_ultimate_scepter")
            .item("item_kaya")
            .passive(),
        Seat::dire(HeroId::SVEN)
            .east(120)
            .level(10)
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .build();

    // 1. Crystal Clone with Frostbite at level 0: does shattering clone still apply Frostbite R1 or nothing?
    s.hero(cm)
        .cast_on(Ab::CRYSTAL_CLONE, offset(ARENA_WEST, 0, -400))
        .until_cast();
    s.advance(5.2.s());
    s.observe(foe).has_effect(Ef::FROSTBITE).assert_false();

    // 2. Start Scepter Freezing Field, backpack Scepter mid-ult -> does Freezing Field continue or cancel?
    s.hero(cm).at(ARENA_WEST).refresh_hero(true, true).hold();
    s.hero(cm)
        .cast(Ab::FREEZING_FIELD)
        .until_effect(cm, Ef::FREEZING_FIELD);
    s.advance(500.ms());
    s.hero(cm).backpack("item_ultimate_scepter", 0);
    s.advance(500.ms());
    s.observe(cm).has_effect(Ef::FREEZING_FIELD).assert_true();
}

/// The clone wears Crystal Maiden's own armor, 7.77 at level 18: 150 physical damage leaves it
/// 48 of its 150 health.
#[test]
#[ignore = "pv3 RED: the Crystal Clone has no armor"]
fn crystal_clone_wears_crystal_maidens_own_armor() {
    let (mut s, [maiden, _]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .level(18)
            .skills(&[(Ab::FROSTBITE, 4)])
            .shard()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN).east(900).held().no_auto_attack(),
    ])
    .build();
    let own = s.view(maiden).armor;
    s.hero(maiden)
        .cast_on(Ab::CRYSTAL_CLONE, arena_offset(0, 600))
        .until_cast();
    s.advance(500.ms());
    let clone = s.require_unit(maiden, |unit| {
        unit.kind == UnitKind::CreepMelee && unit.max_hp == 150
    });

    assert_eq!(s.unit_view(clone).armor, own, "armor of the Crystal Clone");
}
