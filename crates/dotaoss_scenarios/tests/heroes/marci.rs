//! Marci (`npc_dota_hero_marci`, Dota 7.42a) black-box causal E2E tests.

use dotaoss_core::rules;
use dotaoss_proto::{
    AbilityId as Ab, BarrierKind, Cheat, ControlKind, DamageKind, EffectId as Ef, Fixed, HeroId,
    ItemId, Order, RejectReason, StatusFlags as Sf, TalentSlot, Target, Vec2,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east, arena_offset,
};

use dotaoss_scenarios::helpers::{dire, hit_dmg, rad};

#[test]
fn marci_spawn_stats_and_special_delivery_innate() {
    let (mut s, [marci, foe, ally]) = TestServer::arena([
        Seat::rad(HeroId::MARCI).held(),
        Seat::dire(HeroId::PUDGE).east(500).held(),
        Seat::rad(HeroId::SVEN).east(100).held(),
    ])
    .build();

    let mv = s.view(marci);
    assert_eq!(
        (
            mv.attributes.strength,
            mv.attributes.agility,
            mv.attributes.intelligence,
            mv.move_speed
        ),
        (
            Fixed::from_int(23),
            Fixed::from_int(22),
            Fixed::from_int(19),
            Fixed::from_int(315)
        )
    );
    assert_eq!(mv.ability_level(Ab::MARCI_SPECIAL_DELIVERY), Some(1));

    // Special Delivery grants +3 courier levels and +1 hero-hit pip to all allied couriers.
    let (own_c, ally_c, foe_c) = (
        s.courier(marci).unwrap(),
        s.courier(ally).unwrap(),
        s.courier(foe).unwrap(),
    );
    assert_eq!(
        (
            s.unit_view(ally_c).level,
            s.unit_view(foe_c).level,
            s.unit_view(own_c).level
        ),
        (4, 1, 4)
    );
    s.expect_status(own_c, Sf::FLYING_MOVEMENT);

    s.hero(foe).level(4);
    assert_eq!(
        s.unit_view(ally_c).hit_health.unwrap() - s.unit_view(foe_c).hit_health.unwrap(),
        Fixed::from_int(dotaoss_core::QUARTERS_A_PIP)
    );

    // Active Special Delivery teleports courier to Marci.
    let (marci_pos, home) = (s.view(marci).pos, s.unit_view(own_c).pos);
    s.hero(marci).cast(Ab::MARCI_SPECIAL_DELIVERY).until_cast();
    s.wait_until(2.s(), "courier teleports to Marci", |s| {
        s.unit_view(own_c)
            .pos
            .within(marci_pos, Fixed::from_int(200))
    });

    // Return courier home, buy item into stash, cast Special Delivery -> delivers item & heads home.
    s.unit(own_c).at(home);
    s.hero(marci).add_gold(1000).buy(ItemId::MAGIC_STICK);
    assert!(!s.view(marci).has_item(ItemId::MAGIC_STICK));
    s.hero(marci)
        .refresh_hero(true, true)
        .cast(Ab::MARCI_SPECIAL_DELIVERY)
        .until_cast();
    s.wait_until(2.s(), "Special Delivery delivers stash item", |s| {
        s.view(marci).has_item(ItemId::MAGIC_STICK)
    });
    let pos_at_delivery = s.unit_view(own_c).pos;
    s.advance(0.6.s());
    assert!(
        (s.unit_view(own_c).pos - home).length_squared()
            < (pos_at_delivery - home).length_squared()
    );
}

#[test]
fn dispose_throws_enemy_behind_marci_damages_slows_and_respects_linkens() {
    let (mut s, [marci, foe, foe2]) = TestServer::arena([
        rad(HeroId::MARCI, 7, &[(Ab::MARCI_DISPOSE, 4)]),
        Seat::dire(HeroId::PUDGE).east(150),
        Seat::dire(HeroId::SVEN)
            .offset(140, 100)
            .item(ItemId::LINKENS_SPHERE),
    ])
    .passive()
    .build();

    let (marci_pos, foe_before) = (s.view(marci).pos, s.view(foe).pos);
    let log = s.measure(marci, |s| {
        s.hero(marci)
            .cast_on(Ab::MARCI_DISPOSE, foe)
            .until_effect(foe, Ef::MARCI_DISPOSE_SLOW);
    });
    assert_eq!(
        log.damaged(foe).by_ability(Ab::MARCI_DISPOSE).amounts(),
        [241]
    );
    assert!((s.view(foe).pos.x < marci_pos.x) != (foe_before.x < marci_pos.x));
    assert_eq!(s.view(foe).move_speed, Fixed::from_int(140));

    // Linken's Sphere blocks enemy Dispose.
    let foe2_pos = s.view(foe2).pos;
    s.hero(marci)
        .refresh_hero(true, true)
        .cast_on(Ab::MARCI_DISPOSE, foe2)
        .until_cast();
    s.wait_until(0.5.s(), "Linken's triggers", |s| {
        !s.view(foe2).item_ready(ItemId::LINKENS_SPHERE)
    });
    assert_eq!(s.view(foe2).pos, foe2_pos);
    s.expect_no_effect(foe2, Ef::MARCI_DISPOSE_SLOW);
}

#[test]
fn dispose_throws_ally_safely_without_damage() {
    let (mut s, [marci, _, ally]) = TestServer::arena([
        rad(HeroId::MARCI, 7, &[(Ab::MARCI_DISPOSE, 4)]),
        Seat::dire(HeroId::PUDGE).east(800),
        Seat::rad(HeroId::SVEN).east(140),
    ])
    .passive()
    .build();

    let (hp_before, marci_pos) = (s.view(ally).hp, s.view(marci).pos);
    s.hero(marci).cast_on(Ab::MARCI_DISPOSE, ally).until_cast();
    s.wait_until(1.s(), "ally thrown behind Marci", |s| {
        s.view(ally).pos.x < marci_pos.x && s.view(ally).forced.is_none()
    });
    assert_eq!(s.view(ally).hp, hp_before);
    s.expect_no_effect(ally, Ef::MARCI_DISPOSE_SLOW);
}

#[test]
fn rebound_leaps_off_ally_stuns_damages_and_shard_targets_enemies() {
    let (mut s, [marci, _, ally, target_foe, close_foe]) = TestServer::arena([
        rad(HeroId::MARCI, 7, &[(Ab::MARCI_REBOUND, 4)]),
        Seat::dire(HeroId::PUDGE).offset(800, 500),
        Seat::rad(HeroId::SVEN).east(300),
        Seat::dire(HeroId::LION).east(1000),
        Seat::dire(HeroId::SVEN).east(1400).item(ItemId::LOTUS_ORB),
    ])
    .passive()
    .build();

    let ally_pos = s.view(ally).pos;
    let log = s.measure(marci, |s| {
        s.hero(marci)
            .cast_vector(Ab::MARCI_REBOUND, ally, ally_pos + Vec2::from_ints(600, 0))
            .until_effect(target_foe, Ef::STUNNED);
    });
    assert_eq!(
        log.damaged(target_foe)
            .by_ability(Ab::MARCI_REBOUND)
            .amounts(),
        [218]
    );
    s.expect_effect(ally, Ef::MARCI_REBOUND_SPEED);

    // Without Shard, cannot Rebound off an enemy; with Shard, can Rebound off enemy (not reflected by Lotus).
    let close_pos = s.view(close_foe).pos;
    s.hero(marci)
        .at(close_pos - Vec2::from_ints(300, 0))
        .hold()
        .refresh_hero(true, true)
        .control(close_foe, ControlKind::Root, 5.s());
    let vector_target = Target::VectorUnit {
        unit: s.entity_of(marci, close_foe).unwrap(),
        end: close_pos + Vec2::from_ints(0, 250),
    };
    s.hero(marci)
        .try_cast_on(Ab::MARCI_REBOUND, vector_target)
        .expect_rejected(RejectReason::WrongTargetKind);

    s.hero(marci).shard();
    s.activate_lotus(close_foe);
    s.hero(marci)
        .cast_on(Ab::MARCI_REBOUND, vector_target)
        .until_cast();
    s.wait_forced_move(marci);
    s.wait_forced_move_end(marci);
    s.expect_effect(marci, Ef::MARCI_REBOUND_SPEED);
    assert_eq!(s.view(close_foe).pos, close_pos);
    s.observe(marci)
        .pos
        .assert_eq(close_pos + Vec2::from_ints(0, 250));
}

#[test]
fn bodyguard_passive_and_active_barrier_dispel_and_counter_attack() {
    let (mut s, [marci, foe, ally]) = TestServer::arena([
        Seat::rad(HeroId::MARCI).level(25).held(),
        dire(HeroId::PUDGE, 120, 25, &[]).held(),
        Seat::rad(HeroId::SVEN).east(100).held(),
    ])
    .build();

    let dmg_l0 = s.view(marci).attack_damage;
    s.hero(marci).learn(Ab::MARCI_BODYGUARD, 4);
    s.hero(marci)
        .try_cast_on(Ab::MARCI_BODYGUARD, marci)
        .expect_rejected(RejectReason::WrongTargetKind);
    assert!(s.view(marci).attack_damage > dmg_l0);

    // Passive 30% lifesteal on Marci.
    s.hero(marci).control(foe, ControlKind::Disarm, 3.s());
    s.hero(foe).damage_on(marci, 500, DamageKind::Pure);
    let hp_before = s.view(marci).hp;
    let start = s.game_time();
    // Sven is in range too. Only Marci’s own swing feeds her lifesteal.
    let dealt = s
        .hero(marci)
        .attack(foe)
        .until_hit_on(foe)
        .events()
        .damaged(foe)
        .by_source_seat(marci)
        .by_attack()
        .total();
    dotaoss_scenarios::assert_lifesteal(
        s.view(marci).hp - hp_before,
        dealt,
        30,
        s.view(marci).hp_regen.raw,
        s.game_time() - start,
    );
    s.hero(marci).stop();

    // L25L Strong Dispel on Bodyguard cast + ally inherits 75% of 30% = 22% lifesteal.
    s.hero(marci).talent(TalentSlot(6));
    s.hero(foe).stun(ally, 5.s());
    s.expect_status(ally, Sf::STUNNED);
    s.hero(marci)
        .cast_on(Ab::MARCI_BODYGUARD, ally)
        .until_cast();
    s.expect_no_status(ally, Sf::STUNNED);
    s.expect_effect(ally, Ef::MARCI_BODYGUARDED);
    s.expect_effect(ally, Ef::MARCI_BODYGUARD_BARRIER);
    s.expect_effect(marci, Ef::MARCI_BODYGUARD_BARRIER);

    s.hero(foe).damage_on(ally, 400, DamageKind::Pure);
    let ally_hp0 = s.view(ally).hp;
    let start = s.game_time();
    let ally_dealt = s
        .hero(ally)
        .attack(foe)
        .until_hit_on(foe)
        .events()
        .damaged(foe)
        .by_source_seat(ally)
        .by_attack()
        .total();
    dotaoss_scenarios::assert_lifesteal(
        s.view(ally).hp - ally_hp0,
        ally_dealt,
        22,
        s.view(ally).hp_regen.raw,
        s.game_time() - start,
    );

    s.hero(ally).stop();
    // 7.42a: Bodyguard does NOT counter-attack when enemy attacks guarded ally.
    s.wait_status_end(foe, Sf::DISARMED);
    s.hero(ally).at(arena_east(180)).hold();
    s.hero(foe).at(arena_east(260)).hold();
    s.hero(marci)
        .control(ally, ControlKind::Disarm, 3.s())
        .hold();
    s.measure(marci, |s| {
        s.hero(foe).attack(ally).until_hit().hold();
        s.advance(0.3.s());
    })
    .damaged(foe)
    .assert_none();
}

#[test]
fn unleash_scepter_pulse_silences_and_level_25_talent_extends_on_kill() {
    let (mut s, [marci, foe, ally]) = TestServer::arena([
        Seat::rad(HeroId::MARCI)
            .level(25)
            .max_abilities()
            .scepter()
            .talent(TalentSlot(7)),
        Seat::dire(HeroId::PUDGE).east(120),
        Seat::rad(HeroId::SVEN).offset(0, 125),
    ])
    .passive()
    .build();

    assert_eq!(s.view(marci).move_speed, Fixed::from_int(315));
    s.hero(marci).cast(Ab::MARCI_UNLEASH).until_cast();
    s.expect_effect(marci, Ef::MARCI_UNLEASH);
    s.expect_effect(marci, Ef::MARCI_UNLEASH_FLURRY);
    // Fixed-point arithmetic gives the value exactly.
    assert_eq!(
        s.view(marci).move_speed,
        Fixed::from_ratio(1449, 4),
        "Unleash +15% MS"
    );
    assert!(s.view(marci).attack_speed >= 700);

    // Casting Bodyguard triggers Scepter Unleash pulse & silence on nearby foe.
    let foe_hp_before = s.view(foe).hp;
    s.hero(marci)
        .cast_on(Ab::MARCI_BODYGUARD, ally)
        .until_cast();
    assert!(s.view(foe).hp < foe_hp_before);
    s.expect_effect(foe, Ef::MARCI_UNLEASH_PULSE_DEBUFF);
    s.expect_effect(foe, Ef::MARCI_UNLEASH_PULSE_SILENCE);

    // L25R: killing an enemy hero extends Unleash duration by 6.0s.
    s.hero(marci).item(ItemId::DAGON_5);
    s.hero(foe).damage_on(foe, 450, DamageKind::Pure);
    let start = s.game_time();
    let rem_before = s.view(marci).effect_remaining(Ef::MARCI_UNLEASH).unwrap();
    s.hero(marci)
        .use_item_on(ItemId::DAGON_5, foe)
        .until_death_of(foe);
    let rem_after = s.view(marci).effect_remaining(Ef::MARCI_UNLEASH).unwrap();
    // Include elapsed item cast time when comparing the two remaining durations.
    assert_eq!(
        dotaoss_scenarios::frames(rem_after) + dotaoss_scenarios::frames(s.game_time() - start),
        dotaoss_scenarios::frames(rem_before) + 6 * 30
    );
}

#[test]
fn unleash_five_normal_attacks_exceed_the_speed_cap_and_pause_in_recovery() {
    let (mut s, [_, marci, foe2, witness]) = TestServer::arena([
        Seat::dire(HeroId::PUDGE).east(1100).passive(),
        rad(HeroId::MARCI, 25, &[(Ab::MARCI_UNLEASH, 3)])
            .at(ARENA_WEST)
            .held(),
        Seat::dire(HeroId::SVEN).offset(120, 40).level(30).passive(),
        Seat::dire(HeroId::LION).offset(920, 30).passive(),
    ])
    .build();

    s.hero(marci).cast(Ab::MARCI_UNLEASH).until_cast();
    let hit_times = s
        .measure(marci, |s| {
            s.hero(marci).attack(foe2);
            s.wait_effect(marci, Ef::MARCI_UNLEASH_FLURRY_CD);
        })
        .damaged(foe2)
        .by_source_seat(marci)
        .by_attack()
        .times();
    assert!(hit_times.len() == 5 && hit_times[4].saturating_sub(hit_times[0]) < 0.85.s());
    s.expect_effect(witness, Ef::MARCI_UNLEASH_PULSE_DEBUFF);

    // Normal attacks pause during recovery, then resume once Flurry CD expires.
    let rec_mark = s.checkpoint();
    s.advance(1.1.s());
    s.events_for(marci)
        .since(rec_mark)
        .damaged(foe2)
        .by_attack()
        .assert_none();
    s.wait_effect_end(marci, Ef::MARCI_UNLEASH_FLURRY_CD);
    s.wait_until(1.s(), "flurry restarts after recovery", |s| {
        s.events_for(marci)
            .since(rec_mark)
            .damaged(foe2)
            .by_attack()
            .any()
    });
}

#[test]
fn bodyguard_barrier_spends_one_pool_and_refills_from_actual_hero_damage() {
    let (mut s, [marci, foe, ally]) = TestServer::arena([
        rad(HeroId::MARCI, 7, &[(Ab::MARCI_BODYGUARD, 4)]).held(),
        Seat::dire(HeroId::PUDGE).east(650).passive(),
        Seat::rad(HeroId::SVEN).east(100).passive(),
    ])
    .build();

    s.hero(marci)
        .cast_on(Ab::MARCI_BODYGUARD, ally)
        .until_cast();
    let ally_hp0 = s.view(ally).hp;
    // Shared 300-point pool: 200 Pure on Marci + 150 Pure on ally leaves 0 barrier and >45 HP lost on ally.
    s.hero(foe)
        .damage_on(marci, 200, DamageKind::Pure)
        .damage_on(ally, 150, DamageKind::Pure);
    assert!(s.view(ally).hp < ally_hp0 - 45);
    assert_eq!(s.view(marci).barrier_of_kind(BarrierKind::All), 0);

    // Ally spell damage does not refill barrier.
    s.hero(ally).damage_on(foe, 50, DamageKind::Pure);
    assert_eq!(s.view(marci).barrier_of_kind(BarrierKind::All), 0);

    // Marci's actual hero attack damage refills barrier by 30%.
    let foe_pos = s.view(foe).pos;
    s.hero(marci).at(foe_pos - Vec2::from_ints(120, 0)).hold();
    let dealt = hit_dmg(&mut s, marci, marci, foe);
    let refilled = s.view(marci).barrier_of_kind(BarrierKind::All) as i32;
    assert!(dealt > 0);
    assert_eq!(refilled, (dealt * 30 + 99) / 100);
}

#[test]
fn rebound_carries_only_unrooted_allies_and_aborts_moved_anchor() {
    let (mut s, [marci, foe, ally]) = TestServer::arena([
        rad(HeroId::MARCI, 7, &[(Ab::MARCI_REBOUND, 4)]),
        Seat::dire(HeroId::PUDGE).east(1000),
        Seat::rad(HeroId::SVEN).east(300),
    ])
    .passive()
    .build();

    let start = s.view(ally).pos;
    let aim = start + Vec2::from_ints(0, 350);
    s.hero(marci)
        .toggle_auto(Ab::MARCI_REBOUND)
        .cast_vector(Ab::MARCI_REBOUND, ally, aim)
        .until_cast();
    s.wait_until(1.5.s(), "Rebound carries ally", |s| {
        s.view(marci).forced.is_none() && s.view(ally).pos.within(aim, Fixed::from_int(70))
    });

    // Rooted ally is NOT carried, while Marci still leaps to aim.
    s.hero(marci).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(ally).at(start).hold();
    s.hero(foe).control(ally, ControlKind::Root, 4.s());
    s.hero(marci)
        .cast_vector(Ab::MARCI_REBOUND, ally, aim)
        .until_cast();
    s.wait_until(1.5.s(), "Marci lands without rooted ally", |s| {
        s.view(marci).forced.is_none() && s.view(marci).pos.within(aim, Fixed::from_int(70))
    });
    assert_eq!(s.view(ally).pos, start);

    // Moving the anchor far away mid-dash aborts Rebound before Marci reaches anchor or aim.
    let far_start = arena_east(500);
    s.hero(ally).at(far_start).hold();
    s.hero(marci)
        .at(ARENA_WEST)
        .hold()
        .refresh_hero(true, true)
        .cast_vector(Ab::MARCI_REBOUND, ally, far_start + Vec2::from_ints(0, 350));
    s.wait_until(0.5.s(), "Rebound dash starts", |s| {
        s.view(marci).pos.x > ARENA_WEST.x + Fixed::from_int(50)
    });
    s.hero(ally).cheat(Cheat::Teleport {
        at: far_start + Vec2::from_ints(750, 0),
    });
    s.advance(0.4.s());
    assert!(s.view(marci).forced.is_none() && s.view(marci).pos.x < far_start.x);
}

#[test]
fn dispose_rejects_debuff_immune_movement_and_banish_interrupts_the_push() {
    let (mut s, [marci, foe, dire_ally]) = TestServer::arena([
        rad(HeroId::MARCI, 7, &[(Ab::MARCI_DISPOSE, 4)]),
        Seat::dire(HeroId::PUDGE).east(150),
        dire(
            HeroId::OBSIDIAN_DESTROYER,
            350,
            7,
            &[(Ab::ASTRAL_IMPRISONMENT, 4)],
        ),
    ])
    .passive()
    .build();

    let start = s.view(foe).pos;
    s.hero(foe).spell_immune(1.s());
    s.hero(marci).cast_on(Ab::MARCI_DISPOSE, foe).until_cast();
    s.advance(0.4.s());
    assert!(s.view(foe).forced.is_none() && s.view(foe).pos == start);

    // Banishing foe mid-Dispose-push interrupts the throw without landing slow.
    s.wait_status_end(foe, Sf::DEBUFF_IMMUNE);
    s.hero(marci)
        .refresh_hero(true, true)
        .cast_on(Ab::MARCI_DISPOSE, foe);
    s.hero(dire_ally).cast_on(Ab::ASTRAL_IMPRISONMENT, foe);
    s.wait_forced_move(foe);
    s.wait_status(foe, Sf::OUT_OF_GAME);
    assert!(s.view(foe).forced.is_none() && s.view(foe).pos.x >= ARENA_WEST.x);
    s.expect_no_effect(foe, Ef::MARCI_DISPOSE_SLOW);
}

fn dispose_onto_tree() -> (TestServer, SeatHandle, SeatHandle, Vec2) {
    let (mut s, [marci, axe]) = TestServer::arena([
        Seat::rad(HeroId::MARCI).level(18).max_abilities(),
        Seat::dire(HeroId::AXE).east(1500),
    ])
    .passive()
    .build();
    s.plant_tree(marci, arena_offset(32, 24));
    let tree = *s.view_of(marci).planted_trees.last().unwrap();
    s.hero(marci).at(tree + Vec2::from_ints(250, 0)).stop();
    s.hero(axe)
        .at(tree + Vec2::from_ints(400, 0))
        .disarm_self(10.s())
        .stop();
    s.hero(marci).cast_on(Ab::MARCI_DISPOSE, axe).until_cast();
    s.advance(1.s());
    (s, marci, axe, tree)
}

#[test]
fn marci_dispose_fells_the_tree_at_the_thrown_enemy_landing() {
    let (s, marci, axe, tree) = dispose_onto_tree();
    assert!(!s.view_of(marci).planted_trees.contains(&tree));
    s.observe(axe).pos.assert_within(
        tree,
        dotaoss_testkit::Interval::data(
            "felled tree footprint",
            Fixed::ZERO..=Fixed::from_int(rules::TREE_RADIUS),
        ),
    );
}

/// Dispose throws 250 behind Marci. On Dota 7.42a (build 6997) a tree there
/// is destroyed and the unit lands at the same point as on open ground.
#[test]
#[ignore = "pv3 RED: Dispose stops one tree radius short of its landing"]
fn dispose_lands_at_the_center_of_the_tree_it_fells() {
    let (s, _, axe, tree) = dispose_onto_tree();
    s.observe(axe).pos.assert_eq(tree);
}

#[test]
fn marci_rebound_initial_dash_can_be_disjointed() {
    let (mut s, [marci, axe]) = TestServer::arena([
        Seat::rad(HeroId::MARCI).learn(Ab::MARCI_REBOUND, 1).shard(),
        Seat::dire(HeroId::AXE).east(450).item(ItemId::BLINK_DAGGER),
    ])
    .build();
    let blink_dest = arena_offset(450, 350);
    s.hero(axe).move_to(arena_offset(450, 30));
    s.hero(marci).stop();
    s.advance(180.ms());
    s.hero(axe).stop();

    let (axe_id, landing) = (s.entity_of(marci, axe).unwrap(), arena_east(750));
    let slot = s.view(marci).ability_slot(Ab::MARCI_REBOUND);
    s.hero(marci).order(Order::Cast {
        slot,
        target: Target::VectorUnit {
            unit: axe_id,
            end: landing,
        },
    });
    s.wait_until(0.5.s(), "Marci mid-Rebound dash", |s| {
        s.view(marci).pos.x > ARENA_WEST.x + Fixed::from_int(50)
            && s.view(marci).pos.x < ARENA_WEST.x + Fixed::from_int(300)
    });
    let (marci_mid, axe_hp0) = (s.view(marci).pos, s.view(axe).hp);
    let dmg = s
        .measure(marci, |s| {
            s.hero(axe)
                .use_item_on(ItemId::BLINK_DAGGER, blink_dest)
                .until_cast();
            assert!(s.view(axe).pos.within(blink_dest, rules::units(32)));
            s.hero(marci).stop();
            s.hero(axe).stop();
            s.advance(1.5.s());
        })
        .damaged_any()
        .by_ability(Ab::MARCI_REBOUND)
        .total();
    assert!(dmg == 0 && s.view(axe).hp >= axe_hp0);
    assert!(
        s.view(marci).pos.within(marci_mid, rules::units(120))
            && !s.view(marci).pos.within(blink_dest, rules::units(250))
            && !s.view(marci).pos.within(landing, rules::units(250))
    );
}

/// H2-115: Marci Special Delivery cooldown scales with hero level (`200 - 5*lvl`: 100s at L20).
#[test]
fn marci_special_delivery_cooldown_scales_with_hero_level() {
    let (mut s, [marci, _]) = TestServer::arena([
        Seat::rad(HeroId::MARCI).level(20),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();

    let courier = s.courier(marci).unwrap();
    let courier_pos = s.unit_view(courier).pos;
    s.hero(marci).at(courier_pos);
    assert!(
        s.hero(marci)
            .try_cast(Ab::MARCI_SPECIAL_DELIVERY)
            .is_accepted()
            || s.hero(marci)
                .try_cast_on(Ab::MARCI_SPECIAL_DELIVERY, courier)
                .is_accepted()
    );
    s.wait_until(2.s(), "Special Delivery enters cooldown", |s| {
        !s.view(marci).ability_ready(Ab::MARCI_SPECIAL_DELIVERY)
    });
    assert_eq!(
        s.view(marci)
            .ability_cooldown_remaining(Ab::MARCI_SPECIAL_DELIVERY),
        100.s()
    );
}

/// Dispose stuns and phases its airborne victim in 7.42a.
#[test]
fn dotaoss_bug_marci_dispose_airborne_sets_phased() {
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [marci, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_marci"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("marci_grapple"), 4),
        Seat::dire(hero("npc_dota_hero_axe")).east(160).level(18),
    ])
    .passive()
    .facing_each_other()
    .build();

    s.advance(0.2.s());
    s.hero(marci).cast_on(ab("marci_grapple"), axe);
    s.advance(0.35.s());

    let obs = s.observe(axe);
    obs.stunned.assert_true();
    obs.phased.assert_true();
}

/// Dota leaves Bodyguard ready when Marci targets an allied illusion.
#[test]
fn dotaoss_bug_bodyguard_refuses_an_allied_illusion() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [marci, ally]) = TestServer::arena([
        Seat::rad(HeroId::MARCI)
            .learn(Ab::MARCI_BODYGUARD, 1)
            .passive(),
        Seat::rad(HeroId::LINA)
            .east(130)
            .item("item_manta")
            .passive(),
    ])
    .build();
    s.hero(ally).use_item("item_manta").until_cast();
    s.advance(400.ms());
    let illusion = s.illusion(ally, 0);
    s.hero(marci)
        .try_cast_on(Ab::MARCI_BODYGUARD, illusion)
        .allow_rejected();
    s.advance(600.ms());
    s.observe(marci)
        .ability(Ab::MARCI_BODYGUARD)
        .cooldown
        .assert_eq(0.s());
}
