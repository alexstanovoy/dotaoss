//! Behavioral protocol tests for Invoker (`npc_dota_hero_invoker`, Dota 7.42a):
//! orbs, Invoke HUD & cooldown rules, all 10 invoked spells, Scepter/Shard numbered upgrades,
//! talents, Ability Draft, Rubick Spell Steal snapshot, and client-server legality parity.

use dotaoss_client::order_legality::Verdict;
use dotaoss_core::{NeutralKind, SCEPTER_ITEM, SHARD_ITEM, rules};
use dotaoss_proto::game_limits::MAX_ABILITY_SLOTS;
use dotaoss_proto::{
    AbilityId as Ab, AbilitySlot, ControlKind, DamageKind, DraftedKit, EffectId as Ef, Fixed,
    HeroId, Inflictor, ItemId, Order, OutgoingOrder, RejectReason, SlotId, StatusFlags, TalentSlot,
    Target, Team, UnitKind, UpgradeKind, Vec2,
};
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, ScenarioBuilder, Seat, SeatHandle, SeatSpec, TestServer,
    arena_east, arena_offset,
};

const Q: Ab = Ab::QUAS;
const W: Ab = Ab::WEX;
const E: Ab = Ab::EXORT;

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

fn invoke_orbs(s: &mut TestServer, inv: SeatHandle, orbs: [Ab; 3]) {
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
fn invoker_hud_layout_empty_slot_rejection_orb_ring_and_attributes() {
    let (mut s, inv, foe) = invoker_l25(500);
    let shown = s.view(inv).ability_bar();
    assert_eq!(shown, vec![Q, W, E, Ab::EMPTY, Ab::EMPTY, Ab::INVOKE]);
    assert!(shown.len() <= MAX_ABILITY_SLOTS);
    assert_eq!(s.view(inv).ability_level(Ab::INVOKE), Some(1));

    let foe_wire = s.entity_of(inv, foe).unwrap();
    s.hero(inv)
        .try_order(Order::Cast {
            slot: AbilitySlot(3),
            target: Target::Unit(foe_wire),
        })
        .expect_rejected(RejectReason::EmptySlot);

    // Dota 7.42a build 6997: Invoke without 3 orbs leaves slots unchanged and starts Invoke's cooldown.
    s.hero(inv).cast(Q).until_cast().cast(Ab::INVOKE);
    s.advance(100.ms());
    assert_eq!(s.view(inv).ability_bar()[3..5], [Ab::EMPTY, Ab::EMPTY]);
    assert!(s.view(inv).ability_cooldown_remaining(Ab::INVOKE) > 0.ms());

    // Orb ring keeps 3 newest instances: Wex 7 (+4.2% MS, +7 AS), Exort 7, unchanged base attributes.
    let (mut s2, inv2, _) = invoker_l25(500);
    s2.advance(50.ms());
    let (base_ms, base_as, base_attr) = (
        s2.view(inv2).move_speed,
        s2.view(inv2).attack_speed,
        s2.view(inv2).attributes,
    );
    for orb in [Q, Q, Q, W] {
        s2.hero(inv2).cast(orb).until_cast();
    }
    assert_eq!(
        s2.view(inv2).move_speed,
        base_ms.mul_ratio(1042, 1000),
        "Wex 7 +4.2% MS",
    );
    assert_eq!(s2.view(inv2).attack_speed - base_as, 7);
    assert_eq!(s2.view(inv2).attributes, base_attr);
    s2.expect_effect(inv2, Ef::INVOKER_QUAS_INSTANCE);

    for _ in 0..3 {
        s2.hero(inv2).cast(E).until_cast();
    }
    s2.expect_effect(inv2, Ef::INVOKER_EXORT_INSTANCE);

    // Leveling Quas 1 -> 4 adds +3 STR; Wex L1 adds +0.6% MS.
    let (mut s3, [inv3, _]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .level(25)
            .skills(&[(Q, 1), (W, 1)]),
        Seat::dire(HeroId::PUDGE).east(500),
    ])
    .build();
    s3.advance(50.ms());
    let str1 = s3.view(inv3).attributes.strength;
    s3.hero(inv3).skills(&[(Q, 3)]);
    s3.advance(50.ms());
    assert_eq!(s3.view(inv3).attributes.strength - str1, Fixed::from_int(3));

    let ms_w0 = s3.view(inv3).move_speed;
    s3.hero(inv3).cast(W).until_cast();
    s3.advance(50.ms());
    let wanted = i64::from(ms_w0.raw) * 10_060 / 10_000;
    assert_eq!(i64::from(s3.view(inv3).move_speed.raw), wanted);
}

#[test]
fn invoke_slot_rotation_free_reinvoke_and_cooldown_scaling() {
    let (mut s, inv, _) = invoker_l25(500);
    for orb in [Q, Q, Q] {
        s.hero(inv).cast(orb).until_cast();
    }
    s.hero(inv).cast(Ab::INVOKE).until_cast();
    assert_eq!(s.view(inv).ability_bar()[3..5], [Ab::COLD_SNAP, Ab::EMPTY]);
    // 7s - 21 * 0.3s = 0.7s.
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(inv).ability_cooldown_remaining(Ab::INVOKE),
        0.7.s(),
        "21 orb levels Invoke CD = 0.7s"
    );

    invoke_orbs(&mut s, inv, [W, W, W]);
    assert_eq!(s.view(inv).ability_bar()[3..5], [Ab::EMP, Ab::COLD_SNAP]);
    invoke_orbs(&mut s, inv, [E, E, E]);
    assert_eq!(s.view(inv).ability_bar()[3..5], [Ab::SUN_STRIKE, Ab::EMP]);

    // Promoting back-slot EMP to front and re-invoking front-slot EMP are both FREE (0 CD).
    invoke_orbs(&mut s, inv, [W, W, W]);
    assert_eq!(s.view(inv).ability_bar()[3..5], [Ab::EMP, Ab::SUN_STRIKE]);
    assert!(s.view(inv).ability_ready(Ab::INVOKE));
    s.hero(inv).cast(Ab::INVOKE).until_cast();
    assert_eq!(s.view(inv).ability_bar()[3..5], [Ab::EMP, Ab::SUN_STRIKE]);
    assert!(s.view(inv).ability_ready(Ab::INVOKE));

    invoke_orbs(&mut s, inv, [Q, Q, W]);
    assert_eq!(s.view(inv).ability_bar()[3..5], [Ab::GHOST_WALK, Ab::EMP]);

    // Low orb levels (1/1/1): 7s - 3*0.3s = 6.1s.
    let (mut sl, [inv_l, _]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .level(25)
            .skills(&[(Q, 1), (W, 1), (E, 1)]),
        Seat::dire(HeroId::PUDGE).east(500),
    ])
    .build();
    for orb in [Q, W, E] {
        sl.hero(inv_l).cast(orb).until_cast();
    }
    sl.hero(inv_l).cast(Ab::INVOKE).until_cast();
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        sl.view(inv_l).ability_cooldown_remaining(Ab::INVOKE),
        6.1.s(),
        "3 orb levels Invoke CD = 6.1s"
    );
}

#[test]
fn invoke_rotated_out_spell_ticks_cooldown_and_rejects_stale_queued_click() {
    // 1. Rotated-out Cold Snap keeps ticking its cooldown while hidden.
    let (mut s, inv, foe) = invoker_l25(500);
    invoke_orbs(&mut s, inv, [Q, Q, Q]);
    s.hero(inv).cast_on(Ab::COLD_SNAP, foe).until_cast();
    let cd_start = s.view(inv).ability_cooldown_remaining(Ab::COLD_SNAP);
    assert!(cd_start > 16.s());
    for orbs in [[W, W, W], [E, E, E]] {
        for orb in orbs {
            s.hero(inv).cast(orb).until_cast();
        }
        s.advance(0.8.s());
        s.hero(inv).cast(Ab::INVOKE).until_cast();
    }
    assert!(!s.view(inv).ability_bar().contains(&Ab::COLD_SNAP));
    s.advance(1.s());
    for orb in [Q, Q, Q] {
        s.hero(inv).cast(orb).until_cast();
    }
    s.hero(inv).cast(Ab::INVOKE).until_cast();
    let cd_back = s.view(inv).ability_cooldown_remaining(Ab::COLD_SNAP);
    assert!(cd_back < cd_start - 2.3.s() && cd_back > 10.s());

    // 2. Queued click on slot 3 (Cold Snap) is refused with EmptySlot after Invoke rotates slot 3 to EMP.
    let (mut sq, inv_q, foe_q) = invoker_l25(500);
    invoke_orbs(&mut sq, inv_q, [Q, Q, Q]);
    let foe_wire = sq.entity_of(inv_q, foe_q).unwrap();
    sq.hero(inv_q).move_to(arena_offset(-100, 0));
    sq.hero(inv_q).order_queued(Order::Cast {
        slot: AbilitySlot(3),
        target: Target::Unit(foe_wire),
    });
    invoke_orbs(&mut sq, inv_q, [W, W, W]);
    let empty: Vec<&[OutgoingOrder]> = vec![&[]; 2];
    assert!(
        (0..30).any(|_| sq.step_orders_raw(&empty)[0].contains(&RejectReason::EmptySlot)),
        "stale queued click must be rejected EmptySlot"
    );
    sq.expect_no_effect(foe_q, Ef::COLD_SNAP);
}

#[test]
fn invoker_cold_snap_and_ghost_walk_ignore_chasm_stone_aoe() {
    // 1. Cold Snap: 56 initial dmg + stun; damage after freeze CD re-freezes with bonus dmg.
    let (mut s, inv, foe) = invoker_l25(450);
    invoke_orbs(&mut s, inv, [Q, Q, Q]);
    let init_dmg = s
        .measure(inv, |s| {
            s.hero(inv)
                .cast_on(Ab::COLD_SNAP, foe)
                .until_effect(foe, Ef::COLD_SNAP);
        })
        .damaged(foe)
        .by_ability(Ab::COLD_SNAP)
        .total();
    s.expect_status(foe, StatusFlags::STUNNED);
    assert_eq!(init_dmg, 56);
    s.advance(1.s());
    let m_cs2 = s.checkpoint();
    s.hero(foe).damage(50, DamageKind::Physical);
    s.advance(100.ms());
    s.expect_status(foe, StatusFlags::STUNNED);
    s.expect_damaged_by(inv, m_cs2, foe, Ab::COLD_SNAP);

    // 2. Ghost Walk: hides Invoker, slows nearby enemy, orb press keeps invis, attack breaks it.
    let (mut sg, [inv_g, foe_g]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .level(25)
            .skills(&[(Q, 7), (W, 7), (E, 7)]),
        Seat::dire(HeroId::PUDGE).east(300).passive(),
    ])
    .build();
    invoke_orbs(&mut sg, inv_g, [Q, Q, W]);
    sg.hero(inv_g)
        .cast(Ab::GHOST_WALK)
        .until_effect(inv_g, Ef::GHOST_WALK);
    sg.advance(150.ms());
    sg.expect_status(inv_g, StatusFlags::INVISIBLE);
    sg.expect_effect(foe_g, Ef::GHOST_WALK_SLOW);
    sg.hero(inv_g).cast(Q).until_cast();
    sg.expect_effect(inv_g, Ef::GHOST_WALK);
    sg.hero(inv_g).attack(foe_g).until_hit();
    sg.expect_no_effect(inv_g, Ef::GHOST_WALK);

    // Ghost Walk radius (450 + hull 24 = 474) is NEVER widened by Chasm Stone (+40).
    for (apart, slowed) in [(454, true), (494, false)] {
        let (mut sgw, iw, fw) = invoker_l25(apart);
        sgw.hero(iw)
            .item(ItemId::CHASM_STONE)
            .root_self(10.s())
            .at(ARENA_WEST);
        sgw.hero(fw).root_self(10.s()).at(arena_east(apart));
        invoke_orbs(&mut sgw, iw, [Q, Q, W]);
        sgw.hero(iw).cast(Ab::GHOST_WALK).until_cast();
        sgw.advance(0.5.s());
        assert_eq!(sgw.view(fw).has_effect(Ef::GHOST_WALK_SLOW), slowed);
    }
}

#[test]
fn invoker_tornado_emp_and_alacrity_core_mechanics() {
    // 1. Tornado: lifts (0 dmg while airborne), lands for exact 267 Magical dmg.
    let (mut st, inv_t, foe_t) = invoker_l25(600);
    invoke_orbs(&mut st, inv_t, [W, W, Q]);
    let hp_t0 = st.view(foe_t).hp;
    let dmg_t = st
        .measure(inv_t, |s| {
            s.hero(inv_t)
                .cast_on(Ab::TORNADO, arena_east(600))
                .until_effect(foe_t, Ef::INVOKER_TORNADO);
            assert_eq!(s.view(foe_t).hp, hp_t0);
            s.wait_effect_end(foe_t, Ef::INVOKER_TORNADO);
            s.advance(100.ms());
        })
        .damaged(foe_t)
        .by_ability(Ab::TORNADO)
        .total();
    assert_eq!(dmg_t, 267);

    // 2. EMP: waits 2.9s, burns 550 mana on 1000+ mana target, deals 241 dmg and restores ~137.5 mana.
    let (mut se, inv_e, foe_e) = invoker_l25(400);
    se.hero(foe_e)
        .item("item_soul_booster")
        .item("item_soul_booster")
        .item("item_soul_booster")
        .refresh();
    let foe_mp0 = se.view(foe_e).mana;
    assert!(foe_mp0 >= 1000);
    invoke_orbs(&mut se, inv_e, [W, W, W]);
    let m_e = se.checkpoint();
    se.hero(inv_e)
        .cast_on(Ab::EMP, arena_east(400))
        .until_cast()
        .set_pools(100, 0);
    se.advance(1.9.s());
    assert_eq!(se.view(foe_e).mana, foe_mp0, "EMP waits 2.9s");
    se.wait_until(1.5.s(), "EMP detonates", |s| {
        s.ability_damage_since(inv_e, m_e, Ab::EMP, foe_e) > 0
    });
    assert_eq!(se.ability_damage_since(inv_e, m_e, Ab::EMP, foe_e), 241);
    assert!(foe_mp0 - se.view(foe_e).mana >= 545 && se.view(inv_e).mana >= 135);

    // 3. Alacrity: +82 AS on self.
    let (mut sa, inv_a, _) = invoker_l25(600);
    invoke_orbs(&mut sa, inv_a, [W, W, E]);
    let as0 = sa.view(inv_a).attack_speed;
    sa.hero(inv_a)
        .cast_on(Ab::ALACRITY, inv_a)
        .until_effect(inv_a, Ef::ALACRITY);
    assert_eq!(sa.view(inv_a).attack_speed - as0, 82);
}

#[test]
fn invoker_chaos_meteor_ice_wall_and_deafening_blast_core_mechanics() {
    // 1. Chaos Meteor: falls 1.3s then rolls & burns.
    let (mut sm, inv_m, foe_m) = invoker_l25(400);
    invoke_orbs(&mut sm, inv_m, [E, E, W]);
    let hp_m0 = sm.view(foe_m).hp;
    sm.hero(inv_m)
        .cast_on(Ab::CHAOS_METEOR, arena_east(400))
        .until_cast();
    sm.advance(1.s());
    assert_eq!(sm.view(foe_m).hp, hp_m0);
    sm.advance(0.7.s());
    assert!(sm.view(foe_m).hp < hp_m0);
    sm.expect_effect(foe_m, Ef::CHAOS_METEOR_BURN);

    // 2. Ice Wall: slows + burns 25/beat.
    let (mut si, inv_i, foe_i) = invoker_l25(200);
    si.hero(inv_i).face_toward(arena_east(200));
    invoke_orbs(&mut si, inv_i, [Q, Q, E]);
    let iw_hits = si
        .measure(inv_i, |s| {
            s.hero(inv_i).cast(Ab::ICE_WALL).until_cast();
            s.advance(0.7.s());
        })
        .damaged(foe_i)
        .by_ability(Ab::ICE_WALL)
        .amounts();
    si.expect_effect(foe_i, Ef::ICE_WALL_SLOW);
    assert!(!iw_hits.is_empty() && iw_hits.iter().all(|&a| a == 25));

    // 3. Deafening Blast: 227 dmg + knockback + disarm.
    let (mut sd, inv_d, foe_d) = invoker_l25(400);
    let x0 = sd.view(foe_d).pos.x;
    invoke_orbs(&mut sd, inv_d, [Q, W, E]);
    let dmg_d = sd
        .measure(inv_d, |s| {
            s.hero(inv_d)
                .cast_on(Ab::DEAFENING_BLAST, arena_east(400))
                .until_cast();
            s.advance(0.7.s());
        })
        .damaged(foe_d)
        .by_ability(Ab::DEAFENING_BLAST)
        .total();
    assert_eq!(dmg_d, 227);
    sd.expect_effect(foe_d, Ef::DEAFENING_BLAST_DISARM);
    assert!(sd.view(foe_d).pos.x > x0);
}

#[test]
fn sun_strike_global_split_and_chasm_stone_aoe_widening() {
    // 1. Global Sun Strike splits 415 Pure across 2 heroes -> 207 each.
    let (mut s, [inv, f1, f2]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .level(25)
            .skills(&[(Q, 7), (W, 7), (E, 7)]),
        Seat::dire(HeroId::PUDGE).east(3000),
        Seat::dire(HeroId::SVEN).offset(3000, 50),
    ])
    .passive()
    .build();
    invoke_orbs(&mut s, inv, [E, E, E]);
    let log = s.measure(inv, |s| {
        s.hero(inv)
            .cast_on(Ab::SUN_STRIKE, arena_east(3000))
            .until_cast();
        s.advance(2.s());
    });
    assert_eq!(log.damaged(f1).by_ability(Ab::SUN_STRIKE).total(), 207);
    assert_eq!(log.damaged(f2).by_ability(Ab::SUN_STRIKE).total(), 207);

    // 2. Chasm Stone (+40 AoE) widens Sun Strike radius once (175 -> 215, +24 hull = 239).
    for (apart, struck) in [(219, true), (259, false)] {
        let (mut sw, iw, fw) = invoker_l25(1500);
        sw.hero(iw).item(ItemId::CHASM_STONE);
        let strike = arena_offset(0, 600);
        sw.hero(fw)
            .root_self(10.s())
            .at(strike + Vec2::from_ints(apart, 0));
        invoke_orbs(&mut sw, iw, [E, E, E]);
        let hp0 = sw.view(fw).hp;
        sw.hero(iw).cast_on(Ab::SUN_STRIKE, strike).until_cast();
        sw.advance(2.2.s());
        assert_eq!(sw.view(fw).hp < hp0, struck, "apart={apart}");
    }
}

#[test]
fn forge_spirit_replace_armor_melt_and_alacrity_parity() {
    let (mut s, inv, foe) = invoker_l25(400);
    invoke_orbs(&mut s, inv, [E, E, Q]);
    s.hero(inv).cast(Ab::FORGE_SPIRIT).until_cast();
    let spirits1 = s.wait_summons(inv, Ab::FORGE_SPIRIT, 2);
    assert_eq!(spirits1.len(), 2);

    // Recast replaces old spirits.
    s.hero(inv).refresh().cast(Ab::FORGE_SPIRIT).until_cast();
    s.advance(150.ms());
    let spirits2 = s.summons_of(inv);
    assert_eq!(spirits2.len(), 2);
    assert!(spirits1.iter().all(|old| !spirits2.contains(old)));

    // 1 attack from spirit 0 melts -1.4 armor.
    s.unit(spirits2[1]).disarm_self(10.s());
    let spirit = spirits2[0];
    let armor0 = s.view(foe).armor;
    s.unit(spirit).attack(foe).until_hit();
    s.unit(spirit).stop();
    s.wait_effect(foe, Ef::MELTING_STRIKE);
    assert_eq!(
        armor0 - s.view(foe).armor,
        Fixed::from_ratio(14, 10),
        "Melting Strike -1.4",
    );

    // Alacrity on Forged Spirit is legal on both client & server and adds +82 AS.
    invoke_orbs(&mut s, inv, [W, W, E]);
    let spirit_as0 = s.unit_view(spirit).attack_speed;
    let alac_order = Order::Cast {
        slot: s.view(inv).ability_slot(Ab::ALACRITY),
        target: Target::Unit(spirit.id()),
    };
    assert_eq!(s.assert_order_parity(inv, None, alac_order), Verdict::Legal);
    s.hero(inv).order(alac_order);
    s.advance(150.ms());
    assert_eq!(s.unit_view(spirit).attack_speed - spirit_as0, 82);
}

#[test]
fn invoker_scepter_and_shard_purchase_choice_validation_and_non_invoker_rejection() {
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
        option: 1,
    };
    let choose_sh1 = Order::ChooseUpgrade {
        upgrade: UpgradeKind::Shard,
        option: 1,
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

    // Buy Shard away from shop -> lands in bag unconsumed; 2nd Shard refused.
    s.hero(inv).buy(SHARD_ITEM);
    assert!(s.view(inv).has_item(SHARD_ITEM) && !s.player(inv).upgrades.unwrap().shard);
    assert_eq!(s.player(inv).upgrades.unwrap().shard_option, 0);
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

    // Scepter waits until chosen; invalid options 0 and 4 rejected.
    s.hero(inv).item(SCEPTER_ITEM);
    assert_eq!(s.player(inv).scepter_active, Some(false));
    assert_eq!(orb_rows(&s, inv), [(Some(7), 8); 3]);
    for bad in [0u8, 4] {
        s.hero(inv)
            .try_order(Order::ChooseUpgrade {
                upgrade: UpgradeKind::Scepter,
                option: bad,
            })
            .expect_rejected(RejectReason::InvalidUpgradeOption);
    }

    // Choosing Scepter 3 + Shard 3 is permanent.
    s.hero(inv)
        .choose_upgrade(UpgradeKind::Scepter, 3)
        .choose_upgrade(UpgradeKind::Shard, 3);
    let upg = s.player(inv).upgrades.unwrap();
    assert_eq!(s.player(inv).scepter_active, Some(true));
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

    // Non-Invoker hero (Meepo) has NoUpgradeToChoose even with Scepter & Shard.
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
fn invoker_scepter_drop_pickup_rebuy_and_respawn_preserve_choice_and_orbs() {
    let (mut s, inv, _) = invoker_l25(600);
    s.hero(inv)
        .item(SCEPTER_ITEM)
        .shard()
        .choose_upgrade(UpgradeKind::Scepter, 3)
        .choose_upgrade(UpgradeKind::Shard, 3);
    let choose_s1 = Order::ChooseUpgrade {
        upgrade: UpgradeKind::Scepter,
        option: 1,
    };

    // Drop removes Scepter effect while Shard stays; pickup restores option 3 without re-choice.
    s.hero(inv).drop_item(SCEPTER_ITEM, ARENA_WEST);
    s.advance(100.ms());
    assert_eq!(s.player(inv).scepter_active, Some(false));
    assert!(s.player(inv).upgrades.unwrap().shard);
    assert_eq!(orb_rows(&s, inv), [(Some(7), 8); 3]);

    let loot_id = s
        .view_of(inv)
        .loot
        .iter()
        .find(|l| l.item == SCEPTER_ITEM)
        .expect("dropped Scepter")
        .id;
    s.hero(inv).order(Order::Take {
        target: Target::Unit(loot_id),
    });
    s.wait_until(2.s(), "Invoker picks up Scepter", |s| {
        s.view(inv).has_item(SCEPTER_ITEM)
    });
    assert_eq!(s.player(inv).scepter_active, Some(true));
    assert_eq!(
        orb_rows(&s, inv),
        [(Some(7), 8), (Some(7), 8), (Some(8), 9)]
    );
    s.hero(inv)
        .try_order(choose_s1)
        .expect_rejected(RejectReason::NoUpgradeToChoose);

    // Dropping and receiving a brand-new Scepter restores choice immediately.
    s.hero(inv).drop_item(SCEPTER_ITEM, arena_east(120));
    s.advance(100.ms());
    assert_eq!(orb_rows(&s, inv), [(Some(7), 8); 3]);
    s.hero(inv).item(SCEPTER_ITEM);
    s.advance(100.ms());
    assert_eq!(s.player(inv).scepter_active, Some(true));
    assert_eq!(
        orb_rows(&s, inv),
        [(Some(7), 8), (Some(7), 8), (Some(8), 9)]
    );

    // Death and respawn preserve Scepter choice, orb attributes & instances.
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
    assert_eq!(s.player(inv).scepter_active, Some(true));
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
fn invoker_scepter_options_quas_ice_wall_wex_twisters_and_exort_cataclysm() {
    // Scepter Option 1 (Quas 8): +1 STR, 0.4s Invoke CD, Ice Wall roots after 2.5s.
    let (mut s1, inv1, foe1) = invoker_l25(200);
    s1.hero(inv1).cast(Q).until_cast();
    let str0 = s1.view(inv1).attributes.strength;
    s1.hero(inv1)
        .scepter()
        .choose_upgrade(UpgradeKind::Scepter, 1);
    assert_eq!(s1.view(inv1).attributes.strength - str0, Fixed::from_int(1));
    invoke_orbs(&mut s1, inv1, [Q, W, E]);
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s1.view(inv1).ability_cooldown_remaining(Ab::INVOKE),
        0.4.s(),
        "22 orb levels Invoke CD = 0.4s"
    );
    s1.hero(inv1).face_toward(arena_east(200));
    s1.hero(foe1).root_self(0.1.s()).at(arena_east(200));
    s1.advance(150.ms());
    invoke_orbs(&mut s1, inv1, [Q, Q, E]);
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
    invoke_orbs(&mut s2, inv2, [W, W, Q]);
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
    invoke_orbs(&mut s3, inv3, [E, E, E]);
    let m3 = s3.checkpoint();
    s3.hero(inv3).cast_on(Ab::SUN_STRIKE, inv3).until_cast();
    // On the 30 Hz tick grid the duration is exact.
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
fn invoker_shard_options_ghost_walk_emp_drag_and_sun_strike_spirit() {
    // Shard Option 1: Ghost Walk chills nearby enemies with Ice Wall slow & damage.
    let (mut sh1, inv1, foe1) = invoker_l25(300);
    sh1.hero(inv1).shard().choose_upgrade(UpgradeKind::Shard, 1);
    invoke_orbs(&mut sh1, inv1, [Q, Q, W]);
    let hp1 = sh1.view(foe1).hp;
    sh1.hero(inv1).cast(Ab::GHOST_WALK).until_cast();
    sh1.advance(1.4.s());
    sh1.expect_effect(foe1, Ef::ICE_WALL_SLOW);
    assert!(sh1.view(foe1).hp < hp1);

    // Shard Option 2: EMP pulls enemies toward center and deals 90% burn damage (>300 vs base 241).
    let (mut sh2, inv2, foe2) = invoker_l25(400);
    sh2.hero(inv2).shard().choose_upgrade(UpgradeKind::Shard, 2);
    sh2.hero(foe2)
        .item("item_soul_booster")
        .item("item_soul_booster")
        .item("item_soul_booster")
        .refresh();
    invoke_orbs(&mut sh2, inv2, [W, W, W]);
    let x_before = sh2.view(foe2).pos.x;
    let m2 = sh2.checkpoint();
    sh2.hero(inv2)
        .cast_on(Ab::EMP, arena_east(700))
        .until_cast();
    sh2.advance(1.2.s());
    assert!(sh2.view(foe2).pos.x > x_before);
    sh2.advance(2.2.s());
    assert!(sh2.ability_damage_since(inv2, m2, Ab::EMP, foe2) > 300);

    // Shard Option 3: Sun Strike spawns a Forged Spirit on hero hit.
    let (mut sh3, inv3, _) = invoker_l25(1200);
    sh3.hero(inv3).shard().choose_upgrade(UpgradeKind::Shard, 3);
    invoke_orbs(&mut sh3, inv3, [E, E, E]);
    sh3.hero(inv3)
        .cast_on(Ab::SUN_STRIKE, arena_east(1200))
        .until_cast();
    sh3.advance(2.2.s());
    assert_eq!(sh3.summons_of(inv3).len(), 1);
}

#[test]
fn invoker_l15_cold_snap_cd_l20_double_orbs_and_l25_meteor_blast_talents() {
    // L20R doubles orb instances (even for orbs pressed BEFORE learning talent).
    let regen_with_talent = |talent_first: bool| {
        let (mut s, inv, _) = invoker_l25(500);
        s.advance(50.ms());
        let base_regen = s.view(inv).hp_regen;
        if talent_first {
            s.hero(inv).talent(TalentSlot(5));
        }
        for _ in 0..3 {
            s.hero(inv).cast(Q).until_cast();
        }
        s.advance(50.ms());
        let once = s.view(inv).hp_regen - base_regen;
        if !talent_first {
            s.hero(inv).talent(TalentSlot(5));
            s.advance(50.ms());
        }
        (once, s.view(inv).hp_regen - base_regen)
    };
    let ((untalented, late), (_, early)) = (regen_with_talent(false), regen_with_talent(true));
    // Three Quas orbs grant 21 HP/s. Truncate per frame before projecting the rate.
    let rate = Fixed::from_ratio(21, 30).mul_ratio(30, 1);
    assert_eq!(untalented, rate, "3x Quas 7 = +21 HP/s");
    assert_eq!(late - untalented, rate, "L20R doubles Quas");
    assert_eq!(late, early);

    // L15L -6s Cold Snap CD (19s -> 13s), L25 3-Meteor fan, and L25 radial Deafening Blast.
    let (mut s, [inv, f_front, f_behind, f_side]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .level(30)
            .skills(&[(Q, 7), (W, 7), (E, 7)])
            .talent(TalentSlot(2))
            .talent(TalentSlot(6))
            .talent(TalentSlot(7)),
        Seat::dire(HeroId::PUDGE).east(120),
        Seat::dire(HeroId::LION).east(-200),
        Seat::dire(HeroId::SVEN).offset(500, 350),
    ])
    .passive()
    .build();
    invoke_orbs(&mut s, inv, [Q, Q, Q]);
    s.hero(inv).cast_on(Ab::COLD_SNAP, f_front).until_cast();
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(inv).ability_cooldown_remaining(Ab::COLD_SNAP),
        13.s(),
        "L15L -6s Cold Snap CD = 13s"
    );

    invoke_orbs(&mut s, inv, [E, E, W]);
    s.hero(inv)
        .cast_on(Ab::CHAOS_METEOR, arena_east(500))
        .until_cast();
    s.advance(2.s());
    s.expect_effect(f_side, Ef::CHAOS_METEOR_BURN);

    invoke_orbs(&mut s, inv, [Q, W, E]);
    let blast_hits = s
        .measure(inv, |s| {
            s.hero(inv)
                .cast_on(Ab::DEAFENING_BLAST, arena_east(120))
                .until_cast();
            s.advance(1.s());
        })
        .damaged(f_front)
        .by_ability(Ab::DEAFENING_BLAST)
        .count();
    assert_eq!(
        blast_hits, 1,
        "overlapping radial blasts share a single hit"
    );
    s.expect_effect(f_behind, Ef::DEAFENING_BLAST_DISARM);
}

#[test]
fn invoker_octarine_and_wtf_cooldown_scaling() {
    let (mut s, inv, _) = invoker_l25(1200);
    s.hero(inv)
        .item(ItemId::OCTARINE_CORE)
        .scepter()
        .choose_upgrade(UpgradeKind::Scepter, 3);
    invoke_orbs(&mut s, inv, [Q, W, E]);
    let cd_oct = s.view(inv).ability_cooldown_remaining(Ab::INVOKE);
    assert!(cd_oct > 0.ms() && cd_oct < 400.ms(), "got {cd_oct:?}");

    invoke_orbs(&mut s, inv, [E, E, E]);
    s.hero(inv).cast_on(Ab::SUN_STRIKE, inv).until_cast();
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(inv).ability_cooldown_remaining(Ab::SUN_STRIKE),
        72.s(),
        "Octarine Cataclysm CD = 72s"
    );
    s.wtf(true);
    for orb in [Q, Q, Q] {
        s.hero(inv).cast(orb).until_cast();
    }
    s.hero(inv).cast(Ab::INVOKE).until_cast();
    assert!(s.view(inv).ability_ready(Ab::INVOKE));
}

#[test]
fn invoker_ability_draft_and_rubick_spell_steal_orb_snapshot() {
    // 1. Ability Draft: drafted Quas + Invoke works on Axe and casts Cold Snap.
    let kits = vec![
        DraftedKit::from_picks(
            SlotId(0),
            [Q, Ab::BERSERKERS_CALL, Ab::BATTLE_HUNGER],
            Ab::INVOKE,
        ),
        DraftedKit::from_picks(
            SlotId(1),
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

    // 2. Rubick Spell Steal snapshots donor's orb levels at cast time (Exort 1 = 175 Pure, not Exort 7 = 415).
    let (mut sr, [inv_r, rubick]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER).level(25).learn(E, 1),
        Seat::dire(HeroId::RUBICK)
            .east(900)
            .level(18)
            .learn(Ab::SPELL_STEAL, 3),
    ])
    .passive()
    .build();
    invoke_orbs(&mut sr, inv_r, [E, E, E]);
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
}

#[test]
fn invoker_shard_ghost_walk_damages_enemy_hero_not_lane_creeps() {
    let (mut s, [inv, axe]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER).level(25).max_abilities().shard(),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .build();
    s.hero(inv)
        .choose_upgrade(UpgradeKind::Shard, 1)
        .refresh_hero(true, true);
    invoke_orbs(&mut s, inv, [Q, Q, W]);
    let melee = s
        .spawn_wave_creeps_at(inv, true, arena_east(180))
        .into_iter()
        .find(|&c| s.unit_view(c).kind == UnitKind::CreepMelee)
        .expect("Dire melee creep");
    s.hero(inv).stun(melee, 3.s());
    let log = s.measure(inv, |s| {
        s.hero(inv).cast(Ab::GHOST_WALK).until_cast();
        s.advance(1.6.s());
    });
    log.damaged(axe).by_ability(Ab::GHOST_WALK).assert_any();
    assert_eq!(
        log.damaged_unit(melee.id())
            .by_ability(Ab::GHOST_WALK)
            .total(),
        0
    );
}

#[test]
fn invoker_forged_spirit_does_not_melt_neutral_ogre_armor() {
    let (mut s, [inv, _]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER).level(18).max_abilities(),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .with_spectator()
    .build();
    let (_ogre_h, ogre_pos) = s.spawn_camp_neutral(inv, NeutralKind::OgreMauler);
    s.hero(inv)
        .at(ogre_pos - Vec2::from_ints(250, 0))
        .root_self(10.s())
        .disarm_self(10.s());
    invoke_orbs(&mut s, inv, [E, E, Q]);
    s.hero(inv).cast(Ab::FORGE_SPIRIT).until_cast();
    let spirit = s.wait_summons(inv, Ab::FORGE_SPIRIT, 1)[0];
    let ogre_id = s
        .view_of(inv)
        .units
        .iter()
        .filter(|u| u.neutral_creep == Some(NeutralKind::OgreMauler.id()))
        .min_by_key(|u| u.pos.distance_squared(ogre_pos))
        .expect("Ogre Mauler")
        .id;
    let ogre0 = s.view_of(inv).unit(ogre_id).expect("Ogre Mauler");
    let (hp0, armor0) = (ogre0.hp, ogre0.armor);
    s.unit(spirit).order(Order::Attack {
        target: Target::Unit(ogre_id),
    });
    s.wait_until(2.5.s(), "Forged Spirit damages Ogre Mauler", |s| {
        s.view_of(inv).unit(ogre_id).is_some_and(|u| u.hp < hp0)
    });
    assert_eq!(s.view_of(inv).unit(ogre_id).unwrap().armor, armor0);
}

#[test]
fn invoker_cold_snap_requires_damage_above_the_ten_point_threshold() {
    let (mut s, [inv, axe]) = invoker_max(18, HeroId::AXE, 400);
    invoke_orbs(&mut s, inv, [Q, Q, Q]);
    s.hero(inv).cast_on(Ab::COLD_SNAP, axe).until_cast();
    s.advance(1.2.s());
    s.expect_effect(axe, Ef::COLD_SNAP);
    assert!(!s.view(axe).is_stunned());
    s.hero(inv).damage_on(axe, 10, DamageKind::Pure);
    assert!(!s.view(axe).is_stunned());
}

#[test]
fn invoker_sun_strike_grants_experience_for_remote_neutral_kills() {
    let (mut s, [inv, _]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER).level(18).max_abilities(),
        Seat::dire(HeroId::AXE).at(ARENA_EAST),
    ])
    .with_spectator()
    .passive()
    .build();
    invoke_orbs(&mut s, inv, [E, E, E]);

    let (kobold, target) = s.find_camp_neutral(inv, NeutralKind::Kobold);
    for other in s.find_units(inv, |u| {
        u.team == Team::Neutral && u.id != kobold.id() && u.pos.within(target, Fixed::from_int(300))
    }) {
        s.hero(inv).destroy(other);
    }
    let far_spot = if target.within(ARENA_WEST, rules::units(rules::XP_RADIUS + 300)) {
        Vec2::from_ints(14000, 14000)
    } else {
        ARENA_WEST
    };
    s.hero(inv).at(far_spot).hold();
    assert!(!target.within(s.view(inv).pos, rules::units(rules::XP_RADIUS)));

    let xp_before = s.player(inv).xp;
    s.hero(inv).cast_on(Ab::SUN_STRIKE, target).until_cast();
    s.advance(2.2.s());
    assert_eq!(s.player(inv).xp - xp_before, 18);
}

#[test]
fn invoker_scepter_ice_floe_accepts_vector_targeting() {
    let (mut s, [inv, _]) = invoker_max(30, HeroId::AXE, 400);
    s.hero(inv)
        .scepter()
        .choose_upgrade(UpgradeKind::Scepter, 1);
    invoke_orbs(&mut s, inv, [Q, Q, E]);

    let start = arena_east(450);
    let end = start + Vec2::from_ints(0, 300);
    let slot = s.view(inv).ability_slot(Ab::ICE_WALL);
    s.hero(inv)
        .try_order(Order::Cast {
            slot,
            target: Target::Vector { start, end },
        })
        .expect_accepted();
}

#[test]
fn invoker_tornado_deals_landing_damage_immediately_when_cyclone_is_dispelled_early() {
    let (mut s, [inv, axe, oracle]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER).level(30).max_abilities(),
        Seat::dire(HeroId::AXE).east(300),
        Seat::dire(HeroId::ORACLE)
            .offset(0, 1500)
            .level(18)
            .max_abilities(),
    ])
    .passive()
    .build();
    invoke_orbs(&mut s, inv, [W, W, Q]);

    let mark = s.checkpoint();
    let axe_pos = s.view(axe).pos;
    s.hero(inv)
        .cast_on(Ab::TORNADO, axe_pos)
        .until_effect(axe, Ef::INVOKER_TORNADO);
    s.advance(0.6.s());
    let lifted_pos = s.view(axe).pos;
    s.hero(oracle)
        .at(lifted_pos + Vec2::from_ints(0, 100))
        .hold()
        .cast_on(Ab::FORTUNES_END, oracle)
        .until_cast();
    s.advance(270.ms());
    s.hero(oracle).stop();
    s.wait_effect_end(axe, Ef::INVOKER_TORNADO);

    let dmg = s.ability_damage_since(inv, mark, Ab::TORNADO, axe);
    // Wex 8 adds 360 to Tornado’s base 50. The mitigated packet rounds up.
    assert_eq!(
        dmg,
        ((50 + 45 * 8) * (10000 - s.view(axe).magic_resist_bp()) + 9999) / 10000
    );
}

#[test]
fn invoker_scepter_tornado_twisters_deal_half_damage_to_creeps() {
    let (mut s, [inv, axe]) = invoker_max(30, HeroId::AXE, 1500);
    s.hero(inv)
        .scepter()
        .choose_upgrade(UpgradeKind::Scepter, 2);
    invoke_orbs(&mut s, inv, [W, W, Q]);

    s.hero(inv)
        .cast_on(Ab::TORNADO, arena_east(1200))
        .until_cast();
    s.advance(0.85.s());

    let twister_spot = arena_east(400);
    s.hero(axe).at(twister_spot).hold();
    let creep = s.spawn_wave_creep_at(inv, true, twister_spot);
    s.hero(inv).control(creep, ControlKind::Root, 5.s());
    s.advance(100.ms());

    let log = s.measure(inv, |s| s.advance(1.s()));
    let hero_dmg = log.damaged(axe).by_ability(Ab::TORNADO).total();
    let creep_dmg = log.damaged_unit(creep.id()).by_ability(Ab::TORNADO).total();
    assert!(hero_dmg > 0 && creep_dmg > 0 && creep_dmg < hero_dmg);
    // Wex 9 gives 130 DPS. 0.25s rounds up to eight frames. Truncate each raw
    // packet and halve for creeps before the wire rounds mitigated damage up.
    let raw = 130 * 8 / 30;
    let packet = (raw * (10000 - s.view(axe).magic_resist_bp()) + 9999) / 10000;
    assert_eq!((hero_dmg, creep_dmg), (4 * packet, 4 * (raw / 2)));
}

#[test]
fn invoker_chaos_meteor_burn_stacks_independently_on_each_contact_tick() {
    let (mut s, [inv, axe]) = invoker_max(30, HeroId::AXE, 300);
    s.hero(axe).level(30).max_abilities().item(ItemId::HEART);
    invoke_orbs(&mut s, inv, [E, E, W]);

    s.hero(inv)
        .control(axe, ControlKind::Root, 2.7.s())
        .cast_on(Ab::CHAOS_METEOR, arena_east(250))
        .until_cast();
    s.advance(2.s());
    s.expect_effect(axe, Ef::CHAOS_METEOR_BURN);

    s.hero(axe).at(arena_offset(0, 3000)).hold();
    let burn_hits = s
        .measure(inv, |s| s.advance(3.5.s()))
        .damaged(axe)
        .by_ability(Ab::CHAOS_METEOR)
        .count();
    assert_eq!(burn_hits, 6);
}

#[test]
fn invoker_emp_does_not_restore_mana_from_creeps() {
    let (mut s, [inv, axe]) = invoker_max(30, HeroId::AXE, 3000);
    invoke_orbs(&mut s, inv, [W, W, W]);

    s.create_creeps(axe, false, arena_east(300));
    s.advance(100.ms());
    let creep = s.require_unit(inv, |u| {
        u.team == Team::Dire && u.kind == UnitKind::CreepRanged
    });
    let creep_pos = s.unit_view(creep).pos;
    assert!(s.unit_view(creep).mana >= 300);
    s.hero(inv)
        .control(creep, ControlKind::Stun, 5.s())
        .cast_on(Ab::EMP, creep_pos)
        .until_cast();
    s.advance(2.5.s());
    s.hero(inv).set_pools(100, 1);
    let (mana_before, regen) = (s.view(inv).mana, s.view(inv).mana_regen.to_int());
    let emp_mana = s
        .measure(inv, |s| s.advance(0.85.s()))
        .heals()
        .on(inv)
        .by(Ab::EMP)
        .total_mana();
    assert!(s.try_unit_view(creep).map_or(0, |u| u.mana) < 50);
    assert_eq!(emp_mana, 0);
    assert!(s.view(inv).mana <= mana_before + regen + 5);
}

#[test]
fn invoker_shard_sun_strike_spawns_one_forged_spirit_even_when_hitting_two_heroes() {
    let (mut s, [inv, _, _]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER).level(30).max_abilities().shard(),
        Seat::dire(HeroId::AXE).at(ARENA_EAST),
        Seat::dire(HeroId::SVEN).at(ARENA_EAST + Vec2::from_ints(40, 0)),
    ])
    .passive()
    .build();
    s.hero(inv).choose_upgrade(UpgradeKind::Shard, 3);
    invoke_orbs(&mut s, inv, [E, E, E]);

    s.hero(inv).cast_on(Ab::SUN_STRIKE, ARENA_EAST).until_cast();
    s.advance(2.s());
    assert_eq!(
        s.find_units(inv, |u| {
            u.team == Team::Radiant && u.summoned_by == Some(Inflictor::Ability(Ab::FORGE_SPIRIT))
        })
        .len(),
        1
    );
}

#[test]
fn invoker_forged_spirit_melting_strike_caps_at_twenty_stacks_not_twenty_armor() {
    let (mut s, [inv, axe]) = invoker_max(30, HeroId::AXE, 400);
    s.hero(inv).talent(TalentSlot(4));
    s.hero(axe)
        .level(30)
        .max_abilities()
        .items(&[ItemId::HEART; 2])
        .refresh();
    invoke_orbs(&mut s, inv, [E, E, Q]);
    s.hero(inv).cast(Ab::FORGE_SPIRIT).until_cast();
    let spirits = s.wait_summons(inv, Ab::FORGE_SPIRIT, 1);
    s.hero(inv).at(arena_east(-1500)).hold();
    for spirit in spirits {
        s.unit(spirit).attack(axe);
    }
    for _ in 0..20 {
        s.advance(1.s());
        s.hero(axe).set_pools(100, 100);
    }
    assert_eq!(s.view(axe).effect_stacks(Ef::MELTING_STRIKE), Some(20));
}

#[test]
fn invoker_cold_snap_does_not_proc_through_debuff_immunity() {
    let (mut s, [inv, axe]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER).level(15).learn(Q, 7),
        Seat::dire(HeroId::AXE).east(250).level(15),
    ])
    .immortal_heroes(true)
    .build();
    invoke_orbs(&mut s, inv, [Q, Q, Q]);
    s.hero(inv)
        .cast_on(Ab::COLD_SNAP, axe)
        .until_effect(axe, Ef::COLD_SNAP);
    s.wait_status_end(axe, StatusFlags::STUNNED);

    s.hero(axe).spell_immune(10.s());
    s.expect_effect(axe, Ef::COLD_SNAP);

    let mark = s.checkpoint();
    s.hero(inv).attack(axe);
    let stop_at = s.game_time() + 1.2.s();
    let stunned = s.observe_until(
        "Invoker attacks Debuff Immune Axe with Cold Snap",
        |s| s.view(axe).is_stunned(),
        |s| s.game_time() >= stop_at,
    );
    assert!(
        !stunned,
        "Cold Snap must not freeze through Debuff Immunity"
    );
    s.events_for(axe)
        .since(mark)
        .damaged(axe)
        .by_ability(Ab::COLD_SNAP)
        .assert_none();
}

#[test]
fn invoker_gains_bonus_ability_points_at_levels_6_12_18() {
    let (mut s, [inv, _]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER).level(6),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();
    let (q, w) = (s.view(inv).ability_slot(Q), s.view(inv).ability_slot(W));
    let spent = [q, q, q, w, w, w, q]
        .into_iter()
        .filter(|&slot| s.hero(inv).try_order(Order::Learn { slot }).is_accepted())
        .count();
    assert_eq!(spent, 7);
}
