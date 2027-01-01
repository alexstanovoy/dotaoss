//! Preserved legacy non-VScript tests for Invoker:
//! 3-option Aghanim's Scepter/Shard `Order::ChooseUpgrade` mechanics, HUD slot / empty-slot /
//! stale queued click / order-legality parity, Ability Draft & Rubick Spell Steal orb snapshot,
//! `-wtf` mode, and `Order::Learn` bonus skill points at levels 6/12/18.
//!
//! These exercise client/protocol features (`ChooseUpgrade`, `AbilityDraft`, `Order::Learn`,
//! `assert_order_parity`, `wtf`, `step_orders_raw`) that are outside `ScenarioRecorder`'s
//! VScript exporter; they run in `dotaoss` tests to keep 100% legacy coverage intact.

use dotaoss_core::admission::Verdict;
use dotaoss_core::{NeutralKind, SCEPTER_ITEM, SHARD_ITEM, rules};
use dotaoss_proto::game_limits::MAX_ABILITY_SLOTS;
use dotaoss_proto::{
    AbilityId as Ab, AbilitySlot, ControlKind, DraftedKit, EffectId as Ef, Fixed, HeroId,
    Inflictor, ItemId, Order, OutgoingOrder, RejectReason, SlotId, StatusFlags, Target, Team,
    UnitKind, UpgradeKind, Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, ScenarioBuilder, Seat, SeatHandle, SeatSpec, TestServer,
    arena_east, arena_offset,
};

use super::{E, Q, W, invoke_orbs};

fn invoker_l25(enemy_dx: i32) -> (TestServer, SeatHandle, SeatHandle) {
    let (s, [inv, foe]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .level(25)
            .skills(&[(Q, 7), (W, 7), (E, 7)]),
        Seat::dire(HeroId::PUDGE).east(enemy_dx),
    ])
    .passive()
    .build();
    (s, inv, foe)
}

fn invoker_max(lvl: u8, foe: HeroId, dx: i32) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::INVOKER).level(lvl).max_abilities(),
        Seat::dire(foe).east(dx),
    ])
    .passive()
    .build()
}

fn invoke_orbs_legacy(s: &mut TestServer, inv: SeatHandle, orbs: [Ab; 3]) {
    for orb in orbs {
        s.hero(inv).cast(orb).until_cast();
    }
    s.hero(inv).refresh().cast(Ab::INVOKE).until_cast();
}

fn orb_rows(s: &TestServer, who: SeatHandle) -> [(Option<u8>, u8); 3] {
    [Q, W, E].map(|id| {
        let a = s.view(who).ability(id);
        (a.level, a.max_level)
    })
}

#[test]
fn invoker_legacy_hud_empty_slot_rejection_and_stale_queued_click() {
    let (mut s, inv, foe) = invoker_l25(500);
    let shown = s.view(inv).ability_bar();
    assert_eq!(shown, vec![Q, W, E, Ab::EMPTY, Ab::EMPTY, Ab::INVOKE]);
    assert!(shown.len() <= MAX_ABILITY_SLOTS);
    assert_eq!(s.view(inv).ability_level(Ab::INVOKE), Some(1));

    let foe_wire = s.entity_of(inv, foe).unwrap();
    s.hero(inv)
        .try_order(Order::Cast {
            slot: AbilitySlot::of::<3>(),
            target: Target::Unit(foe_wire),
        })
        .expect_rejected(RejectReason::EmptySlot);

    // Queued click on slot 3 (Cold Snap) is refused with EmptySlot after Invoke rotates slot 3 to EMP.
    let (mut sq, inv_q, foe_q) = invoker_l25(500);
    invoke_orbs_legacy(&mut sq, inv_q, [Q, Q, Q]);
    let foe_wire_q = sq.entity_of(inv_q, foe_q).unwrap();
    sq.hero(inv_q).move_to(arena_offset(-100, 0));
    sq.hero(inv_q).order_queued(Order::Cast {
        slot: AbilitySlot::of::<3>(),
        target: Target::Unit(foe_wire_q),
    });
    invoke_orbs_legacy(&mut sq, inv_q, [W, W, W]);
    let empty: Vec<&[OutgoingOrder]> = vec![&[]; 2];
    assert!(
        (0..30).any(|_| sq.step_orders_raw(&empty)[0].contains(&RejectReason::EmptySlot)),
        "stale queued click must be rejected EmptySlot"
    );
    sq.expect_no_effect(foe_q, Ef::COLD_SNAP);
}

#[test]
fn invoker_legacy_alacrity_on_forged_spirit_order_parity() {
    let (mut s, inv, _) = invoker_l25(400);
    invoke_orbs_legacy(&mut s, inv, [E, E, Q]);
    s.hero(inv).cast(Ab::FORGE_SPIRIT).until_cast();
    let spirit = s.wait_summons(inv, Ab::FORGE_SPIRIT, 2)[0];

    invoke_orbs_legacy(&mut s, inv, [W, W, E]);
    let spirit_as0 = s.unit_view(spirit).attack_speed;
    let alac_order = Order::Cast {
        slot: s.view(inv).ability_slot(Ab::ALACRITY),
        target: Target::Unit(spirit.id()),
    };
    assert_eq!(s.assert_order_parity(inv, None, alac_order), Verdict::Legal);
    s.hero(inv).order(alac_order);
    s.advance(150.ms());
    assert_eq!(
        s.unit_view(spirit).attack_speed - spirit_as0,
        Fixed::from_int(82)
    );
}

#[test]
fn invoker_legacy_scepter_and_shard_purchase_choice_validation_and_non_invoker_rejection() {
    let (mut s, [inv, _]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .level(25)
            .gold(20_000)
            .skills(&[(Q, 7), (W, 7), (E, 7)]),
        Seat::dire(HeroId::PUDGE).east(600),
    ])
    .at_game_time(15 * 60)
    .passive()
    .build();

    let choose_s1 = Order::ChooseUpgrade {
        upgrade: UpgradeKind::Scepter,
        option: core::num::NonZeroU8::new(1).expect("nonzero"),
    };
    let choose_sh1 = Order::ChooseUpgrade {
        upgrade: UpgradeKind::Shard,
        option: core::num::NonZeroU8::new(1).expect("nonzero"),
    };
    for ord in [choose_s1, choose_sh1] {
        assert_eq!(
            s.assert_order_parity(inv, None, ord),
            Verdict::Illegal(RejectReason::NoUpgradeToChoose)
        );
        s.hero(inv)
            .try_order(ord)
            .expect_rejected(RejectReason::NoUpgradeToChoose);
    }

    s.hero(inv).buy(SHARD_ITEM);
    assert!(s.view(inv).has_item(SHARD_ITEM) && !s.player(inv).upgrades().unwrap().shard);
    assert_eq!(s.player(inv).upgrades().unwrap().shard_option, 0);
    assert_eq!(s.assert_order_parity(inv, None, choose_sh1), Verdict::Legal);
    assert_eq!(
        s.assert_order_parity(inv, None, Order::Buy { item: SHARD_ITEM }),
        Verdict::Illegal(RejectReason::ItemRestricted)
    );
    s.hero(inv)
        .try_order(Order::Buy { item: SHARD_ITEM })
        .expect_rejected(RejectReason::ItemRestricted);
    s.hero(inv)
        .try_order(choose_s1)
        .expect_rejected(RejectReason::NoUpgradeToChoose);

    s.hero(inv).item(SCEPTER_ITEM);
    assert!(!s.view(inv).upgrades.scepter);
    assert_eq!(orb_rows(&s, inv), [(Some(7), 8); 3]);
    // Option 0 fails wire decode; option 4 is out of range for Invoker's 3 options.
    let bad_zero =
        dotaoss_proto::encode_frame_to_vec(&(25u8, UpgradeKind::Scepter, 0u8)).expect("encode");
    assert_eq!(
        dotaoss_proto::decode_payload::<Order>(&bad_zero[dotaoss_proto::LEN_PREFIX..]),
        Err(dotaoss_proto::CodecError::Malformed)
    );
    s.hero(inv)
        .try_order(Order::ChooseUpgrade {
            upgrade: UpgradeKind::Scepter,
            option: core::num::NonZeroU8::new(4).expect("nonzero"),
        })
        .expect_rejected(RejectReason::InvalidUpgradeOption);

    s.hero(inv)
        .choose_upgrade(UpgradeKind::Scepter, 3)
        .choose_upgrade(UpgradeKind::Shard, 3);
    let upg = s.player(inv).upgrades().unwrap();
    assert!(s.view(inv).upgrades.scepter);
    assert!(upg.shard && !s.view(inv).has_item(SHARD_ITEM));
    assert_eq!((upg.scepter_option, upg.shard_option), (3, 3));
    assert_eq!(
        orb_rows(&s, inv),
        [(Some(7), 8), (Some(7), 8), (Some(8), 9)]
    );
    assert_eq!(
        s.assert_order_parity(inv, None, choose_s1),
        Verdict::Illegal(RejectReason::NoUpgradeToChoose)
    );
    for ord in [choose_s1, choose_sh1] {
        s.hero(inv)
            .try_order(ord)
            .expect_rejected(RejectReason::NoUpgradeToChoose);
    }
    s.hero(inv)
        .try_order(Order::Buy { item: SHARD_ITEM })
        .expect_rejected(RejectReason::ItemRestricted);

    let (mut sm, [meepo, _]) = TestServer::arena([
        Seat::rad(HeroId::MEEPO).scepter().shard(),
        Seat::dire(HeroId::PUDGE).east(500),
    ])
    .build();
    for ord in [choose_s1, choose_sh1] {
        sm.hero(meepo)
            .try_order(ord)
            .expect_rejected(RejectReason::NoUpgradeToChoose);
    }
}

#[test]
fn invoker_legacy_scepter_drop_pickup_rebuy_and_respawn_preserve_choice_and_orbs() {
    let (mut s, inv, _) = invoker_l25(600);
    s.hero(inv)
        .item(SCEPTER_ITEM)
        .shard()
        .choose_upgrade(UpgradeKind::Scepter, 3)
        .choose_upgrade(UpgradeKind::Shard, 3);
    let choose_s1 = Order::ChooseUpgrade {
        upgrade: UpgradeKind::Scepter,
        option: core::num::NonZeroU8::new(1).expect("nonzero"),
    };

    s.hero(inv).drop_item(SCEPTER_ITEM, ARENA_WEST);
    s.advance(100.ms());
    assert!(!s.view(inv).upgrades.scepter);
    assert!(s.player(inv).upgrades().unwrap().shard);
    assert_eq!(orb_rows(&s, inv), [(Some(7), 8); 3]);

    let loot_id = s
        .view_of(inv)
        .loot
        .iter()
        .find(|l| l.item == SCEPTER_ITEM)
        .expect("dropped Scepter")
        .id;
    s.hero(inv).order(Order::Take {
        target: dotaoss_proto::TakeTarget(loot_id),
    });
    s.wait_until(2.s(), "Invoker picks up Scepter", |s| {
        s.view(inv).has_item(SCEPTER_ITEM)
    });
    assert!(s.view(inv).upgrades.scepter);
    assert_eq!(
        orb_rows(&s, inv),
        [(Some(7), 8), (Some(7), 8), (Some(8), 9)]
    );
    s.hero(inv)
        .try_order(choose_s1)
        .expect_rejected(RejectReason::NoUpgradeToChoose);

    s.hero(inv).drop_item(SCEPTER_ITEM, arena_east(120));
    s.advance(100.ms());
    assert_eq!(orb_rows(&s, inv), [(Some(7), 8); 3]);
    s.hero(inv).item(SCEPTER_ITEM);
    s.advance(100.ms());
    assert!(s.view(inv).upgrades.scepter);
    assert_eq!(
        orb_rows(&s, inv),
        [(Some(7), 8), (Some(7), 8), (Some(8), 9)]
    );

    for orb in [Q, Q, W] {
        s.hero(inv).cast(orb).until_cast();
    }
    let (attr0, regen0, as0) = (
        s.view(inv).attributes,
        s.view(inv).hp_regen,
        s.view(inv).attack_speed,
    );
    s.hero(inv).suicide();
    s.wait_death(inv);
    s.hero(inv).respawn();
    s.wait_respawn(inv);
    s.hero(inv).at(ARENA_WEST);
    s.advance(3.2.s());
    assert!(s.view(inv).upgrades.scepter);
    assert_eq!(
        orb_rows(&s, inv),
        [(Some(7), 8), (Some(7), 8), (Some(8), 9)]
    );
    assert_eq!(
        (s.view(inv).attributes, s.view(inv).attack_speed),
        (attr0, as0)
    );
    assert_eq!(s.view(inv).hp_regen, regen0, "Quas regen survives respawn");
    s.expect_effect(inv, Ef::INVOKER_QUAS_INSTANCE);
}

#[test]
fn invoker_legacy_scepter_options_quas_ice_wall_wex_twisters_and_exort_cataclysm() {
    // Scepter Option 1 (Quas 8): +1 STR, 0.4s Invoke CD, Ice Wall roots after 2.5s.
    let (mut s1, inv1, foe1) = invoker_l25(200);
    s1.hero(inv1).cast(Q).until_cast();
    let str0 = s1.view(inv1).attributes.strength;
    s1.hero(inv1)
        .scepter()
        .choose_upgrade(UpgradeKind::Scepter, 1);
    assert_eq!(s1.view(inv1).attributes.strength - str0, Fixed::from_int(1));
    invoke_orbs_legacy(&mut s1, inv1, [Q, W, E]);
    assert_eq!(
        s1.view(inv1).ability_cooldown_remaining(Ab::INVOKE),
        0.4.s(),
        "22 orb levels Invoke CD = 0.4s"
    );
    s1.hero(inv1).face_toward(arena_east(200));
    s1.hero(foe1).root_self(0.1.s()).at(arena_east(200));
    s1.advance(150.ms());
    invoke_orbs_legacy(&mut s1, inv1, [Q, Q, E]);
    s1.hero(inv1).cast(Ab::ICE_WALL).until_cast();
    s1.advance(2.s());
    s1.expect_no_status(foe1, StatusFlags::ROOTED);
    s1.advance(0.9.s());
    s1.expect_status(foe1, StatusFlags::ROOTED);

    // Scepter Option 2 (Wex 8): Tornado leaves damaging twisters along its path.
    let (mut s2, inv2, _) = invoker_l25(1200);
    s2.hero(inv2)
        .scepter()
        .choose_upgrade(UpgradeKind::Scepter, 2);
    invoke_orbs_legacy(&mut s2, inv2, [W, W, Q]);
    s2.hero(inv2)
        .cast_on(Ab::TORNADO, arena_east(1200))
        .until_cast();
    s2.advance(0.6.s());
    let tw_creep = s2.spawn_demo_melee_creep(inv2, Team::Dire, arena_east(300));
    s2.unit(tw_creep).root_self(10.s()).disarm_self(10.s());
    let dmg = s2
        .measure(inv2, |s| s.advance(1.2.s()))
        .damaged_unit(tw_creep.id())
        .by_ability(Ab::TORNADO)
        .total();
    assert!(dmg > 0);

    // Scepter Option 3 (Exort 8): Cataclysm (self-cast Sun Strike) hits every enemy hero on 90s CD.
    let (mut s3, [inv3, f3a, f3b]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .level(25)
            .skills(&[(Q, 7), (W, 7), (E, 7)])
            .scepter(),
        Seat::dire(HeroId::PUDGE).east(1200),
        Seat::dire(HeroId::AXE).east(-1200),
    ])
    .passive()
    .build();
    s3.hero(inv3).choose_upgrade(UpgradeKind::Scepter, 3);
    invoke_orbs_legacy(&mut s3, inv3, [E, E, E]);
    let m3 = s3.checkpoint();
    s3.hero(inv3).cast_on(Ab::SUN_STRIKE, inv3).until_cast();
    assert_eq!(
        s3.view(inv3).ability_cooldown_remaining(Ab::SUN_STRIKE),
        90.s(),
        "Cataclysm CD is 90s"
    );
    s3.advance(2.2.s());
    s3.expect_damaged_by(inv3, m3, f3a, Ab::SUN_STRIKE);
    s3.expect_damaged_by(inv3, m3, f3b, Ab::SUN_STRIKE);
}

#[test]
fn invoker_legacy_shard_options_ghost_walk_emp_drag_and_sun_strike_spirit() {
    // Shard Option 1: Ghost Walk chills nearby enemies with Ice Wall slow & damage (heroes only, not creeps).
    let (mut sh1, [inv1, axe1]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER).level(25).max_abilities().shard(),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .build();
    sh1.hero(inv1)
        .choose_upgrade(UpgradeKind::Shard, 1)
        .refresh_hero(true, true);
    invoke_orbs_legacy(&mut sh1, inv1, [Q, Q, W]);
    let melee = sh1
        .spawn_wave_creeps_at(inv1, true, arena_east(180))
        .into_iter()
        .find(|&c| sh1.unit_view(c).kind == UnitKind::CreepMelee)
        .expect("Dire melee creep");
    sh1.hero(inv1).stun(melee, 3.s());
    let log = sh1.measure(inv1, |s| {
        s.hero(inv1).cast(Ab::GHOST_WALK).until_cast();
        s.advance(1.6.s());
    });
    log.damaged(axe1).by_ability(Ab::GHOST_WALK).assert_any();
    assert_eq!(
        log.damaged_unit(melee.id())
            .by_ability(Ab::GHOST_WALK)
            .total(),
        0
    );
    sh1.expect_effect(axe1, Ef::ICE_WALL_SLOW);

    // Shard Option 2: EMP pulls enemies toward center and deals 90% burn damage (>300 vs base 241).
    let (mut sh2, inv2, foe2) = invoker_l25(400);
    sh2.hero(inv2).shard().choose_upgrade(UpgradeKind::Shard, 2);
    sh2.hero(foe2)
        .item("item_soul_booster")
        .item("item_soul_booster")
        .item("item_soul_booster")
        .refresh();
    invoke_orbs_legacy(&mut sh2, inv2, [W, W, W]);
    let x_before = sh2.view(foe2).pos.x;
    let m2 = sh2.checkpoint();
    sh2.hero(inv2)
        .cast_on(Ab::EMP, arena_east(700))
        .until_cast();
    sh2.advance(1.2.s());
    assert!(sh2.view(foe2).pos.x > x_before);
    sh2.advance(2.2.s());
    assert!(sh2.ability_damage_since(inv2, m2, Ab::EMP, foe2) > 300);

    // Shard Option 3: Sun Strike spawns 1 Forged Spirit even when hitting 2 heroes.
    let (mut sh3, [inv3, _, _]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER).level(30).max_abilities().shard(),
        Seat::dire(HeroId::AXE).at(ARENA_EAST),
        Seat::dire(HeroId::SVEN).at(ARENA_EAST + Vec2::from_ints(40, 0)),
    ])
    .passive()
    .build();
    sh3.hero(inv3).choose_upgrade(UpgradeKind::Shard, 3);
    invoke_orbs_legacy(&mut sh3, inv3, [E, E, E]);
    sh3.hero(inv3)
        .cast_on(Ab::SUN_STRIKE, ARENA_EAST)
        .until_cast();
    sh3.advance(2.s());
    assert_eq!(
        sh3.find_units(inv3, |u| {
            u.team == Team::Radiant && u.summoned_by == Some(Inflictor::Ability(Ab::FORGE_SPIRIT))
        })
        .len(),
        1
    );
}

#[test]
fn invoker_legacy_scepter_ice_floe_vector_tornado_twisters_half_creep_dmg_and_wtf() {
    // 1. Scepter Ice Floe vector targeting.
    let (mut s1, [inv1, _]) = invoker_max(30, HeroId::AXE, 400);
    s1.hero(inv1)
        .scepter()
        .choose_upgrade(UpgradeKind::Scepter, 1);
    invoke_orbs_legacy(&mut s1, inv1, [Q, Q, E]);
    let start = arena_east(450);
    let end = start + Vec2::from_ints(0, 300);
    let slot = s1.view(inv1).ability_slot(Ab::ICE_WALL);
    s1.hero(inv1)
        .try_order(Order::Cast {
            slot,
            target: Target::Vector { start, end },
        })
        .expect_accepted();

    // 2. Scepter Tornado twisters deal half damage to creeps.
    let (mut s2, [inv2, axe2]) = invoker_max(30, HeroId::AXE, 1500);
    s2.hero(inv2)
        .scepter()
        .choose_upgrade(UpgradeKind::Scepter, 2);
    invoke_orbs_legacy(&mut s2, inv2, [W, W, Q]);
    s2.hero(inv2)
        .cast_on(Ab::TORNADO, arena_east(1200))
        .until_cast();
    s2.advance(0.85.s());
    let twister_spot = arena_east(400);
    s2.hero(axe2).at(twister_spot).hold();
    let creep = s2.spawn_wave_creep_at(inv2, true, twister_spot);
    s2.hero(inv2).control(creep, ControlKind::Root, 5.s());
    s2.advance(100.ms());
    let log = s2.measure(inv2, |s| s.advance(1.s()));
    let hero_dmg = log.damaged(axe2).by_ability(Ab::TORNADO).total();
    let creep_dmg = log.damaged_unit(creep.id()).by_ability(Ab::TORNADO).total();
    let raw = 130 * 8 / 30;
    let packet = (raw * (10000 - s2.view(axe2).magic_resist_bp()) + 9999) / 10000;
    assert_eq!((hero_dmg, creep_dmg), (4 * packet, 4 * (raw / 2)));

    // 3. Octarine Cataclysm 72s CD & -wtf Invoke 0 CD.
    let (mut s3, inv3, _) = invoker_l25(1200);
    s3.hero(inv3)
        .item(ItemId::OCTARINE_CORE)
        .scepter()
        .choose_upgrade(UpgradeKind::Scepter, 3);
    invoke_orbs_legacy(&mut s3, inv3, [E, E, E]);
    s3.hero(inv3).cast_on(Ab::SUN_STRIKE, inv3).until_cast();
    assert_eq!(
        s3.view(inv3).ability_cooldown_remaining(Ab::SUN_STRIKE),
        72.s(),
        "Octarine Cataclysm CD = 72s"
    );
    s3.wtf(true);
    for orb in [Q, Q, Q] {
        s3.hero(inv3).cast(orb).until_cast();
    }
    s3.hero(inv3).cast(Ab::INVOKE).until_cast();
    assert!(s3.view(inv3).ability_ready(Ab::INVOKE));
}

#[test]
fn invoker_legacy_ability_draft_rubick_snapshot_melting_cap_and_bonus_skill_points() {
    // 1. Ability Draft: drafted Quas + Invoke works on Axe and casts Cold Snap.
    let kits = vec![
        DraftedKit::from_picks(
            SlotId::of::<0>(),
            [Q, Ab::BERSERKERS_CALL, Ab::BATTLE_HUNGER],
            Ab::INVOKE,
        ),
        DraftedKit::from_picks(
            SlotId::of::<1>(),
            [Ab::EARTH_SPIKE, Ab::HEX, Ab::MANA_DRAIN],
            Ab::FINGER_OF_DEATH,
        ),
    ];
    let (mut sad, [drafter, foe_ad]) = ScenarioBuilder::new()
        .arena_defaults()
        .ability_draft(kits)
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .level(10)
                .learn(Q, 4)
                .passive(),
            SeatSpec::dire(HeroId::LION).at(arena_east(450)).passive(),
        ])
        .build();
    assert_eq!(
        sad.view(drafter).ability_bar()[3..6],
        [Ab::EMPTY, Ab::EMPTY, Ab::INVOKE]
    );
    for _ in 0..3 {
        sad.hero(drafter).cast(Q).until_cast();
    }
    sad.hero(drafter).cast(Ab::INVOKE).until_cast();
    assert_eq!(sad.view(drafter).ability_bar()[3], Ab::COLD_SNAP);
    sad.hero(drafter)
        .cast_on(Ab::COLD_SNAP, foe_ad)
        .until_effect(foe_ad, Ef::COLD_SNAP);

    // 2. Rubick Spell Steal snapshots donor's orb levels at cast time (Exort 1 = 175 Pure).
    let (mut sr, [inv_r, rubick]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER).level(25).learn(E, 1),
        Seat::dire(HeroId::RUBICK)
            .east(900)
            .level(18)
            .learn(Ab::SPELL_STEAL, 3),
    ])
    .passive()
    .build();
    invoke_orbs_legacy(&mut sr, inv_r, [E, E, E]);
    sr.hero(inv_r)
        .cast_on(Ab::SUN_STRIKE, arena_offset(0, 800))
        .until_cast();
    sr.hero(rubick).cast_on(Ab::SPELL_STEAL, inv_r).until_cast();
    sr.hero(inv_r).skills(&[(E, 6)]);
    sr.wait_until(2.s(), "Rubick receives stolen Sun Strike", |s| {
        s.view(rubick).try_ability(Ab::SUN_STRIKE).is_some()
    });
    assert!(sr.view(rubick).try_ability(E).is_none());
    let dmg = sr
        .measure(rubick, |s| {
            s.hero(rubick)
                .cast_on(Ab::SUN_STRIKE, ARENA_WEST)
                .until_cast();
            s.advance(2.2.s());
        })
        .damaged(inv_r)
        .by_ability(Ab::SUN_STRIKE)
        .total();
    assert_eq!(dmg, 175);

    // 3. Melting Strike caps at 20 stacks.
    let (mut sm, [inv_m, axe_m]) = invoker_max(30, HeroId::AXE, 400);
    sm.hero(inv_m).talent(dotaoss_proto::TalentSlot::of::<4>());
    sm.hero(axe_m)
        .level(30)
        .max_abilities()
        .items(&[ItemId::HEART; 2])
        .refresh();
    invoke_orbs_legacy(&mut sm, inv_m, [E, E, Q]);
    sm.hero(inv_m).cast(Ab::FORGE_SPIRIT).until_cast();
    let spirits = sm.wait_summons(inv_m, Ab::FORGE_SPIRIT, 1);
    sm.hero(inv_m).at(arena_east(-1500)).hold();
    for spirit in spirits {
        sm.unit(spirit).attack(axe_m);
    }
    for _ in 0..20 {
        sm.advance(1.s());
        sm.hero(axe_m).set_pools(100, 100);
    }
    assert_eq!(sm.view(axe_m).effect_stacks(Ef::MELTING_STRIKE), Some(20));

    // 4. Invoker gains bonus ability point at level 6 (7 spendable points).
    let (mut sb, [inv_b, _]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER).level(6),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();
    let (q, w) = (
        sb.view(inv_b).ability_slot(Q),
        sb.view(inv_b).ability_slot(W),
    );
    let spent = [q, q, q, w, w, w, q]
        .into_iter()
        .filter(|&slot| {
            sb.hero(inv_b)
                .try_order(Order::Learn { slot })
                .is_accepted()
        })
        .count();
    assert_eq!(spent, 7);

    // 5. Remote Sun Strike neutral camp kill outside XP_RADIUS grants +18 XP.
    let (mut sx, [inv_x, _]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER).level(18).max_abilities(),
        Seat::dire(HeroId::AXE).at(ARENA_EAST),
    ])
    .with_spectator()
    .passive()
    .build();
    invoke_orbs_legacy(&mut sx, inv_x, [E, E, E]);
    let (kobold, target) = sx.find_camp_neutral(inv_x, NeutralKind::Kobold);
    for other in sx.find_units(inv_x, |u| {
        u.team == Team::Neutral && u.id != kobold.id() && u.pos.within(target, Fixed::from_int(300))
    }) {
        sx.hero(inv_x).destroy(other);
    }
    let far_spot = if target.within(ARENA_WEST, rules::units(rules::XP_RADIUS + 300)) {
        Vec2::from_ints(14000, 14000)
    } else {
        ARENA_WEST
    };
    sx.hero(inv_x).at(far_spot).hold();
    let xp_before = sx.player(inv_x).xp();
    sx.hero(inv_x).cast_on(Ab::SUN_STRIKE, target).until_cast();
    sx.advance(2.2.s());
    assert_eq!(sx.player(inv_x).xp() - xp_before, 18);
}

/// Invoker at night, who sees 800 around him, with every orb at rank one, and an enemy out of his sight at `foe`.
fn invoker_at_night(foe: Vec2) -> (TestServer, SeatHandle, SeatHandle) {
    let (s, [inv, foe]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .level(25)
            .skills(&[(Q, 1), (W, 1), (E, 1)]),
        Seat::dire(HeroId::PUDGE).at(foe),
    ])
    .with_fog()
    .night()
    .passive()
    .build();
    (s, inv, foe)
}

/// How long the foe is seen without a break, and how long after the cast that begins.
fn sighting(s: &mut TestServer, inv: SeatHandle, foe: SeatHandle) -> (i32, i32) {
    let cast_at = s.game_time();
    s.wait_until(5.0.s(), "the foe comes into sight", |s| {
        s.entity_of(inv, foe).is_some()
    });
    let seen_at = s.game_time();
    s.wait_until(8.0.s(), "the foe goes out of sight", |s| {
        s.entity_of(inv, foe).is_none()
    });
    (
        dotaoss_scenarios::frames(seen_at - cast_at),
        dotaoss_scenarios::frames(s.game_time() - seen_at),
    )
}

#[test]
fn chaos_meteor_shows_500_around_it_from_its_landing_until_3_s_after_it_stops() {
    // Dota 7.42a, build 7029, a side that sees nothing else: 500 around the meteor from its landing at 1.3 s, along
    // its roll at 300 a second, and 3 s around the place it stops at. Trees and high ground hide nothing.
    // It lands 700 ahead and rolls 465. A foe 447 from the landing is seen as it lands and not before; one 400 beside
    // the end is 613 from the landing, and 500 from 165 into the roll.
    for (at, rolled) in [((900, 400), 0), ((1_165, 400), 165)] {
        let (mut s, inv, foe) = invoker_at_night(arena_offset(at.0, at.1));
        invoke_orbs(&mut s, inv, [E, E, W]);
        assert!(s.entity_of(inv, foe).is_none(), "out of his own sight");
        s.hero(inv)
            .cast_on(Ab::CHAOS_METEOR, arena_east(700))
            .until_cast();
        let before = s.checkpoint();
        let (unseen, seen) = sighting(&mut s, inv, foe);
        let (landing, to_sight, to_stop, after) = (39, rolled * 30 / 300, 465 * 30 / 300, 90);
        assert!(
            (landing + to_sight..=landing + to_sight + 1).contains(&unseen),
            "a foe at {at:?} seen {unseen} ticks after the cast"
        );
        let expected = landing + to_stop + after - unseen;
        assert!(
            (expected..=expected + 1).contains(&seen),
            "a foe at {at:?} {seen} ticks in sight instead of {expected}"
        );
        s.observe_damage_since(before, foe).assert_eq(0);
    }
}

#[test]
fn tornado_shows_200_around_it_and_the_place_it_ends_at_for_1750_ms() {
    // Dota 7.42a, build 7029, a side that sees nothing else: 200 around the tornado, which goes 1500 at 1000 a second
    // at Wex one, and 1.75 s around the place it ends at. It lifts all it shows, as both reach 200.
    let (mut s, inv, foe) = invoker_at_night(arena_offset(1_500, 0));
    invoke_orbs(&mut s, inv, [W, W, Q]);
    assert!(s.entity_of(inv, foe).is_none(), "out of his own sight");
    s.hero(inv)
        .cast_on(Ab::TORNADO, arena_east(1_000))
        .until_cast();
    let (unseen, seen) = sighting(&mut s, inv, foe);
    let (to_sight, to_end, after) = (1_300 * 30 / 1_000, 1_500 * 30 / 1_000, 53);
    assert!(
        (to_sight..=to_sight + 1).contains(&unseen),
        "seen {unseen} ticks after the cast"
    );
    let expected = to_end + after - unseen;
    assert!(
        (expected..=expected + 1).contains(&seen),
        "{seen} ticks in sight instead of {expected}"
    );
}

#[test]
fn deafening_blast_shows_nothing_where_it_passes_or_ends() {
    // Dota 7.42a, build 7029: a side that sees nothing else sees nothing of the wave's way or end, though the scripts
    // keep an `end_vision_duration` for it.
    let (mut s, inv, foe) = invoker_at_night(arena_offset(1_100, 0));
    invoke_orbs(&mut s, inv, [Q, W, E]);
    let before = s.checkpoint();
    s.hero(inv)
        .cast_on(Ab::DEAFENING_BLAST, arena_east(1_000))
        .until_cast();
    let shown = s.wait_until_opt(3.0.s(), |s| s.entity_of(inv, foe).is_some());
    assert!(!shown, "the wave shows nobody");
    s.observe_damage_since(before, foe).assert_gt(0);
}

#[test]
fn drow_precision_aura_amplifies_drafted_wex_agility_in_ability_draft() {
    let run = |orb: Ab| {
        let kits = vec![
            DraftedKit::from_picks(
                SlotId::of::<0>(),
                [orb, Ab::FROST_ARROWS, Ab::GUST],
                Ab::MARKSMANSHIP,
            ),
            DraftedKit::from_picks(
                SlotId::of::<1>(),
                [Ab::EARTH_SPIKE, Ab::HEX, Ab::MANA_DRAIN],
                Ab::FINGER_OF_DEATH,
            ),
        ];
        let (mut s, [drow, _]) = ScenarioBuilder::new()
            .arena_defaults()
            .ability_draft(kits)
            .seats([
                SeatSpec::radiant(HeroId::DROW_RANGER)
                    .at(ARENA_WEST)
                    .level(25)
                    .learn(orb, 7)
                    .passive(),
                SeatSpec::dire(HeroId::LION).at(arena_east(450)).passive(),
            ])
            .build();
        s.advance(100.ms());
        s.view(drow).attributes.agility
    };
    let with_wex = i64::from(run(W).raw) * 100;
    let with_quas = i64::from(run(Q).raw) * 100;
    let one = i64::from(dotaoss_proto::Fixed::ONE.raw);
    let expected_wex = one * 13_257;
    let expected_quas = one * 12_312;
    assert!(
        (expected_wex - 100..=expected_wex + 100).contains(&with_wex),
        "Drow L25 + rank 7 Wex Precision Aura agility × 100 was {with_wex} (expected ~{expected_wex})"
    );
    assert!(
        (expected_quas - 100..=expected_quas + 100).contains(&with_quas),
        "Drow L25 + rank 7 Quas Precision Aura agility × 100 was {with_quas} (expected ~{expected_quas})"
    );
}

/// Invoker with level 7 orbs, and what he is to invoke ready in his first slot.
fn invoker_with(orbs: [Ab; 3], foe: SeatSpec) -> (TestServer, [SeatHandle; 2]) {
    let (mut s, [invoker, foe]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .level(25)
            .skills(&[(Ab::QUAS, 7), (Ab::WEX, 7), (Ab::EXORT, 7)])
            .item(ItemId::HEART),
        foe,
    ])
    .facing_each_other()
    .passive()
    .build();
    for orb in orbs {
        s.hero(invoker).cast(orb);
        s.advance(66.ms());
    }
    s.hero(invoker).cast(Ab::INVOKE).until_cast();
    s.advance(100.ms());
    (s, [invoker, foe])
}

#[test]
#[ignore = "pv3 RED: Tornado lifts Roshan into the air"]
fn tornado_does_not_lift_roshan() {
    let lion = Seat::dire(HeroId::LION).east(700);
    let (mut s, [invoker, _]) = invoker_with([Ab::WEX, Ab::WEX, Ab::QUAS], lion);
    let (roshan, at) = s.find_roshan_in_pit(invoker);
    s.hero(invoker).at(at + Vec2::from_ints(-250, 0));
    s.advance(100.ms());
    let mark = s.checkpoint();
    s.hero(invoker).cast_on(Ab::TORNADO, at).until_cast();
    s.advance(500.ms());
    // He takes the damage as the tornado passes and stays on the ground.
    s.observe(roshan)
        .has_effect(Ef::INVOKER_TORNADO)
        .assert_false();
    s.observe_damage_since(mark, roshan)
        .by_ability(Ab::TORNADO)
        .assert_gt(0);
}

/// Invoker of level 25 with the `option` of Aghanim's Scepter and the spell of `orbs` invoked.
fn invoker_with_scepter(option: u8, orbs: [Ab; 3], foe: SeatSpec) -> (TestServer, [SeatHandle; 2]) {
    let (mut s, [invoker, foe]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .level(25)
            .skills(&[(Ab::QUAS, 7), (Ab::WEX, 7), (Ab::EXORT, 7)])
            .scepter(),
        foe,
    ])
    .passive()
    .build();
    s.hero(invoker).choose_upgrade(UpgradeKind::Scepter, option);
    for orb in orbs {
        s.hero(invoker).cast(orb);
        s.advance(66.ms());
    }
    s.hero(invoker).cast(Ab::INVOKE).until_cast();
    s.advance(100.ms());
    (s, [invoker, foe])
}

#[test]
#[ignore = "pv3 RED: each twister lives from its own birth, not from its tornado's end"]
fn twisters_of_a_tornado_last_until_well_after_the_tornado_is_gone() {
    // "They persist for Tornado's duration plus additional time based on Quas": 3.6 s of flight
    // and 3.9 s more, so the first ones stand for 7.5 s and not for 4.2.
    let axe = Seat::dire(HeroId::AXE)
        .at(arena_offset(620, 900))
        .level(25)
        .item(ItemId::HEART);
    let (mut s, [invoker, axe]) = invoker_with_scepter(2, [Ab::WEX, Ab::WEX, Ab::QUAS], axe);
    s.hero(invoker)
        .cast_on(Ab::TORNADO, arena_east(1000))
        .until_cast();
    s.advance(5.s());
    s.hero(axe).at(arena_offset(620, 0)).hold();
    let mark = s.checkpoint();
    s.advance(1.s());
    s.observe_damage_since(mark, axe)
        .by_ability(Ab::TORNADO)
        .assert_gt(0);
}

/// Axe standing 200 along an Ice Floe that Invoker has just cast.
fn axe_on_an_ice_floe() -> (TestServer, [SeatHandle; 2]) {
    let axe = Seat::dire(HeroId::AXE)
        .at(arena_offset(450, 200))
        .level(25)
        .item(ItemId::HEART);
    let (mut s, [invoker, axe]) = invoker_with_scepter(1, [Ab::QUAS, Ab::QUAS, Ab::EXORT], axe);
    s.hero(invoker)
        .cast_vector(Ab::ICE_WALL, arena_offset(450, 0), arena_offset(450, 600))
        .until_cast();
    (s, [invoker, axe])
}

#[test]
#[ignore = "pv3 RED: Ice Floe stands the moment it is cast"]
fn ice_floe_forms_only_after_a_delay() {
    // "After a delay, Ice Floe appears": 1.3 s, and it then grows 600 a second from its start.
    let (mut s, [_, axe]) = axe_on_an_ice_floe();
    s.advance(1.s());
    s.observe(axe).has_effect(Ef::ICE_WALL_SLOW).assert_false();
}

#[test]
#[ignore = "pv3 RED: Ice Floe roots after 2 s in it"]
fn ice_floe_roots_only_after_two_and_a_half_seconds_in_it() {
    // "Enemy heroes in its area for longer than 2.5 seconds become rooted".
    let (mut s, [_, axe]) = axe_on_an_ice_floe();
    s.wait_for_effect(axe, Ef::ICE_WALL_SLOW, 3.s());
    s.advance(2.3.s());
    s.observe(axe).rooted.assert_false();
}

/// Axe beside an Invoker in the Ghost Walk of Aghanim's Shard's first option.
fn axe_by_a_ghost_walk_with_the_shard() -> (TestServer, [SeatHandle; 2]) {
    let (mut s, [invoker, axe]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .level(25)
            .skills(&[(Ab::QUAS, 7), (Ab::WEX, 7), (Ab::EXORT, 7)])
            .shard(),
        Seat::dire(HeroId::AXE)
            .east(250)
            .level(25)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(invoker).choose_upgrade(UpgradeKind::Shard, 1);
    for orb in [Ab::QUAS, Ab::QUAS, Ab::WEX] {
        s.hero(invoker).cast(orb);
        s.advance(66.ms());
    }
    s.hero(invoker).cast(Ab::INVOKE).until_cast();
    s.advance(100.ms());
    s.hero(invoker).cast(Ab::GHOST_WALK).until_cast();
    (s, [invoker, axe])
}

#[test]
#[ignore = "pv3 RED: the Shard's Ghost Walk slows like an Ice Wall too"]
fn ghost_walk_with_the_shard_does_not_slow_like_an_ice_wall() {
    // "Ghost Walk now also applies 1.25x the Ice Wall Damage Per Second": the damage alone.
    let (mut s, [_, axe]) = axe_by_a_ghost_walk_with_the_shard();
    s.advance(700.ms());
    s.observe(axe).has_effect(Ef::GHOST_WALK_SLOW).assert_true();
    s.observe(axe).has_effect(Ef::ICE_WALL_SLOW).assert_false();
}

#[test]
#[ignore = "pv3 RED: the Shard's Ghost Walk damage stops the moment Invoker is out of reach"]
fn ghost_walk_with_the_shard_goes_on_hurting_while_its_slow_lingers() {
    let (mut s, [invoker, axe]) = axe_by_a_ghost_walk_with_the_shard();
    s.advance(700.ms());
    s.hero(invoker).at(arena_offset(-1500, 0));
    s.advance(100.ms());
    let mark = s.checkpoint();
    s.advance(1.2.s());
    s.observe(axe).has_effect(Ef::GHOST_WALK_SLOW).assert_true();
    // Nothing else hurts him, and he is not told what an unseen Invoker hits with.
    s.observe_damage_since(mark, axe).assert_gt(0);
}
