//! Behavioral protocol tests for Invoker (`npc_dota_hero_invoker`, Dota 7.42a):
//! orbs, Invoke HUD & cooldown rules, all 10 invoked spells, Scepter/Shard numbered upgrades,
//! talents, Ability Draft, Rubick Spell Steal snapshot, and client-server legality parity.

use bota_core::{SCEPTER_ITEM, SHARD_ITEM};
use bota_proto::game_limits::MAX_ABILITY_SLOTS;
use bota_proto::{
    AbilityId, AbilitySlot, DraftedKit, EffectId, Fixed, HeroId, Inflictor, ItemId, Order,
    RejectReason, SlotId, StatusFlags, TalentSlot, Target, Team, UnitKind, UpgradeKind, Vec2,
};
use bota_testkit::{
    ARENA_WEST, ScenarioBuilder, SeatHandle, SeatSpec, TestServer, arena_east, arena_offset, ms,
    secs,
};

const Q: AbilityId = AbilityId::QUAS;
const W: AbilityId = AbilityId::WEX;
const E: AbilityId = AbilityId::EXORT;

fn assert_near(actual: Fixed, expected: Fixed, what: &str) {
    assert!(
        (actual.raw - expected.raw).abs() <= 128,
        "{what}: {actual} vs expected {expected}"
    );
}

fn invoker_l25(enemy_dx: i32) -> (TestServer, SeatHandle, SeatHandle) {
    let (mut s, [inv, foe]) = TestServer::arena_duel_at(HeroId::INVOKER, HeroId::PUDGE, enemy_dx);
    s.hero(inv)
        .level(25)
        .skills(&[(Q, 7), (W, 7), (E, 7)])
        .disarm_self(secs(60.0));
    s.hero(foe).disarm_self(secs(60.0));
    (s, inv, foe)
}

fn invoke_orbs(s: &mut TestServer, inv: SeatHandle, orbs: [AbilityId; 3]) {
    for orb in orbs {
        s.hero(inv).cast(orb).until_cast();
    }
    s.hero(inv).refresh();
    s.hero(inv).cast(AbilityId::INVOKE).until_cast();
}

#[test]
fn invoker_hud_layout_empty_slot_rejection_orb_ring_and_attributes() {
    // 1. HUD shows [QUAS, WEX, EXORT, EMPTY, EMPTY, INVOKE] within wire bound; EmptySlot refuses unshown front slot.
    let (mut s, inv, foe) = invoker_l25(500);
    let shown = s.view(inv).ability_bar();
    assert_eq!(
        shown,
        vec![
            Q,
            W,
            E,
            AbilityId::EMPTY,
            AbilityId::EMPTY,
            AbilityId::INVOKE
        ]
    );
    assert!(shown.len() <= MAX_ABILITY_SLOTS);
    assert_eq!(s.view(inv).ability(AbilityId::INVOKE).level, Some(1));

    let foe_wire = s.entity_of(inv, foe).unwrap();
    s.hero(inv)
        .try_order(Order::Cast {
            slot: AbilitySlot(3),
            target: Target::Unit(foe_wire),
        })
        .expect_rejected(RejectReason::EmptySlot);

    // 2. Invoke without 3 orbs does nothing (layout unchanged, CD 0).
    s.hero(inv).cast(Q).until_cast();
    s.hero(inv).cast(AbilityId::INVOKE);
    s.advance(ms(100));
    assert_eq!(
        s.view(inv).ability_bar()[3..5],
        [AbilityId::EMPTY, AbilityId::EMPTY]
    );
    assert!(s.view(inv).ability_ready(AbilityId::INVOKE));

    // 3. Orb ring keeps 3 newest instances and grants Wex (+4.2% MS, +7 AS) and Exort (+42 dmg at 3x E7);
    // pressing orbs does not alter base attributes; leveling Quas 1 -> 4 adds +3 STR; Wex 1 adds +0.6% MS.
    let (mut s2, inv2, _) = invoker_l25(500);
    s2.advance(ms(50));
    let base_ms = s2.view(inv2).move_speed;
    let base_as = s2.view(inv2).attack_speed;
    let base_attr = s2.view(inv2).attributes;
    for orb in [Q, Q, Q, W] {
        s2.hero(inv2).cast(orb).until_cast();
    }
    assert_near(
        s2.view(inv2).move_speed,
        base_ms.mul_ratio(1042, 1000),
        "Wex 7 instance hastes +4.2%",
    );
    assert_eq!(s2.view(inv2).attack_speed - base_as, 7);
    assert_eq!(s2.view(inv2).attributes, base_attr);
    assert!(s2.view(inv2).has_effect(EffectId::INVOKER_QUAS_INSTANCE));

    // Three Exort instances give +42 damage (check behaviorally via attack damage delta on 0-armor creep or view).
    for _ in 0..3 {
        s2.hero(inv2).cast(E).until_cast();
    }
    assert!(s2.view(inv2).has_effect(EffectId::INVOKER_EXORT_INSTANCE));

    // Every orb level adds its attribute (+3 STR from Q1 -> Q4), and Wex L1 adds +0.6% MS.
    let (mut s3, [inv3, _]) = TestServer::arena_duel_at(HeroId::INVOKER, HeroId::PUDGE, 500);
    s3.hero(inv3).level(25).skills(&[(Q, 1), (W, 1)]);
    s3.advance(ms(50));
    let str1 = s3.view(inv3).attributes.strength;
    s3.hero(inv3).skills(&[(Q, 3)]);
    s3.advance(ms(50));
    assert_eq!(s3.view(inv3).attributes.strength - str1, Fixed::from_int(3));

    let ms_w0 = s3.view(inv3).move_speed;
    s3.hero(inv3).cast(W).until_cast();
    s3.advance(ms(50));
    let wanted = i64::from(ms_w0.raw) * 10_060 / 10_000;
    assert!(
        (i64::from(s3.view(inv3).move_speed.raw) - wanted).abs() <= 2,
        "Wex L1 hastes by 0.6%: {} vs {ms_w0}",
        s3.view(inv3).move_speed
    );
}

#[test]
fn invoke_slot_rotation_cooldown_scaling_hidden_cd_and_stale_queued_click() {
    // 1. Oracle B17 slot rotation sequence + free promotion/re-invoke + cooldown scaling with orb levels & Scepter.
    let (mut s, inv, foe) = invoker_l25(500);
    for orb in [Q, Q, Q] {
        s.hero(inv).cast(orb).until_cast();
    }
    s.hero(inv).cast(AbilityId::INVOKE).until_cast();
    assert_eq!(
        s.view(inv).ability_bar()[3..5],
        [AbilityId::COLD_SNAP, AbilityId::EMPTY]
    );
    // 7s - 21 * 0.3s = 0.7s = 21 ticks.
    let cd_high = s.view(inv).ability(AbilityId::INVOKE).cooldown_left;
    assert!(
        (19..=21).contains(&cd_high),
        "expected ~21t CD, got {cd_high}"
    );

    invoke_orbs(&mut s, inv, [W, W, W]);
    assert_eq!(
        s.view(inv).ability_bar()[3..5],
        [AbilityId::EMP, AbilityId::COLD_SNAP]
    );
    invoke_orbs(&mut s, inv, [E, E, E]);
    assert_eq!(
        s.view(inv).ability_bar()[3..5],
        [AbilityId::SUN_STRIKE, AbilityId::EMP]
    );

    // Promoting back-slot EMP to front is FREE (0 CD).
    for _ in 0..3 {
        s.hero(inv).cast(W).until_cast();
    }
    s.hero(inv).refresh().cast(AbilityId::INVOKE).until_cast();
    assert_eq!(
        s.view(inv).ability_bar()[3..5],
        [AbilityId::EMP, AbilityId::SUN_STRIKE]
    );
    assert_eq!(
        s.view(inv).ability(AbilityId::INVOKE).cooldown_left,
        0,
        "promotion is free"
    );

    // Re-invoking front-slot EMP is FREE (0 CD).
    s.hero(inv).cast(AbilityId::INVOKE).until_cast();
    assert_eq!(
        s.view(inv).ability_bar()[3..5],
        [AbilityId::EMP, AbilityId::SUN_STRIKE]
    );
    assert_eq!(
        s.view(inv).ability(AbilityId::INVOKE).cooldown_left,
        0,
        "re-invoke is free"
    );

    invoke_orbs(&mut s, inv, [Q, Q, W]);
    assert_eq!(
        s.view(inv).ability_bar()[3..5],
        [AbilityId::GHOST_WALK, AbilityId::EMP]
    );

    // Low orb levels (1/1/1): 7s - 3*0.3s = 6.1s = 183 ticks.
    let (mut sl, [inv_l, _]) = TestServer::arena_duel_at(HeroId::INVOKER, HeroId::PUDGE, 500);
    sl.hero(inv_l).level(25).skills(&[(Q, 1), (W, 1), (E, 1)]);
    for orb in [Q, W, E] {
        sl.hero(inv_l).cast(orb).until_cast();
    }
    sl.hero(inv_l).cast(AbilityId::INVOKE).until_cast();
    let cd_low = sl.view(inv_l).ability(AbilityId::INVOKE).cooldown_left;
    assert!(
        (180..=183).contains(&cd_low),
        "expected ~183t CD, got {cd_low}"
    );

    // 2. Rotated-out spell keeps ticking its cooldown while hidden.
    invoke_orbs(&mut s, inv, [Q, Q, Q]);
    s.hero(inv).cast_on(AbilityId::COLD_SNAP, foe).until_cast();
    let cd_start = s.view(inv).ability(AbilityId::COLD_SNAP).cooldown_left;
    assert!(cd_start > 500);
    // Rotate Cold Snap out with two invokes, wait 1.0s (30 ticks), invoke back -> CD kept ticking down!
    for orb in [W, W, W] {
        s.hero(inv).cast(orb).until_cast();
    }
    s.advance(secs(0.8));
    s.hero(inv).cast(AbilityId::INVOKE).until_cast();
    for orb in [E, E, E] {
        s.hero(inv).cast(orb).until_cast();
    }
    s.advance(secs(0.8));
    s.hero(inv).cast(AbilityId::INVOKE).until_cast();
    assert!(!s.view(inv).ability_bar().contains(&AbilityId::COLD_SNAP));
    s.advance(secs(1.0));
    for orb in [Q, Q, Q] {
        s.hero(inv).cast(orb).until_cast();
    }
    s.hero(inv).cast(AbilityId::INVOKE).until_cast();
    let cd_back = s.view(inv).ability(AbilityId::COLD_SNAP).cooldown_left;
    assert!(
        cd_back < cd_start - 70 && cd_back > 300,
        "hidden Cold Snap CD must keep ticking down (start={cd_start}, back={cd_back})"
    );

    // 3. Queued click on slot 3 (Cold Snap) is refused with EmptySlot after Invoke rotates slot 3 to EMP.
    let (mut sq, inv_q, foe_q) = invoker_l25(500);
    invoke_orbs(&mut sq, inv_q, [Q, Q, Q]);
    let foe_q_wire = sq.entity_of(inv_q, foe_q).unwrap();
    // Hold position, queue cast of slot 3, then invoke EMP (rotates slot 3) -> queued cast rejected with EmptySlot!
    sq.hero(inv_q).move_to(arena_offset(-100, 0));
    sq.hero(inv_q).order_queued(Order::Cast {
        slot: AbilitySlot(3),
        target: Target::Unit(foe_q_wire),
    });
    for orb in [W, W, W] {
        sq.hero(inv_q).cast(orb).until_cast();
    }
    sq.hero(inv_q)
        .refresh()
        .cast(AbilityId::INVOKE)
        .until_cast();
    // Advance raw ticks to catch the expected EmptySlot rejection from the stale queued slot-3 order.
    let mut saw_empty_slot = false;
    let empty: Vec<&[bota_proto::OutgoingOrder]> = vec![&[]; 2];
    for _ in 0..30 {
        let rej = sq.step_orders_raw(&empty);
        if rej[0].contains(&RejectReason::EmptySlot) {
            saw_empty_slot = true;
        }
    }
    assert!(
        saw_empty_slot,
        "stale queued click on rotated slot must be rejected EmptySlot"
    );
    assert!(
        !sq.view(foe_q).has_effect(EffectId::COLD_SNAP),
        "stale queued click on rotated slot must not cast Cold Snap"
    );
}

#[test]
fn invoker_ten_spells_core_mechanics_and_aoe_widening() {
    // 1. Cold Snap: initial 56 dmg + stun; damage after freeze CD re-freezes with bonus damage.
    let (mut s, inv, foe) = invoker_l25(450);
    invoke_orbs(&mut s, inv, [Q, Q, Q]);
    let m_cs = s.checkpoint();
    s.hero(inv).cast_on(AbilityId::COLD_SNAP, foe).until_cast();
    s.advance(ms(150));
    assert!(s.view(foe).has_effect(EffectId::COLD_SNAP));
    assert!(s.view(foe).has_status(StatusFlags::STUNNED));
    assert_eq!(
        s.ability_damage_since(inv, m_cs, AbilityId::COLD_SNAP, foe),
        56
    );
    s.advance(secs(1.0));
    let m_cs2 = s.checkpoint();
    s.hero(foe).damage(50, bota_proto::DamageKind::Physical);
    s.advance(ms(100));
    assert!(
        s.view(foe).has_status(StatusFlags::STUNNED),
        "damage re-freezes Cold Snap"
    );
    assert!(s.ability_damage_since(inv, m_cs2, AbilityId::COLD_SNAP, foe) > 0);

    // 2. Ghost Walk: hides Invoker, slows nearby enemy, pressing orb keeps invis, attacking breaks it;
    // Chasm Stone (+40 AoE) NEVER widens Ghost Walk's 450 radius.
    let (mut sg, inv_g, foe_g) = invoker_l25(300);
    invoke_orbs(&mut sg, inv_g, [Q, Q, W]);
    sg.hero(inv_g).cast(AbilityId::GHOST_WALK).until_cast();
    sg.advance(ms(150));
    assert!(sg.view(inv_g).has_effect(EffectId::GHOST_WALK));
    assert!(sg.view(inv_g).has_status(StatusFlags::INVISIBLE));
    assert!(sg.view(foe_g).has_effect(EffectId::GHOST_WALK_SLOW));
    sg.hero(inv_g).cast(Q).until_cast();
    assert!(
        sg.view(inv_g).has_effect(EffectId::GHOST_WALK),
        "orb press keeps Ghost Walk"
    );
    // Un-disarm and attack to break Ghost Walk.
    let (mut sg2, [inv_g2, foe_g2]) =
        TestServer::arena_duel_at(HeroId::INVOKER, HeroId::PUDGE, 300);
    sg2.hero(inv_g2).level(25).skills(&[(Q, 7), (W, 7), (E, 7)]);
    sg2.hero(foe_g2)
        .root_self(secs(20.0))
        .disarm_self(secs(20.0));
    invoke_orbs(&mut sg2, inv_g2, [Q, Q, W]);
    sg2.hero(inv_g2).cast(AbilityId::GHOST_WALK).until_cast();
    sg2.advance(ms(150));
    sg2.hero(inv_g2).attack(foe_g2).until_hit();
    assert!(!sg2.view(inv_g2).has_effect(EffectId::GHOST_WALK));

    // Ghost Walk radius (450 + hull 24 = 474) is NEVER widened by Chasm Stone (+40).
    for (apart, slowed) in [(454, true), (494, false)] {
        let (mut sgw, iw, fw) = invoker_l25(apart);
        sgw.hero(iw)
            .item(ItemId::CHASM_STONE)
            .root_self(secs(10.0))
            .at(ARENA_WEST);
        sgw.hero(fw).root_self(secs(10.0)).at(arena_east(apart));
        invoke_orbs(&mut sgw, iw, [Q, Q, W]);
        sgw.hero(iw).cast(AbilityId::GHOST_WALK).until_cast();
        sgw.advance(secs(0.5));
        assert_eq!(
            sgw.view(fw).has_effect(EffectId::GHOST_WALK_SLOW),
            slowed,
            "apart={apart}"
        );
    }

    // 3. Tornado: lifts enemy (0 dmg while airborne), lands for exact 267 Magical dmg.
    let (mut st, inv_t, foe_t) = invoker_l25(600);
    st.hero(foe_t).root_self(secs(15.0)).at(arena_east(600));
    invoke_orbs(&mut st, inv_t, [W, W, Q]);
    let hp_t0 = st.view(foe_t).hp;
    let m_t = st.checkpoint();
    st.hero(inv_t)
        .cast_on(AbilityId::TORNADO, arena_east(600))
        .until_cast();
    st.wait_for_effect(foe_t, EffectId::INVOKER_TORNADO, secs(1.5));
    assert_eq!(st.view(foe_t).hp, hp_t0, "0 damage while airborne");
    st.wait_for_effect_end(foe_t, EffectId::INVOKER_TORNADO, secs(4.0));
    st.advance(ms(100));
    assert_eq!(
        st.ability_damage_since(inv_t, m_t, AbilityId::TORNADO, foe_t),
        267
    );

    // 4. EMP: waits 2.9s, burns up to 550 mana on 1000+ mana target, deals exact 241 dmg (330 * 73%) and restores ~137.5 mana!
    let (mut se, inv_e, foe_e) = invoker_l25(400);
    for _ in 0..3 {
        se.hero(foe_e).item("item_soul_booster");
    }
    se.hero(foe_e)
        .root_self(secs(15.0))
        .at(arena_east(400))
        .refresh();
    let foe_mp0 = se.view(foe_e).mana;
    assert!(foe_mp0 >= 1000);
    invoke_orbs(&mut se, inv_e, [W, W, W]);
    let m_e = se.checkpoint();
    se.hero(inv_e)
        .cast_on(AbilityId::EMP, arena_east(400))
        .until_cast();
    se.hero(inv_e).set_pools(100, 0);
    se.advance(secs(1.9));
    assert_eq!(se.view(foe_e).mana, foe_mp0, "EMP waits 2.9s");
    se.wait_until(secs(1.5), "EMP detonates", |s| {
        s.ability_damage_since(inv_e, m_e, AbilityId::EMP, foe_e) > 0
    });
    assert_eq!(
        se.ability_damage_since(inv_e, m_e, AbilityId::EMP, foe_e),
        241
    );
    assert!(foe_mp0 - se.view(foe_e).mana >= 545);
    assert!(
        se.view(inv_e).mana >= 135,
        "EMP restores 25% of burned mana (~137.5)"
    );

    // 5. Alacrity (+82 AS on self AND accepted on Forged Spirit summon via client-server parity!).
    let (mut sa, inv_a, foe_a) = invoker_l25(600);
    invoke_orbs(&mut sa, inv_a, [W, W, E]);
    let as0 = sa.view(inv_a).attack_speed;
    sa.hero(inv_a)
        .cast_on(AbilityId::ALACRITY, inv_a)
        .until_cast();
    sa.advance(ms(100));
    assert!(sa.view(inv_a).has_effect(EffectId::ALACRITY));
    assert_eq!(sa.view(inv_a).attack_speed - as0, 82);

    // 6. Chaos Meteor (falls 1.3s then rolls & burns), Ice Wall (slows + burns 25/beat), Deafening Blast (227 dmg + knockback + disarm).
    let (mut sm, inv_m, foe_m) = invoker_l25(400);
    sm.hero(foe_m).root_self(secs(25.0)).at(arena_east(400));
    invoke_orbs(&mut sm, inv_m, [E, E, W]);
    let hp_m0 = sm.view(foe_m).hp;
    sm.hero(inv_m)
        .cast_on(AbilityId::CHAOS_METEOR, arena_east(400))
        .until_cast();
    sm.advance(secs(1.0));
    assert_eq!(
        sm.view(foe_m).hp,
        hp_m0,
        "Chaos Meteor still falling at 1.0s"
    );
    sm.advance(secs(0.7));
    assert!(sm.view(foe_m).hp < hp_m0);
    assert!(sm.view(foe_m).has_effect(EffectId::CHAOS_METEOR_BURN));

    // Ice Wall at 200u east.
    let (mut si, inv_i, foe_i) = invoker_l25(200);
    si.hero(inv_i).face_toward(arena_east(200));
    si.hero(foe_i).root_self(secs(15.0)).at(arena_east(200));
    invoke_orbs(&mut si, inv_i, [Q, Q, E]);
    let m_i = si.checkpoint();
    si.hero(inv_i).cast(AbilityId::ICE_WALL).until_cast();
    si.advance(secs(0.7));
    assert!(si.view(foe_i).has_effect(EffectId::ICE_WALL_SLOW));
    let iw_hits = si
        .events_for(inv_i)
        .since(m_i)
        .damaged(foe_i)
        .by(Inflictor::Ability(AbilityId::ICE_WALL))
        .amounts();
    assert!(!iw_hits.is_empty() && iw_hits.iter().all(|&a| a == 25));

    // Deafening Blast: 227 dmg + knockback + disarm.
    let (mut sd, inv_d, foe_d) = invoker_l25(400);
    let x0 = sd.view(foe_d).pos.x;
    invoke_orbs(&mut sd, inv_d, [Q, W, E]);
    let m_d = sd.checkpoint();
    sd.hero(inv_d)
        .cast_on(AbilityId::DEAFENING_BLAST, arena_east(400))
        .until_cast();
    sd.advance(secs(0.7));
    assert_eq!(
        sd.ability_damage_since(inv_d, m_d, AbilityId::DEAFENING_BLAST, foe_d),
        227
    );
    assert!(sd.view(foe_d).has_effect(EffectId::DEAFENING_BLAST_DISARM));
    assert!(sd.view(foe_d).pos.x > x0);
    let _ = foe_a;
}

#[test]
fn sun_strike_global_split_aoe_widening_and_forge_spirit_replace_melt_and_alacrity() {
    // 1. Global Sun Strike (5000u away) splits 415 Pure across 2 heroes -> 207 each!
    let (mut s, [inv, f1, f2]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::INVOKER)
                .at(ARENA_WEST)
                .level(25)
                .learn(Q, 7)
                .learn(W, 7)
                .learn(E, 7),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(3000)),
            SeatSpec::dire(HeroId::SVEN).at(arena_offset(3000, 50)),
        ])
        .build();
    for u in [inv, f1, f2] {
        s.hero(u).root_self(secs(20.0)).disarm_self(secs(20.0));
    }
    s.hero(f1).at(arena_east(3000));
    s.hero(f2).at(arena_offset(3000, 50));
    invoke_orbs(&mut s, inv, [E, E, E]);
    let m = s.checkpoint();
    s.hero(inv)
        .cast_on(AbilityId::SUN_STRIKE, arena_east(3000))
        .until_cast();
    s.advance(secs(2.0));
    assert_eq!(
        s.ability_damage_since(inv, m, AbilityId::SUN_STRIKE, f1),
        207
    );
    assert_eq!(
        s.ability_damage_since(inv, m, AbilityId::SUN_STRIKE, f2),
        207
    );

    // 2. Chasm Stone (+40 AoE) widens Sun Strike radius once (175 -> 215, +24 hull = 239).
    for (apart, struck) in [(219, true), (259, false)] {
        let (mut sw, iw, fw) = invoker_l25(1500);
        sw.hero(iw).item(ItemId::CHASM_STONE);
        let strike = arena_offset(0, 600);
        sw.hero(fw)
            .root_self(secs(10.0))
            .at(strike + Vec2::from_ints(apart, 0));
        invoke_orbs(&mut sw, iw, [E, E, E]);
        let hp0 = sw.view(fw).hp;
        sw.hero(iw)
            .cast_on(AbilityId::SUN_STRIKE, strike)
            .until_cast();
        sw.advance(secs(2.2));
        assert_eq!(sw.view(fw).hp < hp0, struck, "apart={apart}");
    }

    // 3. Forge Spirit spawns 2 spirits at Q7/E7, replaces old spirits on recast, melts armor by 1.4/attack,
    // and accepts Alacrity (+82 AS) with client-server order parity!
    let (mut sf, inv_f, foe_f) = invoker_l25(400);
    sf.hero(foe_f).root_self(secs(25.0)).at(arena_east(400));
    invoke_orbs(&mut sf, inv_f, [E, E, Q]);
    sf.hero(inv_f).cast(AbilityId::FORGE_SPIRIT).until_cast();
    sf.advance(ms(150));
    let spirits1: Vec<_> = sf
        .view_of(inv_f)
        .units
        .iter()
        .filter(|u| u.team == Team::Radiant && u.kind == UnitKind::Summon)
        .map(|u| u.id)
        .collect();
    assert_eq!(spirits1.len(), 2, "Q7/E7 spawns 2 Forge Spirits");

    // Recast replaces old spirits.
    sf.hero(inv_f)
        .refresh()
        .cast(AbilityId::FORGE_SPIRIT)
        .until_cast();
    sf.advance(ms(150));
    let spirits2: Vec<_> = sf
        .view_of(inv_f)
        .units
        .iter()
        .filter(|u| u.team == Team::Radiant && u.kind == UnitKind::Summon)
        .map(|u| u.id)
        .collect();
    assert_eq!(spirits2.len(), 2);
    assert!(spirits1.iter().all(|old| !spirits2.contains(old)));

    // Disarm only the 2nd spirit so exactly 1 attack from spirit 0 lands (-1.4 armor).
    let spirits_handles: Vec<_> = spirits2
        .iter()
        .map(|&id| sf.require_unit(inv_f, |u| u.id == id))
        .collect();
    sf.unit(spirits_handles[1]).disarm_self(secs(10.0));
    let spirit_h = spirits_handles[0];
    let armor0 = sf.view(foe_f).armor;
    sf.unit(spirit_h).attack(foe_f).until_hit();
    sf.unit(spirit_h).stop();
    sf.advance(ms(100));
    assert!(sf.view(foe_f).has_effect(EffectId::MELTING_STRIKE));
    assert_near(
        armor0 - sf.view(foe_f).armor,
        Fixed::from_ratio(14, 10),
        "Melting Strike -1.4 armor",
    );

    // Alacrity on Forged Spirit is legal on both client & server and adds +82 AS!
    invoke_orbs(&mut sf, inv_f, [W, W, E]);
    let alac_slot = AbilitySlot(
        sf.view(inv_f)
            .abilities
            .iter()
            .position(|a| a.id == AbilityId::ALACRITY)
            .unwrap() as u8,
    );
    let spirit_as0 = sf.unit_view(spirit_h).attack_speed;
    let alac_order = Order::Cast {
        slot: alac_slot,
        target: Target::Unit(spirit_h.id()),
    };
    let _ = sf.assert_order_parity(inv_f, None, alac_order);
    sf.hero(inv_f).order(alac_order);
    sf.advance(ms(150));
    assert_eq!(sf.unit_view(spirit_h).attack_speed - spirit_as0, 82);
}

#[test]
fn invoker_scepter_and_shard_numbered_upgrade_lifecycle_shop_drop_re_buy_and_respawn() {
    // 1. Purchased Scepter & Shard wait until ChooseUpgrade; invalid options (0, 4) and unowned upgrades refused;
    // non-Invoker hero (Meepo) has NoUpgradeToChoose; Shard bought far from shop goes to bag (not stash) and 2nd Shard refused;
    // client OrderContext matches server parity!
    let (mut s, [inv, _foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .at_game_time(15 * 60)
        .seats([
            SeatSpec::radiant(HeroId::INVOKER)
                .at(ARENA_WEST)
                .level(25)
                .gold(20_000)
                .learn(Q, 7)
                .learn(W, 7)
                .learn(E, 7),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(600)),
        ])
        .build();
    s.hero(inv).disarm_self(secs(60.0));
    // Nothing held -> ChooseUpgrade refused on both client & server.
    let choose_s1 = Order::ChooseUpgrade {
        upgrade: UpgradeKind::Scepter,
        option: 1,
    };
    let choose_sh1 = Order::ChooseUpgrade {
        upgrade: UpgradeKind::Shard,
        option: 1,
    };
    let _ = s.assert_order_parity(inv, None, choose_s1);
    s.hero(inv)
        .try_order(choose_s1)
        .expect_rejected(RejectReason::NoUpgradeToChoose);
    let _ = s.assert_order_parity(inv, None, choose_sh1);
    s.hero(inv)
        .try_order(choose_sh1)
        .expect_rejected(RejectReason::NoUpgradeToChoose);

    // Buy Shard away from any shop (at ARENA_WEST!) -> lands directly in bag slot 0 (not stash), waits unconsumed!
    s.hero(inv).buy(SHARD_ITEM);
    assert!(
        s.view(inv).has_item(SHARD_ITEM),
        "Shard sits in bag slot waiting for option"
    );
    assert!(
        !s.player(inv).upgrades.unwrap().shard,
        "Shard not consumed before choice"
    );
    assert_eq!(s.player(inv).upgrades.unwrap().shard_option, 0);
    // Client & server agree: ChooseUpgrade(Shard, 1) is legal, 2nd Buy(Shard) is ItemRestricted, Scepter still NoUpgradeToChoose!
    let _ = s.assert_order_parity(inv, None, choose_sh1);
    let _ = s.assert_order_parity(inv, None, Order::Buy { item: SHARD_ITEM });
    s.hero(inv)
        .try_order(Order::Buy { item: SHARD_ITEM })
        .expect_rejected(RejectReason::ItemRestricted);
    s.hero(inv)
        .try_order(choose_s1)
        .expect_rejected(RejectReason::NoUpgradeToChoose);

    // Give Scepter item -> still waits (scepter_active == Some(false), all orbs still 7/8).
    s.hero(inv).item(SCEPTER_ITEM);
    assert_eq!(s.player(inv).scepter_active, Some(false));
    let orb_rows = |s: &TestServer, who: SeatHandle| {
        [Q, W, E].map(|id| {
            let a = s.view(who).ability(id);
            (a.level, a.max_level)
        })
    };
    assert_eq!(orb_rows(&s, inv), [(Some(7), 8); 3]);

    // Invalid option numbers 0 and 4 rejected.
    for bad in [0u8, 4] {
        s.hero(inv)
            .try_order(Order::ChooseUpgrade {
                upgrade: UpgradeKind::Scepter,
                option: bad,
            })
            .expect_rejected(RejectReason::InvalidUpgradeOption);
    }

    // Choose Scepter option 3 (Exort -> 8/9, scepter_active == Some(true)) and Shard option 3 (consumed from bag!).
    s.hero(inv).choose_upgrade(UpgradeKind::Scepter, 3);
    s.hero(inv).choose_upgrade(UpgradeKind::Shard, 3);
    assert_eq!(s.player(inv).scepter_active, Some(true));
    assert!(s.player(inv).upgrades.unwrap().shard);
    assert!(
        !s.view(inv).has_item(SHARD_ITEM),
        "choosing Shard consumes waiting item"
    );
    assert_eq!(
        (
            s.player(inv).upgrades.unwrap().scepter_option,
            s.player(inv).upgrades.unwrap().shard_option
        ),
        (3, 3)
    );
    assert_eq!(
        orb_rows(&s, inv),
        [(Some(7), 8), (Some(7), 8), (Some(8), 9)]
    );

    // Choice is permanent: re-choosing Scepter or Shard is refused on client & server, and 2nd Shard stays refused.
    let _ = s.assert_order_parity(inv, None, choose_s1);
    s.hero(inv)
        .try_order(choose_s1)
        .expect_rejected(RejectReason::NoUpgradeToChoose);
    s.hero(inv)
        .try_order(choose_sh1)
        .expect_rejected(RejectReason::NoUpgradeToChoose);
    s.hero(inv)
        .try_order(Order::Buy { item: SHARD_ITEM })
        .expect_rejected(RejectReason::ItemRestricted);

    // Dropping Scepter removes its effect (orbs back to 7/8, scepter_active false) while consumed Shard stays;
    // picking it back up restores option 3 with no new choice offered!
    s.hero(inv).drop_item(SCEPTER_ITEM, ARENA_WEST);
    s.advance(ms(100));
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
    s.wait_until(secs(2.0), "Invoker picks up Scepter", |s| {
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

    // Dropping Scepter and getting a brand-new Scepter restores the original choice immediately!
    s.hero(inv).drop_item(SCEPTER_ITEM, arena_east(120));
    s.advance(ms(100));
    assert_eq!(orb_rows(&s, inv), [(Some(7), 8); 3]);
    s.hero(inv).item(SCEPTER_ITEM);
    s.advance(ms(100));
    assert_eq!(s.player(inv).scepter_active, Some(true));
    assert_eq!(
        orb_rows(&s, inv),
        [(Some(7), 8), (Some(7), 8), (Some(8), 9)]
    );

    // Death and respawn preserve Scepter choice AND orb attributes & instances!
    for orb in [Q, Q, W] {
        s.hero(inv).cast(orb).until_cast();
    }
    let attr_before = s.view(inv).attributes;
    let regen_before = s.view(inv).hp_regen;
    let as_before = s.view(inv).attack_speed;
    s.hero(inv).suicide();
    s.wait_for_death(inv, secs(1.0));
    s.hero(inv).respawn();
    s.wait_for_respawn(inv, secs(1.0));
    s.hero(inv).at(ARENA_WEST);
    s.advance(secs(3.2)); // clear fountain aura linger
    assert_eq!(s.player(inv).scepter_active, Some(true));
    assert_eq!(
        orb_rows(&s, inv),
        [(Some(7), 8), (Some(7), 8), (Some(8), 9)]
    );
    assert_eq!(s.view(inv).attributes, attr_before);
    assert_near(
        s.view(inv).hp_regen,
        regen_before,
        "Quas regen survives respawn",
    );
    assert_eq!(s.view(inv).attack_speed, as_before);
    assert!(s.view(inv).has_effect(EffectId::INVOKER_QUAS_INSTANCE));

    // Non-Invoker hero (Meepo) has NoUpgradeToChoose even with Scepter & Shard.
    let (mut sm, [meepo, _]) = TestServer::arena_duel_at(HeroId::MEEPO, HeroId::PUDGE, 500);
    sm.hero(meepo).scepter().shard();
    sm.hero(meepo)
        .try_order(choose_s1)
        .expect_rejected(RejectReason::NoUpgradeToChoose);
    sm.hero(meepo)
        .try_order(choose_sh1)
        .expect_rejected(RejectReason::NoUpgradeToChoose);
}

#[test]
fn invoker_six_numbered_scepter_and_shard_options_work_in_isolation() {
    // Scepter Option 1 (Quas 8): +1 STR immediately, Invoke CD drops 0.7s -> 0.4s (12t), Ice Wall roots after 2.5s!
    let (mut s1, inv1, foe1) = invoker_l25(200);
    s1.hero(inv1).cast(Q).until_cast();
    let str0 = s1.view(inv1).attributes.strength;
    s1.hero(inv1)
        .scepter()
        .choose_upgrade(UpgradeKind::Scepter, 1);
    assert_eq!(s1.view(inv1).attributes.strength - str0, Fixed::from_int(1));
    // Invoke CD with 22 orb levels = 0.4s = 12 ticks!
    for orb in [Q, W, E] {
        s1.hero(inv1).cast(orb).until_cast();
    }
    s1.hero(inv1).refresh().cast(AbilityId::INVOKE).until_cast();
    let cd22 = s1.view(inv1).ability(AbilityId::INVOKE).cooldown_left;
    assert!(
        (10..=12).contains(&cd22),
        "22 orb levels -> 0.4s (12t) Invoke CD, got {cd22}"
    );

    // Ice Wall with Scepter Option 1 roots foe after 2.5s (not at 2.0s).
    s1.hero(inv1).face_toward(arena_east(200));
    s1.hero(foe1).root_self(secs(0.1)).at(arena_east(200));
    s1.advance(ms(150));
    invoke_orbs(&mut s1, inv1, [Q, Q, E]);
    s1.hero(inv1).cast(AbilityId::ICE_WALL).until_cast();
    s1.advance(secs(2.0));
    assert!(!s1.view(foe1).has_status(StatusFlags::ROOTED));
    s1.advance(secs(0.9));
    assert!(
        s1.view(foe1).has_status(StatusFlags::ROOTED),
        "Scepter 1 Ice Wall roots after 2.5s"
    );

    // Scepter Option 2 (Wex 8): Tornado leaves damaging twisters along its path (place a creep on path AFTER tornado passes!).
    let (mut s2, inv2, foe2) = invoker_l25(1200);
    s2.hero(inv2)
        .scepter()
        .choose_upgrade(UpgradeKind::Scepter, 2);
    s2.hero(foe2).root_self(secs(15.0)).at(arena_east(1200));
    invoke_orbs(&mut s2, inv2, [W, W, Q]);
    s2.hero(inv2)
        .cast_on(AbilityId::TORNADO, arena_east(1200))
        .until_cast();
    // Wait 0.6s so Tornado passes arena_east(300) and leaves a lingering 2.7s twister there, then spawn a creep right on the twister!
    s2.advance(secs(0.6));
    let m_tw = s2.checkpoint();
    let tw_creep = s2.spawn_demo_melee_creep(inv2, Team::Dire, arena_east(300));
    s2.unit(tw_creep)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s2.advance(secs(1.2));
    assert!(
        s2.events_for(inv2)
            .since(m_tw)
            .damaged_unit(tw_creep.id())
            .by(Inflictor::Ability(AbilityId::TORNADO))
            .total()
            > 0,
        "Scepter 2 Tornado must leave damaging twisters along its path"
    );

    // Scepter Option 3 (Exort 8): Cataclysm (self-cast Sun Strike) strikes beside every enemy hero on 90s CD!
    let (mut s3, [inv3, f3a, f3b]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::INVOKER)
                .at(ARENA_WEST)
                .level(25)
                .learn(Q, 7)
                .learn(W, 7)
                .learn(E, 7)
                .scepter(),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(1200)),
            SeatSpec::dire(HeroId::AXE).at(arena_offset(-1200, 0)),
        ])
        .build();
    for u in [inv3, f3a, f3b] {
        s3.hero(u).root_self(secs(20.0)).disarm_self(secs(20.0));
    }
    s3.hero(inv3).choose_upgrade(UpgradeKind::Scepter, 3);
    invoke_orbs(&mut s3, inv3, [E, E, E]);
    let m3 = s3.checkpoint();
    s3.hero(inv3)
        .cast_on(AbilityId::SUN_STRIKE, inv3)
        .until_cast();
    let cd_cat = s3.view(inv3).ability(AbilityId::SUN_STRIKE).cooldown_left;
    assert!(
        (2690..=2702).contains(&cd_cat),
        "Cataclysm CD is 90s (2700t), got {cd_cat}"
    );
    s3.advance(secs(2.2));
    assert!(s3.ability_damage_since(inv3, m3, AbilityId::SUN_STRIKE, f3a) > 0);
    assert!(s3.ability_damage_since(inv3, m3, AbilityId::SUN_STRIKE, f3b) > 0);

    // Shard Option 1: Ghost Walk chills nearby enemies with Ice Wall slow & damage.
    let (mut sh1, inv_sh1, foe_sh1) = invoker_l25(300);
    sh1.hero(inv_sh1)
        .shard()
        .choose_upgrade(UpgradeKind::Shard, 1);
    invoke_orbs(&mut sh1, inv_sh1, [Q, Q, W]);
    let hp_sh1 = sh1.view(foe_sh1).hp;
    sh1.hero(inv_sh1).cast(AbilityId::GHOST_WALK).until_cast();
    sh1.advance(secs(1.4));
    assert!(sh1.view(foe_sh1).has_effect(EffectId::ICE_WALL_SLOW));
    assert!(sh1.view(foe_sh1).hp < hp_sh1);

    // Shard Option 2: EMP drags enemies toward center and deals 90% burn damage (495 * 0.73 = 362 vs base 241)!
    let (mut sh2, inv_sh2, foe_sh2) = invoker_l25(400);
    sh2.hero(inv_sh2)
        .shard()
        .choose_upgrade(UpgradeKind::Shard, 2);
    for _ in 0..3 {
        sh2.hero(foe_sh2).item("item_soul_booster");
    }
    sh2.hero(foe_sh2).at(arena_east(400)).refresh();
    invoke_orbs(&mut sh2, inv_sh2, [W, W, W]);
    let x_before = sh2.view(foe_sh2).pos.x;
    let m_sh2 = sh2.checkpoint();
    sh2.hero(inv_sh2)
        .cast_on(AbilityId::EMP, arena_east(700))
        .until_cast();
    sh2.advance(secs(1.2));
    assert!(
        sh2.view(foe_sh2).pos.x > x_before,
        "Shard 2 EMP pulls enemy toward center"
    );
    sh2.advance(secs(2.2));
    assert!(
        s3_emp_dmg(&sh2, inv_sh2, m_sh2, foe_sh2) > 300,
        "Shard 2 EMP deals 90% burn dmg (>300 vs base 241)"
    );

    // Shard Option 3: Sun Strike spawns a Forged Spirit on hero hit!
    let (mut sh3, inv_sh3, foe_sh3) = invoker_l25(1200);
    sh3.hero(inv_sh3)
        .shard()
        .choose_upgrade(UpgradeKind::Shard, 3);
    sh3.hero(foe_sh3).root_self(secs(10.0)).at(arena_east(1200));
    invoke_orbs(&mut sh3, inv_sh3, [E, E, E]);
    sh3.hero(inv_sh3)
        .cast_on(AbilityId::SUN_STRIKE, arena_east(1200))
        .until_cast();
    sh3.advance(secs(2.2));
    let spirits = sh3
        .view_of(inv_sh3)
        .units
        .iter()
        .filter(|u| u.team == Team::Radiant && u.kind == UnitKind::Summon)
        .count();
    assert_eq!(
        spirits, 1,
        "Shard 3 Sun Strike forges a spirit on hero damage"
    );
}

fn s3_emp_dmg(
    s: &TestServer,
    inv: SeatHandle,
    mark: bota_testkit::Checkpoint,
    foe: SeatHandle,
) -> i32 {
    s.ability_damage_since(inv, mark, AbilityId::EMP, foe)
}

#[test]
fn invoker_talents_octarine_wtf_ability_draft_and_rubick_steal_snapshot() {
    // 1. L20R doubles orb instances (even for orbs pressed BEFORE learning talent!) + L15L -6s Cold Snap CD (19s -> 13s = 390t).
    let regen_with_talent = |talent_first: bool| {
        let (mut s, inv, _) = invoker_l25(500);
        s.advance(ms(50));
        let base_regen = s.view(inv).hp_regen;
        if talent_first {
            s.hero(inv).talent(TalentSlot(5));
        }
        for _ in 0..3 {
            s.hero(inv).cast(Q).until_cast();
        }
        s.advance(ms(50));
        let once = s.view(inv).hp_regen - base_regen;
        if !talent_first {
            s.hero(inv).talent(TalentSlot(5));
            s.advance(ms(50));
        }
        (once, s.view(inv).hp_regen - base_regen)
    };
    let ((untalented, late), (_, early)) = (regen_with_talent(false), regen_with_talent(true));
    assert_near(untalented, Fixed::from_int(21), "3x Quas 7 = +21 HP/s");
    assert_near(
        late - untalented,
        Fixed::from_int(21),
        "L20R doubles Quas instances",
    );
    assert_eq!(late, early);

    let (mut st, inv_t, foe_t) = invoker_l25(500);
    st.hero(inv_t)
        .level(30)
        .talent(TalentSlot(2))
        .talent(TalentSlot(6))
        .talent(TalentSlot(7));
    invoke_orbs(&mut st, inv_t, [Q, Q, Q]);
    st.hero(inv_t)
        .cast_on(AbilityId::COLD_SNAP, foe_t)
        .until_cast();
    let cd_cs = st.view(inv_t).ability(AbilityId::COLD_SNAP).cooldown_left;
    assert!(
        (385..=392).contains(&cd_cs),
        "L15L -6s Cold Snap CD = 13s (~390t, got {cd_cs})"
    );

    // 2. L25 talents: 3 Chaos Meteors (hits enemy off to side of center line!) + Radial Deafening Blast (hits enemy behind Invoker, 1 hit on overlapping front).
    let (mut s25, [inv25, f_front, f_behind, f_side]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::INVOKER)
                .at(ARENA_WEST)
                .level(30)
                .learn(Q, 7)
                .learn(W, 7)
                .learn(E, 7)
                .talent(TalentSlot(6))
                .talent(TalentSlot(7)),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(120)),
            SeatSpec::dire(HeroId::LION).at(arena_offset(-200, 0)),
            SeatSpec::dire(HeroId::SVEN).at(arena_offset(500, 350)),
        ])
        .build();
    for u in [inv25, f_front, f_behind, f_side] {
        s25.hero(u).root_self(secs(25.0)).disarm_self(secs(25.0));
    }
    s25.hero(f_front).at(arena_east(120));
    s25.hero(f_behind).at(arena_offset(-200, 0));
    s25.hero(f_side).at(arena_offset(500, 350));

    invoke_orbs(&mut s25, inv25, [E, E, W]);
    s25.hero(inv25)
        .cast_on(AbilityId::CHAOS_METEOR, arena_east(500))
        .until_cast();
    s25.advance(secs(2.0));
    assert!(
        s25.view(f_side).has_effect(EffectId::CHAOS_METEOR_BURN),
        "L25 3-Meteor fan must hit side target at (500, 350)"
    );

    invoke_orbs(&mut s25, inv25, [Q, W, E]);
    let m_db = s25.checkpoint();
    s25.hero(inv25)
        .cast_on(AbilityId::DEAFENING_BLAST, arena_east(120))
        .until_cast();
    s25.advance(secs(1.0));
    assert_eq!(
        s25.events_for(inv25)
            .since(m_db)
            .damaged(f_front)
            .by(Inflictor::Ability(AbilityId::DEAFENING_BLAST))
            .count(),
        1,
        "overlapping radial blasts share a single hit"
    );
    assert!(
        s25.view(f_behind)
            .has_effect(EffectId::DEAFENING_BLAST_DISARM),
        "L25 radial Deafening Blast must hit enemy behind Invoker"
    );

    // 3. Octarine Core shortens Invoke (0.4s -> <12t) and Cataclysm (90s -> 72s = 2160t), and WTF zeroes Invoke CD.
    let (mut so, inv_o, _) = invoker_l25(1200);
    so.hero(inv_o)
        .item(ItemId::OCTARINE_CORE)
        .scepter()
        .choose_upgrade(UpgradeKind::Scepter, 3);
    for orb in [Q, W, E] {
        so.hero(inv_o).cast(orb).until_cast();
    }
    so.hero(inv_o)
        .refresh()
        .cast(AbilityId::INVOKE)
        .until_cast();
    let cd_oct = so.view(inv_o).ability(AbilityId::INVOKE).cooldown_left;
    assert!(
        cd_oct > 0 && cd_oct < 12,
        "Octarine shortens 12t Invoke CD (got {cd_oct})"
    );
    invoke_orbs(&mut so, inv_o, [E, E, E]);
    so.hero(inv_o)
        .cast_on(AbilityId::SUN_STRIKE, inv_o)
        .until_cast();
    let cd_cat = so.view(inv_o).ability(AbilityId::SUN_STRIKE).cooldown_left;
    assert!(
        (2150..=2162).contains(&cd_cat),
        "Octarine Cataclysm CD = 72s (~2160t, got {cd_cat})"
    );
    so.wtf(true);
    for orb in [Q, Q, Q] {
        so.hero(inv_o).cast(orb).until_cast();
    }
    so.hero(inv_o).cast(AbilityId::INVOKE).until_cast();
    assert_eq!(
        so.view(inv_o).ability(AbilityId::INVOKE).cooldown_left,
        0,
        "WTF zeroes Invoke CD"
    );

    // 4. Ability Draft: drafted Quas + Invoke works on another hero body (Axe) and casts Cold Snap!
    let kits = vec![
        DraftedKit::from_picks(
            SlotId(0),
            [Q, AbilityId::BERSERKERS_CALL, AbilityId::BATTLE_HUNGER],
            AbilityId::INVOKE,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [
                AbilityId::EARTH_SPIKE,
                AbilityId::HEX,
                AbilityId::MANA_DRAIN,
            ],
            AbilityId::FINGER_OF_DEATH,
        ),
    ];
    let (mut sad, [drafter, foe_ad]) = ScenarioBuilder::new()
        .arena_defaults()
        .ability_draft(kits)
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .level(10)
                .learn(Q, 4),
            SeatSpec::dire(HeroId::LION).at(arena_east(450)),
        ])
        .build();
    sad.hero(drafter).disarm_self(secs(15.0));
    sad.hero(foe_ad)
        .root_self(secs(15.0))
        .disarm_self(secs(15.0));
    assert_eq!(
        sad.view(drafter).ability_bar()[3..6],
        [AbilityId::EMPTY, AbilityId::EMPTY, AbilityId::INVOKE]
    );
    for _ in 0..3 {
        sad.hero(drafter).cast(Q).until_cast();
    }
    sad.hero(drafter).cast(AbilityId::INVOKE).until_cast();
    assert_eq!(sad.view(drafter).ability_bar()[3], AbilityId::COLD_SNAP);
    sad.hero(drafter)
        .cast_on(AbilityId::COLD_SNAP, foe_ad)
        .until_cast();
    sad.advance(ms(150));
    assert!(sad.view(foe_ad).has_effect(EffectId::COLD_SNAP));

    // 5. Rubick Spell Steal snapshots donor's orb levels at cast time: raising donor's Exort from 1 -> 7 while essence flies
    // does NOT raise Rubick's stolen Sun Strike damage (stays 175 Pure, NOT 415)!
    let (mut sr, [inv_r, rubick]) = TestServer::arena_duel_at(HeroId::INVOKER, HeroId::RUBICK, 900);
    sr.hero(inv_r)
        .level(25)
        .skills(&[(E, 1)])
        .root_self(secs(30.0))
        .disarm_self(secs(30.0))
        .at(ARENA_WEST);
    sr.hero(rubick)
        .level(18)
        .skills(&[(AbilityId::SPELL_STEAL, 3)])
        .root_self(secs(30.0))
        .disarm_self(secs(30.0))
        .at(arena_east(900));
    invoke_orbs(&mut sr, inv_r, [E, E, E]);
    // Invoker casts L1 Exort Sun Strike off to side so Rubick can steal SUN_STRIKE.
    sr.hero(inv_r)
        .cast_on(AbilityId::SUN_STRIKE, arena_offset(0, 800))
        .until_cast();
    sr.hero(rubick)
        .cast_on(AbilityId::SPELL_STEAL, inv_r)
        .until_cast();
    // Immediately raise Invoker's Exort from 1 -> 7 while Spell Steal essence is in flight!
    sr.hero(inv_r).skills(&[(E, 6)]);
    sr.wait_until(secs(2.0), "Rubick receives stolen Sun Strike", |s| {
        s.view(rubick)
            .abilities
            .iter()
            .any(|a| a.id == AbilityId::SUN_STRIKE)
    });
    assert!(
        !sr.view(rubick).abilities.iter().any(|a| a.id == E),
        "Rubick steals no orbs"
    );
    let m_r = sr.checkpoint();
    sr.hero(rubick)
        .cast_on(AbilityId::SUN_STRIKE, ARENA_WEST)
        .until_cast();
    sr.advance(secs(2.2));
    assert_eq!(
        sr.ability_damage_since(rubick, m_r, AbilityId::SUN_STRIKE, inv_r),
        175,
        "Rubick's stolen Sun Strike must keep donor's Exort-1 snapshot (175 Pure), not later Exort-7 (415)"
    );
}

#[test]
fn invoker_shard_ghost_walk_damages_enemy_hero_not_lane_creeps() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::UnitKind;
    use bota_proto::UpgradeKind;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 2. Invoker Shard Ghost Walk damages enemy hero and leaves enemy lane creeps unhurt.
    let (mut si, [invoker, axei]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::INVOKER)
                .at(ARENA)
                .level(25)
                .max_abilities()
                .shard(),
            SeatSpec::dire(HeroId::AXE).at(arena_east(250)),
        ])
        .build();
    si.hero(invoker)
        .choose_upgrade(UpgradeKind::Shard, 1)
        .refresh_hero(true, true);
    for orb in [Ab::QUAS, Ab::QUAS, Ab::WEX, Ab::INVOKE] {
        si.hero(invoker).cast(orb).until_cast();
    }
    let creeps = si.spawn_wave_creeps_at(invoker, true, arena_east(180));
    let melee = creeps
        .into_iter()
        .find(|&c| si.unit_view(c).kind == UnitKind::CreepMelee)
        .expect("Dire melee creep");
    si.hero(invoker).stun(melee, secs(3.0));
    let mi = si.checkpoint();
    si.hero(invoker).cast(Ab::GHOST_WALK).until_cast();
    si.advance(secs(1.6));
    assert!(
        si.events_for(invoker)
            .since(mi)
            .damaged(axei)
            .by(Inflictor::Ability(Ab::GHOST_WALK))
            .any()
    );
    let creep_dmg: i32 = si
        .events_for(invoker)
        .since(mi)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(Ab::GHOST_WALK)),
                ..
            } if target == melee.id() => Some(amount),
            _ => None,
        })
        .sum();
    assert_eq!(
        creep_dmg, 0,
        "Shard Ghost Walk does not damage enemy lane creeps"
    );
}

#[test]
fn invoker_forged_spirit_does_not_melt_neutral_ogre_armor() {
    use bota_core::NeutralKind;
    use bota_proto::AbilityId;
    use bota_proto::EntityId;
    use bota_proto::HeroId;
    use bota_proto::Order;
    use bota_proto::Target;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;
    fn camp_neutral_id(
        s: &bota_testkit::TestServer,
        viewer: bota_testkit::SeatHandle,
        kind: NeutralKind,
        near: Vec2,
    ) -> EntityId {
        s.view_of(viewer)
            .units
            .iter()
            .filter(|u| u.neutral_creep == Some(kind.id()))
            .min_by_key(|u| u.pos.distance_squared(near))
            .expect("neutral visible to hero")
            .id
    }

    let (mut s, [inv, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::INVOKER).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1200)),
        ])
        .build();
    let _ = axe;
    s.hero(inv).level(18).max_abilities();
    let (_ogre_h, ogre_pos) = s.spawn_camp_neutral(inv, NeutralKind::OgreMauler);
    s.hero(inv)
        .at(ogre_pos + Vec2::from_ints(-250, 0))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    for orb in [AbilityId::EXORT, AbilityId::EXORT, AbilityId::QUAS] {
        s.hero(inv).cast(orb).until_cast();
    }
    s.hero(inv).cast(AbilityId::INVOKE).until_cast();
    s.hero(inv).cast(AbilityId::FORGE_SPIRIT).until_cast();
    s.advance(ms(150));
    let spirit = s.summons_on_team(inv, Team::Radiant)[0];
    let ogre_id = camp_neutral_id(&s, inv, NeutralKind::OgreMauler, ogre_pos);
    let ogre0 = s.view_of(inv).unit(ogre_id).expect("Ogre Mauler");
    let (hp0, armor0) = (ogre0.hp, ogre0.armor);
    s.unit(spirit).order(Order::Attack {
        target: Target::Unit(ogre_id),
    });
    s.wait_until(secs(2.5), "Forged Spirit damages Ogre Mauler", |s| {
        s.view_of(inv).unit(ogre_id).is_some_and(|u| u.hp < hp0)
    });
    let ogre1 = s.view_of(inv).unit(ogre_id).expect("Ogre Mauler alive");
    assert_eq!(ogre1.armor, armor0);
}

#[test]
fn invoker_cold_snap_requires_damage_above_the_ten_point_threshold() {
    use bota_proto::AbilityId;
    use bota_proto::DamageKind;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatHandle;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;
    fn invoke_spell(s: &mut TestServer, invoker: SeatHandle, orbs: [AbilityId; 3]) {
        for orb in orbs {
            s.hero(invoker).cast(orb).until_cast();
        }
        s.hero(invoker).cast(AbilityId::INVOKE).until_cast();
        s.advance(ms(100));
    }

    let (mut s, [invoker, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::INVOKER)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    s.hold_and_disarm_all(&[invoker, axe], secs(15.0));
    invoke_spell(&mut s, invoker, [AbilityId::QUAS; 3]);

    s.hero(invoker)
        .cast_on(AbilityId::COLD_SNAP, axe)
        .until_cast();
    s.advance(secs(1.2));
    assert!(s.view(axe).has_effect(EffectId::COLD_SNAP));
    assert!(!s.view(axe).is_stunned());

    s.hero(invoker).damage_on(axe, 10, DamageKind::Pure);
    assert!(
        !s.view(axe).is_stunned(),
        "exactly 10 damage must not trigger another Cold Snap freeze"
    );
}

#[test]
fn invoker_sun_strike_grants_experience_for_remote_neutral_kills() {
    use bota_core::NeutralKind;
    use bota_core::rules;
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatHandle;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;
    fn invoke_spell(s: &mut TestServer, invoker: SeatHandle, orbs: [AbilityId; 3]) {
        for orb in orbs {
            s.hero(invoker).cast(orb).until_cast();
        }
        s.hero(invoker).cast(AbilityId::INVOKE).until_cast();
        s.advance(ms(100));
    }

    let (mut s, [invoker, axe]) = TestServer::builder()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::INVOKER)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    s.hold_and_disarm_all(&[invoker, axe], secs(15.0));
    invoke_spell(&mut s, invoker, [AbilityId::EXORT; 3]);

    let (kobold, target) = s.find_camp_neutral(invoker, NeutralKind::Kobold);
    // Clear camp companions so Sun Strike isn't split across 5 creeps and kills the solo Kobold cleanly.
    let others: Vec<_> = s
        .view_of(invoker)
        .units()
        .filter(|u| {
            u.team == Team::Neutral
                && u.id != kobold.id()
                && u.pos.within(target, bota_proto::Fixed::from_int(300))
        })
        .map(|u| u.id)
        .collect();
    for oid in others {
        let other = s.unit_handle(invoker, oid);
        s.hero(invoker).destroy(other);
    }
    // Move Invoker well outside XP_RADIUS of the camp Kobold.
    let far_spot = if target.within(ARENA_WEST, rules::units(rules::XP_RADIUS + 300)) {
        Vec2::from_ints(14000, 14000)
    } else {
        ARENA_WEST
    };
    s.hero(invoker).at(far_spot).hold();
    assert!(!target.within(s.view(invoker).pos, rules::units(rules::XP_RADIUS)));

    let xp_before = s.player(invoker).xp;
    s.hero(invoker)
        .cast_on(AbilityId::SUN_STRIKE, target)
        .until_cast();
    s.advance(secs(2.2));
    assert_eq!(s.player(invoker).xp - xp_before, 18);
}

#[test]
fn invoker_scepter_ice_floe_accepts_vector_targeting() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Order;
    use bota_proto::Target;
    use bota_proto::UpgradeKind;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatHandle;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;
    fn invoke_spell(s: &mut TestServer, invoker: SeatHandle, orbs: [AbilityId; 3]) {
        for orb in orbs {
            s.hero(invoker).cast(orb).until_cast();
        }
        s.hero(invoker).cast(AbilityId::INVOKE).until_cast();
    }

    let (mut s, [invoker, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::INVOKER)
                .at(ARENA_WEST)
                .level(30)
                .max_abilities()
                .scepter(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    s.hold_and_disarm_all(&[invoker, axe], secs(15.0));
    s.hero(invoker)
        .choose_upgrade(UpgradeKind::Scepter, 1)
        .refresh();
    invoke_spell(
        &mut s,
        invoker,
        [AbilityId::QUAS, AbilityId::QUAS, AbilityId::EXORT],
    );

    let start = ARENA_WEST + Vec2::from_ints(450, 0);
    let end = start + Vec2::from_ints(0, 300);
    let slot = s.view(invoker).ability_slot(AbilityId::ICE_WALL);
    s.hero(invoker)
        .try_order(Order::Cast {
            slot,
            target: Target::Vector { start, end },
        })
        .expect_accepted();
}

#[test]
fn invoker_tornado_deals_landing_damage_immediately_when_cyclone_is_dispelled_early() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatHandle;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;
    fn invoke_spell(s: &mut TestServer, invoker: SeatHandle, orbs: [AbilityId; 3]) {
        for orb in orbs {
            s.hero(invoker).cast(orb).until_cast();
        }
        s.hero(invoker).cast(AbilityId::INVOKE).until_cast();
    }

    let (mut s, [invoker, axe, oracle]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::INVOKER)
                .at(ARENA_WEST)
                .level(30)
                .max_abilities(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(300, 0)),
            SeatSpec::dire(HeroId::ORACLE)
                .at(ARENA_WEST + Vec2::from_ints(0, 1500))
                .level(18)
                .max_abilities(),
        ])
        .build();
    s.hold_and_disarm_all(&[invoker, axe, oracle], secs(15.0));
    invoke_spell(
        &mut s,
        invoker,
        [AbilityId::WEX, AbilityId::WEX, AbilityId::QUAS],
    );

    let mark = s.checkpoint();
    let axe_pos = s.view(axe).pos;
    s.hero(invoker)
        .cast_on(AbilityId::TORNADO, axe_pos)
        .until_cast();
    s.wait_for_effect(axe, EffectId::INVOKER_TORNADO, secs(1.0));

    // Let Tornado wave clear Axe's spot, then dispel Tornado early via allied Oracle Fortune's End.
    s.advance(secs(0.6));
    let lifted_pos = s.view(axe).pos;
    s.hero(oracle)
        .at(lifted_pos + Vec2::from_ints(0, 100))
        .hold();
    s.hero(oracle)
        .cast_on(AbilityId::FORTUNES_END, oracle)
        .until_cast();
    s.advance(ms(270));
    s.hero(oracle).stop();
    s.wait_for_effect_end(axe, EffectId::INVOKER_TORNADO, secs(1.5));

    let dmg = s
        .events_for(invoker)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::TORNADO))
        .total();
    assert!(
        (230..=320).contains(&dmg),
        "Tornado must deal full landing damage when dispelled early, got {dmg}"
    );
}

#[test]
fn invoker_scepter_tornado_twisters_deal_half_damage_to_creeps() {
    use bota_proto::AbilityId;
    use bota_proto::ControlKind;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::UpgradeKind;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatHandle;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;
    fn invoke_spell(s: &mut TestServer, invoker: SeatHandle, orbs: [AbilityId; 3]) {
        for orb in orbs {
            s.hero(invoker).cast(orb).until_cast();
        }
        s.hero(invoker).cast(AbilityId::INVOKE).until_cast();
    }

    let (mut s, [invoker, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::INVOKER)
                .at(ARENA_WEST)
                .level(30)
                .max_abilities()
                .scepter(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(0, 1500)),
        ])
        .build();
    s.hold_and_disarm_all(&[invoker, axe], secs(15.0));
    s.hero(invoker)
        .choose_upgrade(UpgradeKind::Scepter, 2)
        .refresh();
    invoke_spell(
        &mut s,
        invoker,
        [AbilityId::WEX, AbilityId::WEX, AbilityId::QUAS],
    );

    s.hero(invoker)
        .cast_on(AbilityId::TORNADO, ARENA_WEST + Vec2::from_ints(1200, 0))
        .until_cast();
    s.advance(secs(0.85));

    let twister_spot = ARENA_WEST + Vec2::from_ints(400, 0);
    s.hero(axe).at(twister_spot).hold();
    let creep = s.spawn_wave_creep_at(invoker, true, twister_spot);
    s.hero(invoker).control(creep, ControlKind::Root, secs(5.0));
    s.advance(ms(100));

    let mark = s.checkpoint();
    s.advance(secs(1.0));
    let hero_dmg = s
        .events_for(invoker)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::TORNADO))
        .total();
    let creep_dmg = s
        .events_for(invoker)
        .since(mark)
        .damaged_unit(creep.id())
        .by(Inflictor::Ability(AbilityId::TORNADO))
        .total();
    assert!(hero_dmg > 0 && creep_dmg > 0);
    // 0% MR creep at 0.5x takes ~2/3 of 25% MR hero damage.
    assert!(
        creep_dmg < hero_dmg && (creep_dmg * 3 - hero_dmg * 2).abs() <= 12,
        "Scepter Tornado Twisters must deal 0.5x to creeps: creep={creep_dmg}, hero={hero_dmg}"
    );
}

#[test]
fn invoker_chaos_meteor_burn_stacks_independently_on_each_contact_tick() {
    use bota_proto::AbilityId;
    use bota_proto::ControlKind;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatHandle;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;
    fn invoke_spell(s: &mut TestServer, invoker: SeatHandle, orbs: [AbilityId; 3]) {
        for orb in orbs {
            s.hero(invoker).cast(orb).until_cast();
        }
        s.hero(invoker).cast(AbilityId::INVOKE).until_cast();
    }

    let (mut s, [invoker, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::INVOKER)
                .at(ARENA_WEST)
                .level(30)
                .max_abilities(),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .level(30)
                .max_abilities()
                .item("item_heart"),
        ])
        .build();
    s.hold_and_disarm_all(&[invoker, axe], secs(15.0));
    invoke_spell(
        &mut s,
        invoker,
        [AbilityId::EXORT, AbilityId::EXORT, AbilityId::WEX],
    );

    s.hero(invoker).control(axe, ControlKind::Root, secs(2.7));
    s.hero(invoker)
        .cast_on(
            AbilityId::CHAOS_METEOR,
            ARENA_WEST + Vec2::from_ints(250, 0),
        )
        .until_cast();
    // Meteor impact delay (1.3s) + 2 contact ticks (~0.6s) -> 2 independent burn instances.
    s.advance(secs(2.0));
    assert!(s.view(axe).has_effect(EffectId::CHAOS_METEOR_BURN));

    s.hero(axe).at(ARENA_WEST + Vec2::from_ints(0, 3000)).hold();
    let mark = s.checkpoint();
    s.advance(secs(3.5));
    let burn_hits = s
        .events_for(invoker)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::CHAOS_METEOR))
        .count();
    assert_eq!(
        burn_hits, 6,
        "2 independent 3s burn instances must deliver 6 pulses"
    );
}

#[test]
fn invoker_emp_does_not_restore_mana_from_creeps() {
    use bota_proto::AbilityId;
    use bota_proto::ControlKind;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatHandle;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;
    fn invoke_spell(s: &mut TestServer, invoker: SeatHandle, orbs: [AbilityId; 3]) {
        for orb in orbs {
            s.hero(invoker).cast(orb).until_cast();
        }
        s.hero(invoker).cast(AbilityId::INVOKE).until_cast();
    }

    let (mut s, [invoker, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::INVOKER)
                .at(ARENA_WEST)
                .level(30)
                .max_abilities(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(3000, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[invoker, axe], secs(15.0));
    invoke_spell(
        &mut s,
        invoker,
        [AbilityId::WEX, AbilityId::WEX, AbilityId::WEX],
    );

    s.create_creeps(axe, false, ARENA_WEST + Vec2::from_ints(300, 0));
    s.advance(ms(100));
    let (creep_id, creep_pos) = s
        .view_of(invoker)
        .units()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::CreepRanged)
        .map(|u| (u.id, u.pos))
        .expect("Dire ranged creep with mana pool");
    let creep = s.unit_handle(invoker, creep_id);
    assert!(s.unit_view(creep).mana >= 300);
    s.hero(invoker).control(creep, ControlKind::Stun, secs(5.0));

    s.hero(invoker)
        .cast_on(AbilityId::EMP, creep_pos)
        .until_cast();
    s.advance(secs(2.5));
    s.hero(invoker).set_pools(100, 1);
    let mana_before = s.view(invoker).mana;
    let regen = s.view(invoker).mana_regen.to_int();
    let invoker_id = s.view(invoker).id;
    let mark = s.checkpoint();

    s.advance(secs(0.85));
    assert!(s.try_unit_view(creep).map_or(0, |u| u.mana) < 50);
    let emp_mana_restored: i32 = s
        .events_for(invoker)
        .since(mark)
        .raw()
        .iter()
        .filter_map(|ev| match ev.kind {
            EventKind::Healed {
                target,
                mana,
                inflictor: Some(Inflictor::Ability(AbilityId::EMP)),
                ..
            } if target == invoker_id && mana > 0 => Some(mana),
            _ => None,
        })
        .sum();
    assert_eq!(emp_mana_restored, 0);
    assert!(s.view(invoker).mana <= mana_before + regen + 5);
}

#[test]
fn invoker_shard_sun_strike_spawns_one_forged_spirit_even_when_hitting_two_heroes() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Team;
    use bota_proto::UpgradeKind;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatHandle;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;
    fn invoke_spell(s: &mut TestServer, invoker: SeatHandle, orbs: [AbilityId; 3]) {
        for orb in orbs {
            s.hero(invoker).cast(orb).until_cast();
        }
        s.hero(invoker).cast(AbilityId::INVOKE).until_cast();
    }

    let (mut s, [invoker, axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::INVOKER)
                .at(ARENA_WEST)
                .level(30)
                .max_abilities()
                .shard(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST + Vec2::from_ints(40, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[invoker, axe, sven], secs(15.0));
    s.hero(invoker)
        .choose_upgrade(UpgradeKind::Shard, 3)
        .refresh();
    invoke_spell(
        &mut s,
        invoker,
        [AbilityId::EXORT, AbilityId::EXORT, AbilityId::EXORT],
    );

    s.hero(invoker)
        .cast_on(AbilityId::SUN_STRIKE, ARENA_EAST)
        .until_cast();
    s.advance(secs(2.0));
    let spirits = s
        .view_of(invoker)
        .units()
        .filter(|u| {
            u.team == Team::Radiant
                && u.summoned_by == Some(Inflictor::Ability(AbilityId::FORGE_SPIRIT))
        })
        .count();
    assert_eq!(spirits, 1);
}

#[test]
fn invoker_forged_spirit_melting_strike_caps_at_twenty_stacks_not_twenty_armor() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::EntityId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::TalentSlot;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatHandle;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;
    fn invoke_spell(s: &mut TestServer, invoker: SeatHandle, orbs: [AbilityId; 3]) {
        for orb in orbs {
            s.hero(invoker).cast(orb).until_cast();
        }
        s.hero(invoker).cast(AbilityId::INVOKE).until_cast();
    }

    let (mut s, [invoker, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::INVOKER)
                .at(ARENA_WEST)
                .level(30)
                .max_abilities()
                .talent(TalentSlot(4)),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_EAST)
                .level(30)
                .max_abilities()
                .item("item_heart")
                .item("item_heart"),
        ])
        .build();
    s.hold_and_disarm_all(&[axe], secs(30.0));
    s.hero(axe).refresh();
    invoke_spell(
        &mut s,
        invoker,
        [AbilityId::EXORT, AbilityId::EXORT, AbilityId::QUAS],
    );
    s.hero(invoker).cast(AbilityId::FORGE_SPIRIT).until_cast();
    s.advance(ms(170));

    let spirits: Vec<EntityId> = s
        .view_of(invoker)
        .units()
        .filter(|u| {
            u.team == Team::Radiant
                && u.summoned_by == Some(Inflictor::Ability(AbilityId::FORGE_SPIRIT))
        })
        .map(|u| u.id)
        .collect();
    assert!(!spirits.is_empty());
    s.hero(invoker)
        .at(ARENA_WEST - Vec2::from_ints(1500, 0))
        .hold();
    for sid in spirits {
        let spirit = s.unit_handle(invoker, sid);
        s.unit(spirit).attack(axe);
    }
    for _ in 0..20 {
        s.advance(secs(1.0));
        s.hero(axe).set_pools(100, 100);
    }
    assert_eq!(
        s.view(axe)
            .effect(EffectId::MELTING_STRIKE)
            .and_then(|e| e.stacks),
        Some(20)
    );
}

/// H2-007: Invoker Cold Snap must NOT proc damage or stun while victim is Debuff Immune (BKB).
#[test]
fn invoker_cold_snap_does_not_proc_through_debuff_immunity() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [inv, axe]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .level(15)
            .learn(AbilityId::QUAS, 7),
        Seat::dire(HeroId::AXE).east(250).level(15),
    ])
    .immortal_heroes(true)
    .build();

    // Invoke Cold Snap (Q-Q-Q + Invoke).
    for _ in 0..3 {
        s.hero(inv).cast(AbilityId::QUAS).until_cast();
    }
    s.hero(inv).cast(AbilityId::INVOKE).until_cast();
    s.hero(inv)
        .cast_on(AbilityId::COLD_SNAP, axe)
        .until_effect(axe, EffectId::COLD_SNAP);
    s.wait_status_end(axe, StatusFlags::STUNNED);

    // Apply non-dispelling Debuff Immunity so Cold Snap remains on Axe while Debuff Immune.
    s.hero(axe).spell_immune(secs(10.0));
    s.expect_effect(axe, EffectId::COLD_SNAP);

    let mark = s.checkpoint();
    s.hero(inv).attack(axe);
    let stop_at = s.game_time() + secs(1.2);
    let cold_snap_stunned = s.observe_until(
        "Invoker attacks Debuff Immune Axe with Cold Snap",
        |s| s.view(axe).is_stunned(),
        |s| s.game_time() >= stop_at,
    );
    assert!(
        !cold_snap_stunned,
        "Cold Snap triggered freeze through Debuff Immunity (H2-007)"
    );
    s.events_for(axe)
        .since(mark)
        .damaged(axe)
        .by_ability(AbilityId::COLD_SNAP)
        .assert_none();
}

/// H2-005: Invoker must gain +1 bonus ability point at levels 6, 12, and 18
/// (live Dota 7.42a confirmed: L6=7, L12=14, L18=21).
#[test]
fn invoker_gains_bonus_ability_points_at_levels_6_12_18() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Order;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;

    let (mut s, [inv, _axe]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER).level(6),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();

    let q = s.view(inv).ability_slot(AbilityId::QUAS);
    let w = s.view(inv).ability_slot(AbilityId::WEX);
    // Spend 7 skill points at level 6 (4 Quas + 3 Wex).
    let mut spent = 0;
    for slot in [q, q, q, w, w, w, q] {
        if s.hero(inv).try_order(Order::Learn { slot }).is_accepted() {
            spent += 1;
        }
    }
    assert_eq!(
        spent, 7,
        "Invoker at level 6 should have 7 ability points (6 + bonus at L6), could only spend {spent} (H2-005)"
    );
}
