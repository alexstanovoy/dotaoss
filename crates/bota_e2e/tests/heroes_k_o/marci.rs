//! Marci (`npc_dota_hero_marci`) Dota 7.42a end-to-end tests.

use bota_proto::{
    AbilityId, BarrierKind, Cheat, ControlKind, DamageKind, EffectId, EventKind, Fixed, HeroId,
    Inflictor, ItemId, RejectReason, StatusFlags, TalentSlot, Target, Vec2,
};
use bota_testkit::{
    ARENA_WEST, SeatSpec, TestServer, assert_duration_approx, assert_fixed_near, ms, secs,
};

#[test]
fn marci_spawn_stats_and_special_delivery_innate() {
    let (mut s, [marci, foe, ally]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MARCI).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(500, 0)),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(100, 0)),
        ])
        .build();
    s.hold_all(&[marci, foe, ally]);

    let mv = s.view(marci);
    assert_eq!(mv.attributes.strength, Fixed::from_int(23));
    assert_eq!(mv.attributes.agility, Fixed::from_int(22));
    assert_eq!(mv.attributes.intelligence, Fixed::from_int(19));
    assert_eq!(mv.move_speed, Fixed::from_int(315));
    assert_eq!(mv.ability_level(AbilityId::MARCI_SPECIAL_DELIVERY), Some(1));

    // Special Delivery grants +3 courier levels and +1 hero-hit pip to all allied couriers.
    let own_c = s.courier(marci).expect("marci courier");
    let ally_c = s.courier(ally).expect("allied courier");
    let foe_c = s.courier(foe).expect("enemy courier");
    assert_eq!(s.unit_view(ally_c).level, 4);
    assert_eq!(s.unit_view(foe_c).level, 1);
    assert_eq!(s.unit_view(own_c).level, 4);
    assert!(
        s.unit_view(own_c).has_status(StatusFlags::FLYING_MOVEMENT),
        "L4 courier starts flying"
    );

    s.hero(foe).level(4);
    let ally_hp = s.unit_view(ally_c).hit_health.expect("courier hit_health");
    let foe_hp = s.unit_view(foe_c).hit_health.expect("courier hit_health");
    assert_eq!(
        ally_hp - foe_hp,
        Fixed::from_int(bota_core::QUARTERS_A_PIP),
        "Special Delivery grants allied couriers +1 hero-hit pip"
    );

    // Active Special Delivery teleports courier to Marci.
    let marci_pos = s.view(marci).pos;
    let home = s.unit_view(own_c).pos;
    s.hero(marci)
        .cast(AbilityId::MARCI_SPECIAL_DELIVERY)
        .until_cast();
    s.wait_until(secs(2.0), "courier teleports to Marci", |s| {
        s.unit_view(own_c)
            .pos
            .within(marci_pos, Fixed::from_int(200))
    });

    // Return courier home, buy item into stash (away from shop), cast Special Delivery -> delivers item.
    s.unit(own_c).at(home);
    s.hero(marci).add_gold(1000).buy(ItemId::MAGIC_STICK);
    assert!(!s.view(marci).has_item(ItemId::MAGIC_STICK));
    s.hero(marci).refresh_hero(true, true);
    s.hero(marci)
        .cast(AbilityId::MARCI_SPECIAL_DELIVERY)
        .until_cast();
    s.wait_until(secs(2.0), "Special Delivery delivers stash item", |s| {
        s.view(marci).has_item(ItemId::MAGIC_STICK)
    });
    // Courier heads back toward home after delivery.
    let pos_at_delivery = s.unit_view(own_c).pos;
    s.advance(secs(0.6));
    assert!(
        (s.unit_view(own_c).pos - home).length_squared()
            < (pos_at_delivery - home).length_squared(),
        "courier should head home after Special Delivery"
    );
}

#[test]
fn dispose_throws_enemy_behind_marci_damages_slows_and_respects_linkens() {
    let (mut s, [marci, foe, foe2]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MARCI)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::MARCI_DISPOSE, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(150, 0)),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(140, 100))
                .item(ItemId::LINKENS_SPHERE),
        ])
        .build();
    s.hold_and_disarm_all(&[marci, foe, foe2], secs(30.0));

    let marci_pos = s.view(marci).pos;
    let foe_before = s.view(foe).pos;
    let mark = s.checkpoint();
    s.hero(marci)
        .cast_on(AbilityId::MARCI_DISPOSE, foe)
        .until_cast();
    s.wait_for_effect(foe, EffectId::MARCI_DISPOSE_SLOW, secs(1.5));

    let foe_after = s.view(foe).pos;
    assert!(
        (foe_after.x < marci_pos.x) != (foe_before.x < marci_pos.x),
        "foe should be thrown behind Marci"
    );
    assert_eq!(
        s.events_for(marci)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::MARCI_DISPOSE))
            .amounts(),
        vec![241]
    );
    assert_eq!(s.view(foe).move_speed, Fixed::from_int(140));

    // Linken's Sphere blocks enemy Dispose.
    let foe2_pos = s.view(foe2).pos;
    s.hero(marci).refresh_hero(true, true);
    s.hero(marci)
        .cast_on(AbilityId::MARCI_DISPOSE, foe2)
        .until_cast();
    s.wait_until(secs(0.5), "Linken's triggers", |s| {
        !s.view(foe2).item_ready(ItemId::LINKENS_SPHERE)
    });
    assert_eq!(
        s.view(foe2).pos,
        foe2_pos,
        "Linken's must block Dispose throw"
    );
    assert!(!s.view(foe2).has_effect(EffectId::MARCI_DISPOSE_SLOW));
}

#[test]
fn dispose_throws_ally_safely_without_damage() {
    let (mut s, [marci, foe, ally]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MARCI)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::MARCI_DISPOSE, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(800, 0)),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(140, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[marci, foe, ally], secs(20.0));

    let hp_before = s.view(ally).hp;
    let marci_pos = s.view(marci).pos;
    s.hero(marci)
        .cast_on(AbilityId::MARCI_DISPOSE, ally)
        .until_cast();
    s.wait_until(secs(1.0), "ally thrown behind Marci", |s| {
        s.view(ally).pos.x < marci_pos.x && s.view(ally).forced.is_none()
    });
    assert_eq!(s.view(ally).hp, hp_before);
    assert!(!s.view(ally).has_effect(EffectId::MARCI_DISPOSE_SLOW));
}

#[test]
fn rebound_leaps_off_ally_stuns_damages_and_shard_targets_enemies() {
    let (mut s, [marci, foe, ally, target_foe, close_foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MARCI)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::MARCI_REBOUND, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(800, 500)),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(300, 0)),
            SeatSpec::dire(HeroId::LION).at(ARENA_WEST + Vec2::from_ints(1000, 0)),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(1400, 0))
                .item(ItemId::LOTUS_ORB),
        ])
        .build();
    s.hold_and_disarm_all(&[marci, foe, ally, target_foe, close_foe], secs(30.0));

    let ally_pos = s.view(ally).pos;
    let mark = s.checkpoint();
    s.hero(marci)
        .cast_vector(
            AbilityId::MARCI_REBOUND,
            ally,
            ally_pos + Vec2::from_ints(600, 0),
        )
        .until_cast();
    s.wait_for_effect(target_foe, EffectId::STUNNED, secs(1.5));

    assert!(s.view(ally).has_effect(EffectId::MARCI_REBOUND_SPEED));
    assert_eq!(
        s.events_for(marci)
            .since(mark)
            .damaged(target_foe)
            .by(Inflictor::Ability(AbilityId::MARCI_REBOUND))
            .amounts(),
        vec![218]
    );

    // Without Shard, cannot Rebound off an enemy; with Shard, can Rebound off enemy (not reflected by Lotus).
    let close_pos = s.view(close_foe).pos;
    s.hero(marci)
        .at(close_pos - Vec2::from_ints(300, 0))
        .hold()
        .refresh_hero(true, true);
    s.hero(marci)
        .control(close_foe, ControlKind::Root, secs(5.0));
    let close_id = s.entity_of(marci, close_foe).unwrap();
    let vector_target = Target::VectorUnit {
        unit: close_id,
        end: close_pos + Vec2::from_ints(0, 250),
    };
    s.hero(marci)
        .try_cast_on(AbilityId::MARCI_REBOUND, vector_target)
        .expect_rejected(RejectReason::WrongTargetKind);

    s.hero(marci).shard();
    s.hero(close_foe)
        .use_item_on(ItemId::LOTUS_ORB, close_foe)
        .until_completed();
    s.hero(marci)
        .cast_on(AbilityId::MARCI_REBOUND, vector_target)
        .until_cast();
    s.wait_until(secs(0.5), "Rebound leap starts", |s| {
        s.view(marci).forced.is_some()
    });
    s.wait_until(secs(1.5), "Rebound leap finishes", |s| {
        s.view(marci).forced.is_none()
    });
    assert!(s.view(marci).has_effect(EffectId::MARCI_REBOUND_SPEED));
    assert_eq!(
        s.view(close_foe).pos,
        close_pos,
        "Rebound cannot be reflected by Lotus Orb"
    );
    assert!(
        s.view(marci)
            .pos
            .within(close_pos + Vec2::from_ints(0, 250), Fixed::from_int(40))
    );
}

#[test]
fn bodyguard_passive_and_active_barrier_dispel_and_counter_attack() {
    let (mut s, [marci, foe, ally]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MARCI).at(ARENA_WEST).level(25),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .level(25),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(100, 0)),
        ])
        .build();
    s.hold_all(&[marci, foe, ally]);

    let dmg_l0 = s.view(marci).attack_damage;
    s.hero(marci).learn(AbilityId::MARCI_BODYGUARD, 4);
    s.hero(marci)
        .try_cast_on(AbilityId::MARCI_BODYGUARD, marci)
        .expect_rejected(RejectReason::WrongTargetKind);
    assert!(s.view(marci).attack_damage > dmg_l0);

    // Passive 30% lifesteal on Marci (disarm foe briefly so foe doesn't hit Marci during measurement).
    s.hero(marci).control(foe, ControlKind::Disarm, secs(3.0));
    s.hero(foe).damage_on(marci, 500, DamageKind::Pure);
    let hp_before = s.view(marci).hp;
    let mark = s.checkpoint();
    s.hero(marci).attack(foe).until_hit();
    s.hero(marci).hold();
    let dealt = s.events_for(marci).since(mark).damaged(foe).total();
    let healed = s.view(marci).hp - hp_before;
    assert!(
        (healed - dealt * 30 / 100).abs() <= 6,
        "Marci L4 Bodyguard passive lifesteal ~30% (healed={healed}, dealt={dealt})"
    );

    // L25L Strong Dispel on Bodyguard cast + ally inherits 75% of 30% = 22% lifesteal.
    s.hero(marci).talent(TalentSlot(6));
    s.hero(foe).stun(ally, secs(5.0));
    assert!(s.view(ally).is_stunned());

    s.hero(marci)
        .cast_on(AbilityId::MARCI_BODYGUARD, ally)
        .until_cast();
    assert!(!s.view(ally).is_stunned(), "L25L strong dispel clears stun");
    assert!(s.view(ally).has_effect(EffectId::MARCI_BODYGUARDED));
    assert!(s.view(ally).has_effect(EffectId::MARCI_BODYGUARD_BARRIER));
    assert!(s.view(marci).has_effect(EffectId::MARCI_BODYGUARD_BARRIER));

    // Verify ally inherited ~22% lifesteal.
    s.hero(foe).damage_on(ally, 400, DamageKind::Pure);
    let ally_hp_before = s.view(ally).hp;
    let mark = s.checkpoint();
    s.hero(ally).attack(foe).until_hit();
    s.hero(ally).hold();
    let ally_dealt = s.events_for(ally).since(mark).damaged(foe).total();
    let ally_healed = s.view(ally).hp - ally_hp_before;
    assert!(
        (ally_healed - ally_dealt * 22 / 100).abs() <= 5,
        "Guarded ally inherits 22% lifesteal (healed={ally_healed}, dealt={ally_dealt})"
    );

    // 7.42a: Bodyguard does NOT counter-attack when enemy attacks guarded ally.
    // Place foe 260u east of Marci (outside melee auto-attack range, well within 650u Bodyguard range).
    s.wait_for_status_end(foe, StatusFlags::DISARMED, secs(4.0));
    s.hero(ally).at(ARENA_WEST + Vec2::from_ints(180, 0)).hold();
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(260, 0)).hold();
    s.hero(marci).control(ally, ControlKind::Disarm, secs(3.0));
    s.hero(marci).hold();
    let mark = s.checkpoint();
    s.hero(foe).attack(ally).until_hit();
    s.hero(foe).hold();
    s.advance(secs(0.3));
    assert!(
        s.events_for(marci)
            .since(mark)
            .damaged(foe)
            .amounts()
            .is_empty(),
        "7.42a: Marci Bodyguard must NOT counter-attack"
    );
}

#[test]
fn unleash_scepter_pulse_silences_and_level_25_talent_extends_on_kill() {
    let (mut s, [marci, foe, ally]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MARCI)
                .at(ARENA_WEST)
                .level(25)
                .max_abilities()
                .scepter()
                .talent(TalentSlot(7)), // L25R: +6s Unleash extend on kill
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(120, 0)),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(0, 125)),
        ])
        .build();
    s.hold_and_disarm_all(&[marci, foe, ally], secs(30.0));

    assert_eq!(s.view(marci).move_speed, Fixed::from_int(315));
    s.hero(marci).cast(AbilityId::MARCI_UNLEASH).until_cast();
    assert!(s.view(marci).has_effect(EffectId::MARCI_UNLEASH));
    assert!(s.view(marci).has_effect(EffectId::MARCI_UNLEASH_FLURRY));
    assert_fixed_near(
        s.view(marci).move_speed,
        Fixed::from_ratio(1449, 4),
        Fixed::from_ratio(1, 100),
        "Unleash +15% MS on 315",
    );
    assert!(s.view(marci).attack_speed >= 700);

    // Casting Bodyguard triggers Scepter Unleash pulse & silence on nearby foe.
    let foe_hp_before = s.view(foe).hp;
    s.hero(marci)
        .cast_on(AbilityId::MARCI_BODYGUARD, ally)
        .until_cast();
    assert!(s.view(foe).hp < foe_hp_before);
    assert!(s.view(foe).has_effect(EffectId::MARCI_UNLEASH_PULSE_DEBUFF));
    assert!(
        s.view(foe)
            .has_effect(EffectId::MARCI_UNLEASH_PULSE_SILENCE)
    );

    // L25R: killing an enemy hero extends Unleash duration by 6.0s.
    s.hero(marci).item("item_dagon_5");
    s.hero(foe).damage_on(foe, 450, DamageKind::Pure);
    let rem_before = s
        .view(marci)
        .effect_remaining(EffectId::MARCI_UNLEASH)
        .expect("Unleash remaining");
    s.hero(marci)
        .use_item_on("item_dagon_5", foe)
        .until_completed();
    s.wait_for_death(foe, secs(1.0));
    let rem_after = s
        .view(marci)
        .effect_remaining(EffectId::MARCI_UNLEASH)
        .expect("Unleash remaining after kill");
    assert_duration_approx(
        rem_after.saturating_sub(rem_before),
        secs(6.0),
        ms(150),
        "L25R extends Unleash by 6.0s on kill",
    );
}

#[test]
fn unleash_five_normal_attacks_exceed_the_speed_cap_and_pause_in_recovery() {
    let (mut s, [marci, foe, foe2, witness]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MARCI)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::MARCI_UNLEASH, 3),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(1100, 0)),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(120, 40))
                .level(30),
            SeatSpec::dire(HeroId::LION).at(ARENA_WEST + Vec2::from_ints(920, 30)),
        ])
        .build();
    s.hold_and_disarm_all(&[foe, foe2, witness], secs(30.0));
    s.hold_all(&[marci]);

    s.hero(marci).cast(AbilityId::MARCI_UNLEASH).until_cast();
    let mark = s.checkpoint();
    s.hero(marci).attack(foe2);
    s.wait_for_effect(marci, EffectId::MARCI_UNLEASH_FLURRY_CD, secs(2.0));

    let marci_id = s.view(marci).id;
    let foe2_id = s.entity_of(marci, foe2).unwrap();
    let hit_times: Vec<_> = s
        .events_for(marci)
        .since(mark)
        .raw()
        .iter()
        .filter(|e| {
            matches!(
                e.kind,
                EventKind::Damaged {
                    source: Some(src),
                    target,
                    inflictor: None,
                    ..
                } if src == marci_id && target == foe2_id
            )
        })
        .map(|e| e.time)
        .collect();
    assert_eq!(
        hit_times.len(),
        5,
        "5 flurry attacks before recovery: {hit_times:?}"
    );
    assert!(
        hit_times[4].saturating_sub(hit_times[0]) < secs(0.85),
        "flurry cadence must exceed normal AS cap: {hit_times:?}"
    );
    assert!(
        s.view(witness)
            .has_effect(EffectId::MARCI_UNLEASH_PULSE_DEBUFF)
    );

    // Normal attacks pause during recovery, then resume once Flurry CD expires.
    let rec_mark = s.checkpoint();
    s.advance(secs(1.1));
    assert!(
        s.events_for(marci)
            .since(rec_mark)
            .damaged(foe2)
            .by_attack()
            .amounts()
            .is_empty(),
        "normal attacks must pause during Unleash recovery"
    );
    s.wait_for_effect_end(marci, EffectId::MARCI_UNLEASH_FLURRY_CD, secs(1.5));
    s.wait_until(secs(1.0), "flurry restarts after recovery", |s| {
        s.events_for(marci)
            .since(rec_mark)
            .damaged(foe2)
            .by_attack()
            .any()
    });
}

#[test]
fn bodyguard_barrier_spends_one_pool_and_refills_from_actual_hero_damage() {
    let (mut s, [marci, foe, ally]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MARCI)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::MARCI_BODYGUARD, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(650, 0)),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(100, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[foe, ally], secs(30.0));
    s.hold_all(&[marci]);

    s.hero(marci)
        .cast_on(AbilityId::MARCI_BODYGUARD, ally)
        .until_cast();
    let ally_hp0 = s.view(ally).hp;
    // Shared 300-point pool: 200 Pure on Marci + 150 Pure on ally leaves 0 barrier and >45 HP lost on ally.
    s.hero(foe).damage_on(marci, 200, DamageKind::Pure);
    s.hero(foe).damage_on(ally, 150, DamageKind::Pure);
    assert!(s.view(ally).hp < ally_hp0 - 45);
    assert_eq!(s.view(marci).barrier_of_kind(BarrierKind::All), 0);

    // Ally spell damage does not refill barrier.
    s.hero(ally).damage_on(foe, 50, DamageKind::Pure);
    assert_eq!(s.view(marci).barrier_of_kind(BarrierKind::All), 0);

    // Marci's actual hero attack damage refills barrier by 30%.
    let foe_pos = s.view(foe).pos;
    s.hero(marci).at(foe_pos - Vec2::from_ints(120, 0)).hold();
    let mark = s.checkpoint();
    s.hero(marci).attack(foe).until_hit();
    s.hero(marci).hold();
    let dealt = s.events_for(marci).since(mark).damaged(foe).total();
    assert!(dealt > 0);
    let refilled = s.view(marci).barrier_of_kind(BarrierKind::All) as i32;
    let expected = (dealt * 30 + 99) / 100;
    assert!(
        (refilled - expected).abs() <= 2,
        "Bodyguard barrier refills 30% of Marci damage (refilled={refilled}, expected~={expected}, dealt={dealt})"
    );
}

#[test]
fn rebound_carries_only_unrooted_allies_and_aborts_moved_anchor() {
    let (mut s, [marci, foe, ally]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MARCI)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::MARCI_REBOUND, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(1000, 0)),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(300, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[marci, foe, ally], secs(30.0));

    let start = s.view(ally).pos;
    let aim = start + Vec2::from_ints(0, 350);
    s.hero(marci).toggle_auto(AbilityId::MARCI_REBOUND);
    s.hero(marci)
        .cast_vector(AbilityId::MARCI_REBOUND, ally, aim)
        .until_cast();
    s.wait_until(secs(1.5), "Rebound carries ally", |s| {
        s.view(marci).forced.is_none() && s.view(ally).pos.within(aim, Fixed::from_int(70))
    });

    // Rooted ally is NOT carried, while Marci still leaps to aim.
    s.hero(marci).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(ally).at(start).hold();
    s.hero(foe).control(ally, ControlKind::Root, secs(4.0));
    s.hero(marci)
        .cast_vector(AbilityId::MARCI_REBOUND, ally, aim)
        .until_cast();
    s.wait_until(secs(1.5), "Marci lands without rooted ally", |s| {
        s.view(marci).forced.is_none() && s.view(marci).pos.within(aim, Fixed::from_int(70))
    });
    assert_eq!(s.view(ally).pos, start, "rooted ally must stay put");

    // Moving the anchor far away mid-dash aborts Rebound before Marci reaches anchor or aim.
    let far_start = ARENA_WEST + Vec2::from_ints(500, 0);
    s.hero(ally).at(far_start).hold();
    s.hero(marci).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(marci).cast_vector(
        AbilityId::MARCI_REBOUND,
        ally,
        far_start + Vec2::from_ints(0, 350),
    );
    s.wait_until(secs(0.5), "Rebound dash starts", |s| {
        s.view(marci).pos.x > ARENA_WEST.x + Fixed::from_int(50)
    });
    s.hero(ally).cheat(Cheat::Teleport {
        at: far_start + Vec2::from_ints(750, 0),
    });
    s.advance(secs(0.4));
    assert!(
        s.view(marci).forced.is_none(),
        "Rebound must abort cleanly without entering the leap arc"
    );
    assert!(
        s.view(marci).pos.x < far_start.x,
        "Marci must abort before reaching moved anchor (pos={:?}, start={far_start:?})",
        s.view(marci).pos
    );
}

#[test]
fn dispose_rejects_debuff_immune_movement_and_banish_interrupts_the_push() {
    let (mut s, [marci, foe, dire_ally]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MARCI)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::MARCI_DISPOSE, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(150, 0)),
            SeatSpec::dire(HeroId::OBSIDIAN_DESTROYER)
                .at(ARENA_WEST + Vec2::from_ints(350, 0))
                .level(7)
                .learn(AbilityId::ASTRAL_IMPRISONMENT, 4),
        ])
        .build();
    s.hold_and_disarm_all(&[marci, foe, dire_ally], secs(30.0));

    // Debuff-immune foe is not displaced by Dispose.
    let start = s.view(foe).pos;
    s.hero(foe).spell_immune(secs(1.0));
    s.hero(marci)
        .cast_on(AbilityId::MARCI_DISPOSE, foe)
        .until_cast();
    s.advance(secs(0.4));
    assert!(s.view(foe).forced.is_none());
    assert_eq!(s.view(foe).pos, start);

    // Banishing foe mid-Dispose-push interrupts the throw without landing slow.
    s.wait_for_status_end(foe, StatusFlags::DEBUFF_IMMUNE, secs(1.5));
    s.hero(marci).refresh_hero(true, true);
    // Start Dispose (0.2s cast point + ~0.2s throw) and Astral Imprisonment (0.25s cast point)
    // together so Astral banishes foe mid-throw.
    s.hero(marci).cast_on(AbilityId::MARCI_DISPOSE, foe);
    s.hero(dire_ally)
        .cast_on(AbilityId::ASTRAL_IMPRISONMENT, foe);
    s.wait_until(secs(0.5), "Dispose throw begins", |s| {
        s.view(foe).forced.is_some()
    });
    s.wait_for_status(foe, StatusFlags::OUT_OF_GAME, secs(0.5));
    assert!(
        s.view(foe).forced.is_none(),
        "banish must interrupt active Dispose push"
    );
    assert!(
        s.view(foe).pos.x >= ARENA_WEST.x,
        "banished foe must not complete landing behind Marci"
    );
    assert!(!s.view(foe).has_effect(EffectId::MARCI_DISPOSE_SLOW));
}

#[test]
fn marci_dispose_fells_the_tree_at_the_thrown_enemy_landing() {
    use bota_proto::AbilityId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let landing = Vec2::from_ints(8032, 5024);
    let (mut s, [marci, axe]) = TestServer::arena_duel_at(HeroId::MARCI, HeroId::AXE, 1500);
    s.hero(marci).level(18).max_abilities();
    s.plant_tree(marci, landing);
    let tree = *s.view_of(marci).planted_trees.last().expect("planted tree");
    s.hero(marci).at(tree + Vec2::from_ints(250, 0)).stop();
    s.hero(axe)
        .at(tree + Vec2::from_ints(400, 0))
        .disarm_self(secs(10.0))
        .stop();
    s.hero(marci)
        .cast_on(AbilityId::MARCI_DISPOSE, axe)
        .until_cast();
    s.advance(secs(1.0));
    assert!(s.view(axe).pos.within(tree, Fixed::from_int(128)));
    assert!(!s.view_of(marci).planted_trees.contains(&tree));
}

#[test]
fn marci_rebound_initial_dash_can_be_disjointed() {
    use bota_core::rules;
    use bota_proto::AbilityId as Ab;
    use bota_proto::EventKind;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Order;
    use bota_proto::Target;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    let (mut s, [marci, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::MARCI)
                .at(ARENA)
                .learn(Ab::MARCI_REBOUND, 1)
                .shard(),
            SeatSpec::dire(HeroId::AXE)
                .at(arena_east(450))
                .item("item_blink"),
        ])
        .build();
    let blink_dest = ARENA + Vec2::from_ints(450, 350);
    s.hero(axe).move_to(ARENA + Vec2::from_ints(450, 30));
    s.hero(marci).stop();
    s.advance(ms(180));
    s.hero(axe).stop();

    let axe_id = s.entity_of(marci, axe).expect("Axe visible");
    let landing = arena_east(750);
    let slot = s.view(marci).ability_slot(Ab::MARCI_REBOUND);
    s.hero(marci).order(Order::Cast {
        slot,
        target: Target::VectorUnit {
            unit: axe_id,
            end: landing,
        },
    });
    s.wait_until(secs(0.5), "Marci mid-Rebound dash", |s| {
        s.view(marci).pos.x > ARENA.x + Fixed::from_int(50)
            && s.view(marci).pos.x < ARENA.x + Fixed::from_int(300)
    });
    let marci_mid = s.view(marci).pos;
    let axe_hp0 = s.view(axe).hp;
    let m0 = s.checkpoint();
    s.hero(axe)
        .use_item_on("item_blink", blink_dest)
        .until_cast();
    assert!(s.view(axe).pos.within(blink_dest, rules::units(32)));
    s.hero(marci).stop();
    s.hero(axe).stop();
    s.advance(secs(1.5));

    let rebound_dmg = s
        .events_for(marci)
        .since(m0)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Damaged {
                inflictor: Some(Inflictor::Ability(Ab::MARCI_REBOUND)),
                amount,
                ..
            } => Some(amount),
            _ => None,
        })
        .sum::<i32>();
    assert_eq!(
        rebound_dmg, 0,
        "Blinking disjoints Marci's Rebound initial dash"
    );
    assert!(s.view(axe).hp >= axe_hp0);
    assert!(
        s.view(marci).pos.within(marci_mid, rules::units(120))
            && !s.view(marci).pos.within(blink_dest, rules::units(250))
            && !s.view(marci).pos.within(landing, rules::units(250)),
        "Disjointed Rebound aborts mid-dash"
    );
}

/// H2-115: Marci Special Delivery cooldown scales with hero level (`200 - 5*lvl`: 100s at L20)
/// (live Dota 7.42a confirmed: L1=195s, L20=100s).
#[test]
fn marci_special_delivery_cooldown_scales_with_hero_level() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [marci, _axe]) = TestServer::arena([
        Seat::rad(HeroId::MARCI).level(20),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();

    let courier = s.courier(marci).expect("Marci courier");
    let courier_pos = s.unit_view(courier).pos;
    s.hero(marci).at(courier_pos);

    let cast_ok = s
        .hero(marci)
        .try_cast(AbilityId::MARCI_SPECIAL_DELIVERY)
        .is_accepted()
        || s.hero(marci)
            .try_cast_on(AbilityId::MARCI_SPECIAL_DELIVERY, courier)
            .is_accepted();
    assert!(cast_ok, "Marci Special Delivery should cast at L20");
    s.wait_until(secs(2.0), "Special Delivery enters cooldown", |s| {
        !s.view(marci)
            .ability_ready(AbilityId::MARCI_SPECIAL_DELIVERY)
    });
    assert_eq!(
        s.view(marci)
            .ability_cooldown_remaining(AbilityId::MARCI_SPECIAL_DELIVERY),
        secs(100.0),
        "Marci L20 Special Delivery cooldown must be 100s when it starts (`200 - 5*20`) (H2-115)"
    );
}
