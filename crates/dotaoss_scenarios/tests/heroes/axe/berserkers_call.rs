//! Section C: Q — Berserker's Call (`axe_berserkers_call`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot, Team};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{axe_passive_vs_sven, axe_vs_sven, fx};

#[test]
fn berserkers_call_rank_sweep_mana_cd_armor_and_duration_timeline() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 90 / 100 / 110 / 120, CD = 18 / 16 / 14 / 12s, cast_point = 0.3s,
    // bonus_armor = 12 / 13 / 14 / 15, duration = 2.1 / 2.4 / 2.7 / 3.0s.
    for (rank, mana_cost, cd_s, armor_bonus, dur_ms) in [
        (1u8, 90, 18u64, 12, 2100u64),
        (2, 100, 16, 13, 2400),
        (3, 110, 14, 14, 2700),
        (4, 120, 12, 15, 3000),
    ] {
        let (mut s, [axe, _ally, sven]) = TestServer::arena([
            Seat::rad(HeroId::AXE)
                .level(7)
                .learn(Ab::BERSERKERS_CALL, rank),
            Seat::rad(HeroId::CRYSTAL_MAIDEN).east(-200),
            Seat::dire(HeroId::SVEN).east(200),
        ])
        .passive()
        .build();
        s.hero(axe).set_vitals(None, Some(300));
        s.advance(100.ms());

        s.observe(axe).armor.assert_ratio(9, 2, "L7 Axe base armor");

        s.hero(axe).cast(Ab::BERSERKERS_CALL).until_cast();
        s.observe(axe).mana.assert_in(Interval::data(
            "300 - mana_cost + 0.3s regen",
            (300 - mana_cost)..=(300 - mana_cost + 2),
        ));
        s.observe(axe)
            .ability(Ab::BERSERKERS_CALL)
            .cooldown
            .assert_in(Interval::data(
                "Call CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));
        s.observe(axe)
            .armor
            .assert_ratio(9 + armor_bonus * 2, 2, "L7 Axe + Call armor");
        s.observe(axe)
            .has_effect(Ef::BERSERKERS_CALL_ARMOR)
            .assert_true();
        s.observe(sven).taunted.assert_true();
        s.observe(sven)
            .has_effect(Ef::BERSERKERS_CALL)
            .assert_true();

        // Mid-beat check (~50% duration) and near-end check (dur - 250ms), then past expiry (+250ms).
        s.advance(Duration::from_millis(dur_ms / 2));
        s.observe(sven).taunted.assert_true();
        s.observe(axe)
            .has_effect(Ef::BERSERKERS_CALL_ARMOR)
            .assert_true();

        s.advance(Duration::from_millis(dur_ms / 2 - 250));
        s.observe(sven).taunted.assert_true();

        s.advance(500.ms());
        s.observe(sven).taunted.assert_false();
        s.observe(sven)
            .has_effect(Ef::BERSERKERS_CALL)
            .assert_false();
        s.observe(axe)
            .has_effect(Ef::BERSERKERS_CALL_ARMOR)
            .assert_false();
        s.observe(axe)
            .armor
            .assert_ratio(9, 2, "L7 Axe armor restored");
    }
}

#[test]
fn berserkers_call_radius_boundaries_bare_l25r_and_gleipnir() {
    // Base radius = 315 (+24 hero hull -> 339 center-to-center; test 320 inside vs 360 outside).
    // L25R TalentSlot::of::<7>() (+70 -> 385 + 24 = 409; test 395 inside vs 430 outside).
    // Gleipnir (+60 -> 445 + 24 = 469; test 455 inside vs 490 outside).
    let (mut s, [axe, sven]) = axe_passive_vs_sven(25, &[(Ab::BERSERKERS_CALL, 4)], 360);
    s.hero(axe).cast(Ab::BERSERKERS_CALL).until_cast();
    s.observe(sven).taunted.assert_false();

    s.hero(axe).refresh_hero(true, true);
    s.hero(sven).at(arena_east(320));
    s.advance(100.ms());
    s.hero(axe).cast(Ab::BERSERKERS_CALL).until_cast();
    s.observe(sven).taunted.assert_true();
    s.advance(3.2.s());

    s.hero(axe)
        .talent(TalentSlot::of::<7>())
        .refresh_hero(true, true);
    s.hero(sven).at(arena_east(395));
    s.advance(100.ms());
    s.hero(axe).cast(Ab::BERSERKERS_CALL).until_cast();
    s.observe(sven).taunted.assert_true();
    s.advance(3.2.s());

    s.hero(axe).refresh_hero(true, true);
    s.hero(sven).at(arena_east(430));
    s.advance(100.ms());
    s.hero(axe).cast(Ab::BERSERKERS_CALL).until_cast();
    s.observe(sven).taunted.assert_false();

    s.hero(axe).item("item_gungir").refresh_hero(true, true);
    s.hero(sven).at(arena_east(455));
    s.advance(100.ms());
    s.hero(axe).cast(Ab::BERSERKERS_CALL).until_cast();
    s.observe(sven).taunted.assert_true();
    s.advance(3.2.s());

    s.hero(axe).refresh_hero(true, true);
    s.hero(sven).at(arena_east(490));
    s.advance(100.ms());
    s.hero(axe).cast(Ab::BERSERKERS_CALL).until_cast();
    s.observe(sven).taunted.assert_false();
}

#[test]
fn berserkers_call_l15l_armor_bkb_pierce_dormant_shard_bh_forced_attack_and_death_end() {
    let (mut s, [axe, foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(15)
            .learn(Ab::BERSERKERS_CALL, 4)
            .learn(Ab::BATTLE_HUNGER, 2)
            .talent(TalentSlot::of::<2>()) // L15L +10 Call armor -> +25 total
            .shard()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(220)
            .level(7)
            .learn(Ab::MEAT_HOOK, 4)
            .item("item_black_king_bar")
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.observe(axe)
        .armor
        .assert_ratio(13, 2, "L15 Axe base armor");

    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_atk = s.checkpoint();
    s.hero(axe).cast(Ab::BERSERKERS_CALL).until_cast();
    s.observe(axe)
        .armor
        .assert_ratio(63, 2, "L15 Axe + Call + L15L armor = 31.5");
    s.observe(foe).taunted.assert_true();
    // Under Debuff Immunity (BKB), Shard Battle Hunger is applied dormant (deals 0 Pure damage while BKB holds).
    s.observe(foe).has_effect(Ef::BATTLE_HUNGER).assert_true();

    // Taunted BKB foe is forced to attack Axe, while dormant Battle Hunger deals 0 damage.
    s.advance(1.5.s());
    s.observe_damage_since(m_atk, axe)
        .by_attack()
        .assert_in(Interval::data(
            "Taunted BKB Pudge forced attacks on 31.5-armor Axe",
            10..=120,
        ));
    s.observe_damage_since(m_atk, foe)
        .by_ability(Ab::BATTLE_HUNGER)
        .assert_eq(0);

    // Axe dies -> taunt ends immediately!
    s.hero(axe).suicide();
    s.wait_death(axe);
    s.advance(100.ms());
    s.observe(foe).taunted.assert_false();
    s.observe(foe)
        .has_effect(Ef::BERSERKERS_CALL)
        .assert_false();
}

#[test]
fn berserkers_call_blocks_move_and_cast_orders_while_taunted() {
    let (mut s, [axe, foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(7)
            .learn(Ab::BERSERKERS_CALL, 4),
        Seat::dire(HeroId::PUDGE)
            .east(220)
            .level(7)
            .learn(Ab::MEAT_HOOK, 4),
    ])
    .passive()
    .build();
    s.hero(axe).cast(Ab::BERSERKERS_CALL).until_cast();
    s.observe(foe).taunted.assert_true();

    s.hero(foe)
        .try_cast_on(Ab::MEAT_HOOK, ARENA_WEST)
        .allow_rejected();
    s.advance(0.5.s());
    s.observe(foe)
        .ability(Ab::MEAT_HOOK)
        .cooldown
        .assert_eq(Duration::ZERO);

    s.hero(foe)
        .try_move_to(arena_east(1200))
        .expect_any_rejected();
}

#[test]
fn berserkers_call_shard_battle_hunger_levels_and_ignores_linkens_lotus() {
    // 1. Shard with Battle Hunger unlearned (level 0): applies NO Battle Hunger, never pops Linken's/Lotus.
    let (mut s, [axe, foe]) = axe_passive_vs_sven(7, &[(Ab::BERSERKERS_CALL, 4)], 220);
    s.hero(axe).shard();
    s.hero(foe)
        .item(ItemId::LINKENS_SPHERE)
        .item("item_lotus_orb");
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    s.hero(axe).cast(Ab::BERSERKERS_CALL).until_cast();
    s.observe(foe).taunted.assert_true();
    s.observe(foe).has_effect(Ef::BATTLE_HUNGER).assert_false();
    s.observe(foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_eq(Duration::ZERO);
    s.observe(axe).taunted.assert_false();

    // 2. Learn Battle Hunger R2 (16 DPS = 8 per 0.5s tick): Shard Call applies R2 Battle Hunger
    //    without popping Linken's or reflecting via Lotus!
    s.advance(3.2.s());
    s.hero(axe)
        .learn(Ab::BATTLE_HUNGER, 2)
        .refresh_hero(true, true);
    s.hero(foe)
        .refresh_hero(true, true)
        .use_item_on("item_lotus_orb", foe)
        .until_cast();
    let m = s.checkpoint();
    s.hero(axe).cast(Ab::BERSERKERS_CALL).until_cast();
    s.observe(foe).has_effect(Ef::BATTLE_HUNGER).assert_true();
    s.observe(axe).has_effect(Ef::BATTLE_HUNGER).assert_false();
    s.observe(foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_eq(Duration::ZERO);
    // Advance 0.3s to separate from the t=0 Battle Hunger tick (pinned by
    // `battle_hunger_ticks_immediately_on_application_and_deals_25_ticks`), then verify 1.0s = 2 ticks (16).
    s.advance(0.3.s());
    let m_steady = s.checkpoint();
    s.advance(1.0.s());
    s.observe_damage_since(m_steady, foe)
        .by_ability(Ab::BATTLE_HUNGER)
        .assert_eq(16);
    let _ = m;
}

#[test]
fn berserkers_call_armor_and_taunt_dispel_and_status_resistance() {
    let (mut s, [axe, foe]) = axe_passive_vs_sven(7, &[(Ab::BERSERKERS_CALL, 4)], 220);
    s.hero(foe).item("item_sange_and_yasha");
    s.advance(100.ms());

    s.hero(axe).cast(Ab::BERSERKERS_CALL).until_cast();
    s.observe(foe).taunted.assert_true();
    s.observe(axe)
        .has_effect(Ef::BERSERKERS_CALL_ARMOR)
        .assert_true();

    // Strong dispel on foe does NOT remove Berserker's Call taunt!
    s.hero(foe).dispel(true, false);
    s.advance(100.ms());
    s.observe(foe).taunted.assert_true();

    // Basic dispel of buffs on Axe does NOT remove Berserker's Call armor!
    s.hero(axe).dispel(false, true);
    s.advance(100.ms());
    s.observe(axe)
        .has_effect(Ef::BERSERKERS_CALL_ARMOR)
        .assert_true();

    // Status resistance (SnY 16%) shortens Call taunt from 3.0s to 2.52s!
    s.advance(2.0.s()); // total 2.2s
    s.observe(foe).taunted.assert_true();
    s.advance(0.55.s()); // total 2.75s (> 2.52s, < 3.0s)
    s.observe(foe).taunted.assert_false();
}

#[test]
fn berserkers_call_interrupts_tp_hits_invisible_creeps_and_tp_cancel_self() {
    // 1. Call interrupts enemy TP Scroll channel and taunts both hero & creep!
    let (mut s, [axe, foe]) = axe_vs_sven(7, &[(Ab::BERSERKERS_CALL, 4)], 220);
    let creep = s.spawn_demo_melee_creep(axe, Team::Dire, offset(ARENA_WEST, 120, 140));
    s.hero(foe)
        .item("item_tpscroll")
        .item("item_invis_sword")
        .refresh_hero(true, true);
    s.advance(100.ms());

    let foe_start = arena_east(220);
    s.hero(foe).use_item_on(
        "item_tpscroll",
        dotaoss_scenarios::helpers::fountain(Team::Dire),
    );
    s.advance(0.6.s());
    s.hero(axe).cast(Ab::BERSERKERS_CALL).until_cast();
    s.observe(foe).taunted.assert_true();
    s.observe(creep).taunted.assert_true();
    // Wait past 3.0s TP channel: foe stayed near arena (TP was interrupted).
    s.advance(3.2.s());
    s.observe(foe).pos.assert_within(
        foe_start,
        Interval::data("TP cancelled near arena", fx(0)..=fx(260)),
    );

    // 2. Call taunts invisible enemy (Shadow Blade)!
    s.hero(axe).refresh_hero(true, true);
    s.hero(foe).at(arena_east(220)).hold();
    s.hero(foe).use_item("item_invis_sword").until_cast();
    s.advance(0.5.s());
    s.observe(foe).invisible.assert_true();
    s.hero(axe).cast(Ab::BERSERKERS_CALL).until_cast();
    s.observe(foe).taunted.assert_true();
}

#[test]
fn berserkers_call_during_tp_scroll_completes_tp_and_defers_call() {
    let (mut s, [axe, foe]) = axe_vs_sven(7, &[(Ab::BERSERKERS_CALL, 4)], 220);
    s.hero(axe).item("item_tpscroll").refresh_hero(true, true);
    s.advance(100.ms());
    // In-test control: Axe starts at ARENA_WEST with Berserker's Call ready (0s CD) in both engines.
    s.observe(axe).pos.assert_eq(ARENA_WEST);
    s.observe(axe)
        .ability(Ab::BERSERKERS_CALL)
        .cooldown
        .assert_eq(Duration::ZERO);

    // Start channeling TP Scroll to Radiant fountain, then order Berserker's Call at t=0.5s.
    // Live Dota 7029 keeps channeling TP to completion (3.0s) and defers Call until arrival (pos >
    // 1000u away from ARENA_WEST, Call CD ~11.8s at t=3.7s).
    s.hero(axe).use_item_on(
        "item_tpscroll",
        dotaoss_scenarios::helpers::fountain(Team::Radiant),
    );
    s.advance(0.5.s());
    s.hero(axe).try_cast(Ab::BERSERKERS_CALL).allow_rejected();
    s.advance(3.2.s());
    s.observe(axe).pos.assert_outside(ARENA_WEST, fx(1000));
    s.observe(axe)
        .ability(Ab::BERSERKERS_CALL)
        .cooldown
        .assert_in(Interval::data(
            "Deferred Call cast on TP arrival: live 11.8s in 2 runs, +-1 0.1s CD read step",
            11.7.s()..=11.9.s(),
        ));
    let _ = foe;
}

#[test]
fn berserkers_call_silenced_and_insufficient_mana_rejected() {
    let (mut s, [axe, foe]) = axe_passive_vs_sven(7, &[(Ab::BERSERKERS_CALL, 4)], 200);
    // Silenced: Berserker's Call does not cast (cooldown stays 0, foe not taunted).
    s.hero(axe)
        .control(axe, dotaoss_proto::ControlKind::Silence, 1.5.s());
    s.observe(axe).silenced.assert_true();
    s.hero(axe).try_cast(Ab::BERSERKERS_CALL).allow_rejected();
    s.advance(0.5.s());
    s.observe(foe).taunted.assert_false();
    s.observe(axe)
        .ability(Ab::BERSERKERS_CALL)
        .cooldown
        .assert_eq(Duration::ZERO);
    s.advance(1.2.s());

    // Insufficient mana (50 < 120): rejected at admission (hard-stopping check placed last).
    s.hero(axe).set_vitals(None, Some(50));
    s.advance(100.ms());
    s.hero(axe)
        .try_cast(Ab::BERSERKERS_CALL)
        .expect_any_rejected();
}

/// The call orders an attack, and the order outlives it: on live the called Sven, whose own attacks
/// are off, swings on at Axe until told otherwise.
#[test]
#[ignore = "pv3 RED: a called enemy stops attacking when Berserker's Call ends: in the next 3 s live's Sven lands two more hits for 150, dotaoss's none"]
fn a_called_enemy_attacks_on_after_the_call() {
    let (mut s, [axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(10)
            .learn(Ab::BERSERKERS_CALL, 1)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN).east(250).level(10),
    ])
    .passive()
    .build();
    s.advance(300.ms());
    let called = s.checkpoint();
    s.hero(axe).cast(Ab::BERSERKERS_CALL).until_cast();
    s.wait_effect_end(sven, Ef::BERSERKERS_CALL);
    // Control: he hits Axe once or twice while called.
    s.observe_damage_since(called, axe)
        .by_attack()
        .assert_in(Interval::data("1 or 2 hits of 41..=54", 41..=108));
    s.advance(200.ms());
    let freed = s.checkpoint();
    s.advance(3.s());
    s.observe_damage_since(freed, axe)
        .by_attack()
        .assert_in(Interval::data("2 hits of 67..=84", 134..=168));
}
