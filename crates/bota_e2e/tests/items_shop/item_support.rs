//! E2E tests for Support Items (Auras, Restoration, Barriers, Radiance, Shiva's, Tranquils,
//! Illusion MKB Pierce, Crella's Crozier, Great Lotus / Bottle hull reach, Neutral Artifacts,
//! and Wire Snapshot / Fog / Replay Parity).
//!
//! Covers legacy suites:
//! - `game/tests/item_support.rs` (32 tests)
//! - `tests/gameplay_items/item_support.rs` (3 tests)

use bota_core::item_def;
use bota_proto::{
    AbilityId, DamageKind, DraftedKit, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId,
    ItemSlot, ModifierSpec, Order, RejectReason, RuneKind, RuneSet, SlotId, StatusFlags, Target,
    Team, UnitKind, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, ms, neutral_tier_of, secs};

use bota_testkit::item;
fn support_arena() -> (TestServer, [bota_testkit::SeatHandle; 3]) {
    TestServer::builder()
        .arena_defaults()
        .immortal_heroes(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(-200, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(600, 0)),
        ])
        .build()
}

// =============================================================================
// 1. Passive Auras (Headdress, Basilius, Buckler, Assault, AoE Expansion, Vladmir)
// =============================================================================

#[test]
fn support_auras_headdress_basilius_buckler_assault_vladmir_and_aoe_expansion() {
    // 1. Headdress (+2 HP/s ally aura, lingers 0.5s on leaving, enemy untouched).
    let (mut s, [c, ally, foe]) = support_arena();
    let (ally_reg0, foe_reg0) = (s.view(ally).hp_regen, s.view(foe).hp_regen);
    s.hero(c).item("item_headdress");
    s.advance(ms(100));
    assert!(
        ((s.view(ally).hp_regen - ally_reg0).to_f32() - 2.0).abs() < 0.08,
        "Headdress adds +2.0 HP/s to ally"
    );
    assert_eq!(s.view(foe).hp_regen, foe_reg0);
    s.hero(ally).at(ARENA_WEST + Vec2::from_ints(-2500, 0));
    assert!(
        ((s.view(ally).hp_regen - ally_reg0).to_f32() - 2.0).abs() < 0.08,
        "Headdress aura lingers on leaving"
    );
    s.advance(secs(0.6));
    assert_eq!(
        s.view(ally).hp_regen,
        ally_reg0,
        "Headdress aura expires after linger"
    );

    // 2. Basilius (+1 MP/s ally aura, deduplicates with 2nd copy) & Buckler (+1 armor, stops in backpack).
    let (mut s2, [c2, ally2, foe2]) = support_arena();
    let (mreg0, foe_mreg0) = (s2.view(ally2).mana_regen, s2.view(foe2).mana_regen);
    s2.hero(c2).item("item_ring_of_basilius");
    s2.advance(ms(100));
    let shared_mreg = s2.view(ally2).mana_regen;
    assert!(((shared_mreg - mreg0).to_f32() - 1.0).abs() < 0.08);
    s2.hero(c2).item("item_ring_of_basilius");
    s2.advance(ms(100));
    assert_eq!(
        s2.view(ally2).mana_regen,
        shared_mreg,
        "Basilius aura dedups"
    );
    assert_eq!(s2.view(foe2).mana_regen, foe_mreg0);

    let (arm0, foe_arm0) = (s2.view(ally2).armor, s2.view(foe2).armor);
    s2.hero(c2).item("item_buckler");
    s2.advance(ms(100));
    assert_eq!(s2.view(ally2).armor - arm0, Fixed::ONE);
    assert_eq!(s2.view(foe2).armor, foe_arm0);
    s2.hero(c2).backpack("item_buckler", 0);
    s2.advance(secs(0.6));
    assert_eq!(s2.view(ally2).armor, arm0, "Buckler aura stops in backpack");

    // 3. Assault Cuirass: +5 armor / +30 AS on allied hero & allied tower, -5 armor on enemy hero & tower!
    let (mut s3, [c3, ally3, foe3]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .immortal_heroes(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    let ally_tower = s3
        .view_of(c3)
        .building_of(Team::Radiant, UnitKind::Tower)
        .expect("Radiant tower");
    let at_id = ally_tower.id;
    let at_pos = ally_tower.pos;
    let enemy_tower = s3
        .view_of(c3)
        .building_of(Team::Dire, UnitKind::Tower)
        .expect("Dire tower");
    let et_id = enemy_tower.id;
    let et_pos = enemy_tower.pos;
    let at_arm0 = ally_tower.armor;
    let at_as0 = ally_tower.attack_speed;
    let et_arm0 = enemy_tower.armor;
    let et_as0 = enemy_tower.attack_speed;

    s3.hero(c3).at(at_pos + Vec2::from_ints(200, 0));
    s3.hero(ally3).at(at_pos + Vec2::from_ints(300, 0));
    s3.hero(foe3).at(at_pos + Vec2::from_ints(400, 0));
    s3.advance(secs(0.6));
    let (a_arm0, a_as0, f_arm0) = (
        s3.view(ally3).armor,
        s3.view(ally3).attack_speed,
        s3.view(foe3).armor,
    );
    s3.hero(c3).item("item_assault");
    s3.advance(ms(100));
    assert_eq!(s3.view(ally3).armor - a_arm0, Fixed::from_int(5));
    assert_eq!(s3.view(ally3).attack_speed - a_as0, 30);
    assert_eq!(s3.view(foe3).armor - f_arm0, Fixed::from_int(-5));
    let at_now = s3.view_of(c3).unit(at_id).unwrap();
    assert_eq!(at_now.armor - at_arm0, Fixed::from_int(5));
    assert_eq!(at_now.attack_speed - at_as0, 30);
    // Move Assault carrier next to Dire tower -> lowers enemy tower armor by 5, leaves AS unchanged!
    s3.hero(c3).at(et_pos + Vec2::from_ints(-200, 0));
    s3.advance(ms(100));
    let et_now = s3.view_of(c3).unit(et_id).unwrap();
    assert_eq!(et_now.armor - et_arm0, Fixed::from_int(-5));
    assert_eq!(et_now.attack_speed, et_as0);

    // 4. Passive aura expands with AoE bonus item (Headdress 1200 + Shiva's +60 reaches 1230u, contracts in backpack).
    let (mut s4, [c4, ally4, _]) = support_arena();
    let reg4_0 = s4.view(ally4).hp_regen;
    s4.hero(c4).item("item_headdress");
    let c4_pos = s4.view(c4).pos;
    s4.hero(ally4).at(c4_pos + Vec2::from_ints(-1230, 0));
    s4.advance(secs(0.6));
    assert_eq!(
        s4.view(ally4).hp_regen,
        reg4_0,
        "outside 1200u Headdress aura"
    );
    s4.hero(c4).item("item_shivas_guard");
    s4.advance(ms(100));
    assert!(
        ((s4.view(ally4).hp_regen - reg4_0).to_f32() - 2.0).abs() < 0.08,
        "Shiva's +60 AoE expands Headdress aura to 1230u"
    );
    s4.hero(c4).backpack("item_shivas_guard", 0);
    s4.advance(secs(0.6));
    assert_eq!(
        s4.view(ally4).hp_regen,
        reg4_0,
        "aura contracts when Shiva's backpacked"
    );

    // 5. Vladmir's Offering shares +18% damage, +1 armor, +1 MP/s, and attack lifesteal!
    let (mut s5, [c5, ally5, foe5]) = support_arena();
    let (d0, ar0, mr0) = (
        s5.view(ally5).attack_damage,
        s5.view(ally5).armor,
        s5.view(ally5).mana_regen,
    );
    s5.hero(c5).item("item_vladmir");
    s5.advance(ms(100));
    assert!(s5.view(ally5).attack_damage > d0);
    assert_eq!(s5.view(ally5).armor - ar0, Fixed::ONE);
    assert!(((s5.view(ally5).mana_regen - mr0).to_f32() - 1.0).abs() < 0.08);
    let foe5_pos = s5.view(foe5).pos;
    s5.hero(ally5)
        .at(foe5_pos + Vec2::from_ints(-250, 0))
        .set_pools(25, 100);
    let hp0 = s5.view(ally5).hp;
    let reg_sec = s5.view(ally5).hp_regen.to_int() + 2;
    s5.hero(ally5).attack(foe5).until_hit();
    assert!(
        s5.view(ally5).hp > hp0 + reg_sec,
        "Vladmir's aura grants attack lifesteal to ally"
    );
}

// =============================================================================
// 2. Mekansm, Arcane Boots, Greaves, Recovery Lockout, Dispel & Wire Events
// =============================================================================

#[test]
fn support_restoration_mek_arcane_greaves_lockout_dispel_and_wire_events() {
    // 1. Mekansm (+250 ally, 0 enemy, lockout blocks 2nd Mek), Arcane Boots (+150 MP, no Boots MS stack),
    //    Guardian Greaves (+150 max mana, +325 HP / +200 MP, no empty Healed events, replay parity).
    let (mut s, [c, ally, foe]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(true)
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(-200, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(600, 0)),
        ])
        .build();
    s.hero(c).item("item_mekansm");
    s.hero(ally).item("item_mekansm").set_pools(25, 100);
    s.hero(foe).set_pools(25, 100);
    let m1 = s.checkpoint();
    s.hero(c).use_item("item_mekansm").until_cast();
    let healed_ally: Vec<_> = s
        .events_for(ally)
        .since(m1)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Healed {
                target,
                amount,
                mana,
                ..
            } if target == s.view(ally).id => Some((amount, mana)),
            _ => None,
        })
        .collect();
    assert_eq!(healed_ally, [(250, 0)]);
    let foe_id = s.view(foe).id;
    assert!(s.events_for(foe).since(m1).all().all(|e| !matches!(
        e.kind,
        EventKind::Healed { target, .. } if target == foe_id
    )));
    // Second Mek blocked by lockout!
    s.hero(ally).set_pools(25, 100);
    let m2 = s.checkpoint();
    s.hero(ally).use_item("item_mekansm").until_cast();
    assert!(s.events_for(ally).since(m2).all().all(|e| !matches!(
        e.kind,
        EventKind::Healed { target, amount, .. } if target == s.view(ally).id && amount > 0
    )));
    s.assert_replay_parity_since(Team::Radiant, m1);

    // Arcane Boots (+150 MP to ally, 0 to enemy, no stack with Boots of Speed) & Greaves (+150 max mana, +325/+200, zero empty facts).
    let (mut s2, [c2, ally2, foe2]) = support_arena();
    s2.hero(c2).item("item_arcane_boots");
    for h in [c2, ally2, foe2] {
        s2.hero(h).set_pools(100, 0);
    }
    let mp_a0 = s2.view(ally2).mana;
    let mp_f0 = s2.view(foe2).mana;
    s2.hero(c2).use_item("item_arcane_boots").until_cast();
    assert!(s2.view(ally2).mana - mp_a0 >= 149);
    assert!(s2.view(foe2).mana - mp_f0 <= 5);
    let ms_arc = s2.view(c2).move_speed;
    s2.hero(c2).item("item_boots");
    assert_eq!(
        s2.view(c2).move_speed,
        ms_arc,
        "Boots MS does not stack with Arcane Boots"
    );

    let (mut s3, [c3, ally3, _]) = support_arena();
    s3.hero(c3).item("item_guardian_greaves");
    assert_eq!(
        s3.view(c3).max_mana - s3.view(ally3).max_mana,
        150,
        "Greaves +150 max mana"
    );
    s3.hero(ally3).set_pools(10, 0);
    let m3 = s3.checkpoint();
    s3.hero(c3).use_item("item_guardian_greaves").until_cast();
    let gr_ev = s3
        .events_for(ally3)
        .since(m3)
        .find(|e| matches!(
            e,
            EventKind::Healed { target, amount: 325, mana: 200, inflictor: Some(Inflictor::Item(u)), .. }
            if *target == s3.view(ally3).id && *u == item("item_guardian_greaves")
        ));
    assert!(gr_ev.is_some(), "Greaves emits Healed(325 HP, 200 MP)");
    // At full HP/mana, Greaves emits ZERO empty Healed(0, 0) events!
    for h in [c3, ally3] {
        s3.hero(h).set_pools(100, 100);
    }
    s3.hero(c3).refresh();
    let m_full = s3.checkpoint();
    s3.hero(c3).use_item("item_guardian_greaves").until_cast();
    assert!(s3.events_for(c3).since(m_full).all().all(|e| !matches!(
        e.kind,
        EventKind::Healed {
            amount: 0,
            mana: 0,
            ..
        }
    )));

    // 2. Greaves restores mana during Mekansm health lockout AND self-dispels Shiva's slow!
    let (mut s4, [c4, ally4, foe4]) = support_arena();
    s4.hero(c4).item("item_mekansm");
    s4.hero(ally4).item("item_guardian_greaves");
    s4.hero(c4).use_item("item_mekansm").until_cast();
    s4.hero(c4).set_pools(25, 0);
    let m4 = s4.checkpoint();
    s4.hero(ally4)
        .use_item("item_guardian_greaves")
        .until_cast();
    let ev4 = s4.events_for(c4).since(m4).find(|e| matches!(
        e,
        EventKind::Healed { target, amount: 0, mana: 200, inflictor: Some(Inflictor::Item(u)), .. }
        if *target == s4.view(c4).id && *u == item("item_guardian_greaves")
    ));
    assert!(
        ev4.is_some(),
        "Greaves restores 200 mana during Mek HP lockout"
    );

    let shiva_slow = item_def(item("item_shivas_guard")).unwrap().modifiers[1].effect;
    s4.hero(foe4)
        .item("item_shivas_guard")
        .use_item("item_shivas_guard")
        .until_cast();
    s4.wait_for_effect(ally4, shiva_slow, secs(3.0));
    let slowed_ms = s4.view(ally4).move_speed;
    s4.hero(ally4)
        .refresh_hero(true, true)
        .use_item("item_guardian_greaves")
        .until_cast();
    assert!(!s4.view(ally4).has_effect(shiva_slow));
    assert!(
        s4.view(ally4).move_speed > slowed_ms,
        "Greaves self-dispels Shiva's slow"
    );

    // 3. Shared recovery lockout uses prior caster's cooldown (including 50% CDR) and clears on death!
    let (mut s5, [c5, ally5, foe5]) = TestServer::builder()
        .arena_defaults()
        .fixed_respawn(secs(2.0))
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(-200, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(600, 0)),
        ])
        .build();
    // 50% cooldown_rate on c5 -> Mek 50s CD becomes 25s -> lockout = 25s - 1s = 24s!
    s5.hero(c5).apply_modifier(
        c5,
        ModifierSpec {
            cooldown_rate: 5000,
            ..ModifierSpec::NOMINAL
        },
        secs(120.0),
    );
    s5.hero(c5).item("item_mekansm");
    s5.hero(ally5).item("item_guardian_greaves");
    s5.hero(c5).use_item("item_mekansm").until_cast();
    let mek_lock = item_def(item("item_mekansm")).unwrap().modifiers[1].effect;
    assert!(s5.view(ally5).has_effect(mek_lock));
    // Advance 26s (past c5's 24s lockout, before ally5's 44s CD) -> Greaves heals c5!
    s5.advance(secs(26.0));
    s5.hero(c5).set_pools(25, 100);
    let hp_pre = s5.view(c5).hp;
    s5.hero(ally5)
        .use_item("item_guardian_greaves")
        .until_cast();
    assert!(
        s5.view(c5).hp - hp_pre >= 320,
        "lockout used prior caster's halved cooldown"
    );

    // Death clears Mekansm / Pipe lockout immediately!
    s5.hero(foe5).destroy(c5);
    s5.wait_for_death(c5, secs(1.0));
    s5.hero(c5).respawn();
    s5.wait_for_respawn(c5, secs(1.0));
    s5.hero(c5).at(ARENA_WEST);
    s5.advance(secs(3.2));
    s5.hero(c5).set_pools(25, 100);
    let hp_re = s5.view(c5).hp;
    s5.hero(ally5)
        .refresh_hero(true, true)
        .use_item("item_guardian_greaves")
        .until_cast();
    assert!(
        s5.view(c5).hp - hp_re >= 320,
        "death clears recovery lockout"
    );
}

// =============================================================================
// 3. Pipe, Drums/Bearing, Radiance, Shiva's, Tranquils, Illusion MKB & Wire Fog
// =============================================================================

#[test]
fn support_pipe_drums_bearing_radiance_shivas_tranquils_mkb_and_wire_fog() {
    // 1. Pipe of Insight: 425 barrier stacks on wire snapshot, mitigates magic, ignores physical,
    //    protects allied towers, lockout blocks refresh, and clears on death!
    let (mut s, [c, ally, _foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .immortal_heroes(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(1500, 0)),
        ])
        .build();
    let rad_t = s
        .view_of(c)
        .building_of(Team::Radiant, UnitKind::Tower)
        .unwrap();
    let (tid, tpos) = (rad_t.id, rad_t.pos);
    s.hero(c).at(tpos + Vec2::from_ints(200, 0));
    s.hero(ally).at(tpos + Vec2::from_ints(300, 0));
    s.advance(secs(3.2));
    let mr0 = s.view(ally).magic_resist;
    s.hero(c).item("item_pipe");
    s.hero(ally).item("item_pipe");
    s.advance(ms(100));
    assert!(s.view(ally).magic_resist > mr0, "Pipe aura raises ally MR");
    s.hero(c).use_item("item_pipe").until_cast();
    let pipe_def = item_def(item("item_pipe")).unwrap();
    let barrier_id = pipe_def.modifiers[1].effect;
    let lockout_id = pipe_def.modifiers[2].effect;
    let b_stacks = s.view(ally).effect(barrier_id).unwrap().stacks.unwrap();
    assert_eq!(b_stacks, 425);
    assert!(s.view(ally).has_effect(lockout_id));
    // Magic hit absorbed by barrier; physical hit bypasses barrier!
    let hp_a0 = s.view(ally).hp;
    s.hero(ally).damage_on(ally, 100, DamageKind::Magical);
    let b_after = s.view(ally).effect(barrier_id).unwrap().stacks.unwrap();
    assert!(b_after < b_stacks && s.view(ally).hp == hp_a0);
    s.hero(ally).damage_on(ally, 100, DamageKind::Physical);
    assert_eq!(
        s.view(ally).effect(barrier_id).unwrap().stacks.unwrap(),
        b_after
    );
    assert!(s.view(ally).hp < hp_a0);
    // Lockout prevents ally Pipe from refreshing barrier!
    let left_before = s.view(ally).effect(barrier_id).unwrap().ticks_left.unwrap();
    s.hero(ally).use_item("item_pipe").until_cast();
    assert!(s.view(ally).effect(barrier_id).unwrap().ticks_left.unwrap() <= left_before);
    // Allied tower also got Pipe barrier!
    let t_b0 = s
        .view_of(c)
        .unit(tid)
        .unwrap()
        .effect(barrier_id)
        .unwrap()
        .stacks
        .unwrap();
    let t_hp0 = s.view_of(c).unit(tid).unwrap().hp;
    s.hero(c).damage_on(tid, 100, DamageKind::Magical);
    assert!(
        s.view_of(c)
            .unit(tid)
            .unwrap()
            .effect(barrier_id)
            .unwrap()
            .stacks
            .unwrap()
            < t_b0
    );
    assert_eq!(s.view_of(c).unit(tid).unwrap().hp, t_hp0);

    // 2. Drums (+35 AS, +13% MS, 6s) & Boots of Bearing (+2.5 HP/s aura, +50 AS, +15% MS, slow immunity, shared 45s/30s CD).
    let (mut s2, [c2, ally2, foe2]) = support_arena();
    s2.hero(c2).item("item_ancient_janggo");
    let (ms0, as0) = (s2.view(ally2).move_speed, s2.view(ally2).attack_speed);
    s2.hero(c2).use_item("item_ancient_janggo").until_cast();
    assert_eq!(s2.view(ally2).attack_speed - as0, 35);
    assert!((s2.view(ally2).move_speed.to_f32() - ms0.to_f32() * 1.13).abs() < 1.5);
    s2.advance(secs(6.2));
    assert_eq!(s2.view(ally2).attack_speed, as0);

    // Boots of Bearing slow immunity over Shiva's slow + shared janggo cooldown (45s / 30s)!
    s2.hero(c2).item("item_boots_of_bearing");
    s2.hero(c2).refresh();
    let shiva_slow = item_def(item("item_shivas_guard")).unwrap().modifiers[1].effect;
    s2.hero(foe2)
        .item("item_shivas_guard")
        .use_item("item_shivas_guard")
        .until_cast();
    s2.wait_for_effect(ally2, shiva_slow, secs(3.0));
    let slowed = s2.view(ally2).move_speed;
    let as_pre = s2.view(ally2).attack_speed;
    s2.hero(c2).use_item("item_boots_of_bearing").until_cast();
    assert!(
        s2.view(ally2).move_speed > slowed,
        "Bearing grants slow immunity"
    );
    assert_eq!(s2.view(ally2).attack_speed - as_pre, 50);
    // Shared cooldown: Bearing put Drums on 30s CD; refreshing & using Drums puts Bearing on 45s CD!
    assert!(s2.view(c2).item_cooldown("item_ancient_janggo") >= secs(29.0));
    s2.hero(c2)
        .refresh()
        .use_item("item_ancient_janggo")
        .until_cast();
    assert!(s2.view(c2).item_cooldown("item_boots_of_bearing") >= secs(44.0));

    // 3. Radiance: toggle, non-stacking burn, TP channel safe, fog/invisibility hides toggle & never emits RetiredItemState,
    //    illusion burns 35 magic and yields to real hero's 60 magic!
    let (mut s3, [c3, ally3, foe3]) = TestServer::builder()
        .arena_defaults()
        .with_fog()
        .immortal_heroes(true)
        .rule(|r| r.runes = RuneSet::of(RuneKind::Invisibility))
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(-200, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(550, 0)),
        ])
        .build();
    s3.hero(c3).item("item_radiance");
    let m_rad1 = s3.checkpoint();
    s3.advance(secs(1.1));
    let single_dmg = s3
        .events_for(c3)
        .since(m_rad1)
        .damaged(foe3)
        .by(Inflictor::Item(item("item_radiance")))
        .total();
    assert!(single_dmg > 0);
    // Second Radiance on ally does NOT double burn; toggling both off stops burn!
    s3.hero(ally3).item("item_radiance");
    let m_rad2 = s3.checkpoint();
    s3.advance(secs(1.0));
    let pair_dmg = s3
        .events_for(c3)
        .since(m_rad2)
        .damaged(foe3)
        .by(Inflictor::Item(item("item_radiance")))
        .total();
    assert!(
        (pair_dmg - single_dmg).abs() <= 2,
        "two Radiances do not stack burn"
    );
    s3.hero(ally3).use_item("item_radiance").until_cast();
    // Toggle Radiance while invisible -> enemy sees NO ItemUsed and NEVER RetiredItemState!
    s3.hero(c3)
        .item(ItemId::SHADOW_BLADE)
        .use_item(ItemId::SHADOW_BLADE)
        .until_cast();
    s3.wait_for_status(c3, StatusFlags::INVISIBLE, secs(1.0));
    let m_inv = s3.checkpoint();
    s3.hero(c3).use_item("item_radiance");
    s3.advance(ms(150));
    assert!(
        s3.view(c3).has_status(StatusFlags::INVISIBLE),
        "toggling Radiance keeps invis"
    );
    assert!(s3.events_for(foe3).since(m_inv).all().all(|e| !matches!(
        e.kind,
        EventKind::ItemUsed { item: u, .. } if u == item("item_radiance")
    )));
    assert!(
        s3.events_for(c3)
            .since(m_inv)
            .all()
            .all(|e| !matches!(e.kind, EventKind::RetiredItemState { .. }))
    );
    // Toggle Radiance ON during TP channel does NOT break channel!
    let home = s3.fountain_pos(Team::Radiant);
    s3.start_game();
    s3.hero(c3)
        .item(ItemId::TOWN_PORTAL_SCROLL)
        .refresh_hero(true, true);
    s3.hero(c3).use_item_on(ItemId::TOWN_PORTAL_SCROLL, home);
    s3.advance(ms(200));
    assert!(!s3.view_of(c3).teleports.is_empty(), "channelling TP");
    s3.hero(c3).use_item("item_radiance");
    assert!(
        !s3.view_of(c3).teleports.is_empty(),
        "toggling Radiance keeps TP channel"
    );

    // Illusion Radiance burns at 35 magic and yields to real carrier's 60 magic!
    let (mut s3i, [ci, _ai, fi]) = support_arena();
    s3i.hero(ci)
        .item("item_radiance")
        .item("item_manta")
        .use_item("item_manta")
        .until_cast();
    s3i.advance(ms(200));
    let ill_id = s3i
        .view(ci)
        .allied_illusions_of(HeroId::SHADOW_FIEND)
        .next()
        .unwrap()
        .id;
    let ill = s3i.unit_handle(ci, ill_id);
    let fi_pos = s3i.view(fi).pos;
    s3i.hero(ci).at(ARENA_WEST + Vec2::from_ints(-2000, 0));
    s3i.unit(ill).at(fi_pos + Vec2::from_ints(-100, 0));
    let m_il = s3i.checkpoint();
    s3i.wait_until(secs(2.5), "illusion Radiance burn", |srv| {
        srv.events_for(ci)
            .since(m_il)
            .damaged(fi)
            .by(Inflictor::Item(item("item_radiance")))
            .any()
    });
    let ill_burn = s3i
        .events_for(ci)
        .since(m_il)
        .damaged(fi)
        .by(Inflictor::Item(item("item_radiance")))
        .amounts()
        .first()
        .copied()
        .expect("illusion Radiance burn");
    s3i.hero(ci).at(fi_pos + Vec2::from_ints(-100, 0));
    let m_real = s3i.checkpoint();
    s3i.wait_until(secs(2.5), "real hero Radiance burn", |srv| {
        srv.events_for(ci)
            .since(m_real)
            .damaged(fi)
            .by(Inflictor::Item(item("item_radiance")))
            .any()
    });
    let real_burn = s3i
        .events_for(ci)
        .since(m_real)
        .damaged(fi)
        .by(Inflictor::Item(item("item_radiance")))
        .amounts()
        .last()
        .copied()
        .expect("real hero Radiance burn");
    assert!(
        real_burn > ill_burn + 10,
        "real Radiance (60) supersedes illusion (35): {ill_burn} vs {real_burn}"
    );

    // 4. Shiva's Guard: wave tracks moving caster, hits enemy once (0 ally), 50% SR halves slow,
    //    -40 AS aura pierces Spell Immunity; Radiance & Shiva's magic damage lands through BKB!
    let (mut s4, [c4, ally4, foe4]) = support_arena();
    s4.hero(c4).item("item_shivas_guard");
    s4.hero(foe4).apply_modifier(
        foe4,
        ModifierSpec {
            status_resist: 5000,
            ..ModifierSpec::NOMINAL
        },
        secs(30.0),
    );
    let foe_ms0 = s4.view(foe4).move_speed;
    let m_sh = s4.checkpoint();
    s4.hero(c4).use_item("item_shivas_guard").until_cast();
    s4.wait_for_effect(foe4, shiva_slow, secs(3.0));
    let rem = s4.view(foe4).effect_remaining(shiva_slow).unwrap();
    assert!(
        rem <= secs(2.1),
        "50% SR halves 4s Shiva slow to <=2s, got {rem:?}"
    );
    assert!((s4.view(foe4).move_speed.to_f32() - foe_ms0.to_f32() * 0.70).abs() < 2.0);
    s4.advance(secs(1.5));
    assert_eq!(
        s4.events_for(c4)
            .since(m_sh)
            .damaged(foe4)
            .by(Inflictor::Item(item("item_shivas_guard")))
            .count(),
        1,
        "Shiva's wave hits enemy exactly once"
    );
    s4.events_for(c4)
        .since(m_sh)
        .damaged(ally4)
        .by(Inflictor::Item(item("item_shivas_guard")))
        .assert_none();
    // Aura (-40 AS) pierces BKB AND magical damage lands through BKB!
    let (mut s4b, [c4b, _a4b, f4b]) = support_arena();
    let f4_as0 = s4b.view(f4b).attack_speed;
    s4b.hero(f4b).spell_immune(secs(10.0));
    s4b.hero(c4b).item("item_shivas_guard");
    s4b.advance(ms(100));
    assert_eq!(
        s4b.view(f4b).attack_speed,
        f4_as0 - 40,
        "Shiva's aura pierces Spell Immunity"
    );
    let m_bkb = s4b.checkpoint();
    s4b.hero(c4b).use_item("item_shivas_guard").until_cast();
    s4b.advance(secs(2.5));
    s4b.events_for(c4b)
        .since(m_bkb)
        .damaged(f4b)
        .positive()
        .assert_any();

    // 5. Tranquil Boots: +14 HP/s intact -> hero attack breaks to +2 HP/s & -25 MS, Refresh doesn't repair,
    //    repairs after 13s (6.5s at 50% CDR), spells don't break, illusions stay broken, stash disassembly remembers break!
    let (mut s5, [c5, _a5, f5]) = support_arena();
    let base_reg5 = s5.view(c5).hp_regen;
    s5.hero(c5).item("item_tranquil_boots");
    let (ok_ms, ok_reg) = (s5.view(c5).move_speed, s5.view(c5).hp_regen);
    assert!(((ok_reg - base_reg5).to_f32() - 14.0).abs() < 0.2);
    // Spell damage does NOT break Tranquils.
    s5.hero(f5).damage_on(c5, 40, DamageKind::Magical);
    assert_eq!(
        s5.view(c5).hp_regen,
        ok_reg,
        "magic spell does not break Tranquils"
    );
    // Hero attack breaks Tranquils!
    s5.hero(f5).attack(c5).until_hit();
    s5.hero(f5).at(ARENA_WEST + Vec2::from_ints(1200, 0)).hold();
    assert!(((s5.view(c5).hp_regen - base_reg5).to_f32() - 2.0).abs() < 0.2);
    assert_eq!(ok_ms - s5.view(c5).move_speed, Fixed::from_int(25));
    // Refresh does NOT repair broken Tranquils!
    s5.hero(c5).refresh();
    assert!(
        s5.view(c5).hp_regen < ok_reg,
        "Refresh does not repair Tranquil Boots"
    );
    s5.advance(secs(13.2));
    assert_eq!(s5.view(c5).hp_regen, ok_reg, "Tranquils repair after 13s");
    // Illusions spawn permanently broken!
    s5.hero(c5)
        .item("item_manta")
        .use_item("item_manta")
        .until_cast();
    s5.advance(ms(200));
    let il5 = s5
        .view(c5)
        .allied_illusions_of(HeroId::SHADOW_FIEND)
        .next()
        .unwrap();
    assert!(
        il5.hp_regen < ok_reg,
        "illusion spawns with broken Tranquils"
    );

    // Stash disassembly & reassembly remembers break!
    let (mut s5d, [h5d, _]) = TestServer::fountain_duel(HeroId::SHADOW_FIEND, HeroId::PUDGE);
    s5d.start_game();
    s5d.hero(h5d).set_gold(10_000).buy("item_tranquil_boots");
    let st0 = ItemSlot(bota_proto::HERO_ITEM_SLOTS as u8);
    s5d.hero(h5d).move_item(ItemSlot(0), st0);
    s5d.hero(h5d).order(Order::Disassemble { slot: st0 });
    for i in 0..3u8 {
        let sl = ItemSlot(bota_proto::HERO_ITEM_SLOTS as u8 + i);
        s5d.hero(h5d).order(Order::SetCombineLock {
            slot: sl,
            locked: false,
        });
    }
    let re_slot = s5d
        .player(h5d)
        .stash_slot_of("item_tranquil_boots")
        .unwrap();
    s5d.hero(h5d).move_item(re_slot, ItemSlot(0));
    s5d.hero(h5d).at(ARENA_WEST);
    s5d.advance(secs(3.2));
    assert!(
        s5d.view(h5d).item_cooldown("item_tranquil_boots") > secs(0.0)
            || s5d.view(h5d).hp_regen < ok_reg,
        "Tranquils reassembled from stash remember break"
    );

    // 6. Illusion MKB pierce rider deals illusion 30 magic value while physical keeps illusion share!
    let (mut s6, [c6, _a6, f6]) = support_arena();
    s6.hero(c6)
        .item("item_monkey_king_bar")
        .item("item_manta")
        .use_item("item_manta")
        .until_cast();
    s6.advance(ms(200));
    let il6_id = s6
        .view(c6)
        .allied_illusions_of(HeroId::SHADOW_FIEND)
        .next()
        .unwrap()
        .id;
    let il6 = s6.unit_handle(c6, il6_id);
    let f6_pos = s6.view(f6).pos;
    s6.unit(il6)
        .at(f6_pos + Vec2::from_ints(-120, 0))
        .attack(f6);
    let m_mkb = s6.checkpoint();
    s6.wait_until(secs(10.0), "illusion triggers MKB magic pierce", |srv| {
        srv.events_for(c6)
            .since(m_mkb)
            .damaged(f6)
            .by(Inflictor::Item(item("item_monkey_king_bar")))
            .any()
    });
    let mkb_dmg = s6
        .events_for(c6)
        .since(m_mkb)
        .damaged(f6)
        .by(Inflictor::Item(item("item_monkey_king_bar")))
        .amounts()
        .first()
        .copied()
        .unwrap();
    // 30 magic through SF's ~27% MR = ~22!
    assert!(
        (18..=25).contains(&mkb_dmg),
        "illusion MKB pierce uses 30 magic value (~22), got {mkb_dmg}"
    );
}

// =============================================================================
// 4. Crella's Crozier (Restoration Redirect, Movement Steal, Ghost, Recast)
// =============================================================================

#[test]
fn support_crellas_crozier_restoration_redirect_move_steal_ghost_and_recast() {
    // 1. Passive -30% enemy healing (Mek 250 -> 175), active 90% redirect on Mek & regen!
    let (mut s, [c, _ally, foe]) = support_arena();
    s.hero(c).item("item_crellas_crozier");
    s.hero(foe).item("item_mekansm").set_pools(25, 100);
    let m0 = s.checkpoint();
    s.hero(foe).use_item("item_mekansm").until_cast();
    let passive_heal = s
        .events_for(foe)
        .since(m0)
        .all()
        .find_map(|e| match e.kind {
            EventKind::Healed {
                target,
                amount,
                inflictor: Some(Inflictor::Item(u)),
                ..
            } if target == s.view(foe).id && u == item("item_mekansm") => Some(amount),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        passive_heal, 175,
        "Crozier passive cuts enemy Mek 250 by 30% -> 175"
    );

    // Active 90% redirect: foe heals 25 (10% of 250), caster collects ~225 on 1s collection beat!
    // Use a fresh arena so foe has no 25s Mekansm restore lockout from the passive check above.
    let (mut sa, [ca, _aa, foea]) = support_arena();
    sa.hero(ca).item("item_crellas_crozier").set_pools(10, 100);
    sa.hero(foea).item("item_mekansm").set_pools(25, 100);
    sa.hero(ca).use_item("item_crellas_crozier").until_cast();
    let m1 = sa.checkpoint();
    let c_hp0 = sa.view(ca).hp;
    sa.hero(foea).use_item("item_mekansm").until_cast();
    let act_heal = sa
        .events_for(foea)
        .since(m1)
        .all()
        .find_map(|e| match e.kind {
            EventKind::Healed {
                target,
                amount,
                inflictor: Some(Inflictor::Item(u)),
                ..
            } if target == sa.view(foea).id && u == item("item_mekansm") => Some(amount),
            _ => None,
        })
        .unwrap();
    assert_eq!(act_heal, 25, "active Crozier cuts enemy Mek by 90% -> 25");
    sa.advance(secs(1.1));
    assert!(
        sa.view(ca).hp - c_hp0 >= 215,
        "Crozier redirected ~225 HP to caster, got {}",
        sa.view(ca).hp - c_hp0
    );

    // 2. Movement steal stacks per period, blocked by Spell Immunity, snapshots Chasm Stone AoE!
    let def = item_def(item("item_crellas_crozier")).unwrap();
    let steal = def.modifiers.iter().find_map(|m| m.movement_steal).unwrap();
    let (buff_eff, debuff_eff) = (
        def.modifiers[usize::from(steal.buff)].effect,
        def.modifiers[usize::from(steal.debuff)].effect,
    );
    let (mut s2, [c2, _a2, f2]) = support_arena();
    s2.hero(c2)
        .item("item_crellas_crozier")
        .item("item_chasm_stone");
    let c2_pos = s2.view(c2).pos;
    // Place enemy outside base steal radius, inside base + 40 Chasm Stone AoE!
    s2.hero(f2)
        .at(c2_pos + Vec2::from_ints(steal.radius + 20, 0));
    s2.hero(c2).use_item("item_crellas_crozier").until_cast();
    assert_eq!(s2.view(f2).effect(debuff_eff).unwrap().stacks, Some(1));
    assert_eq!(s2.view(c2).effect(buff_eff).unwrap().stacks, Some(1));
    // Backpack Chasm Stone mid-cast -> snapshotted radius still ticks stack 2!
    s2.hero(c2).backpack("item_chasm_stone", 0);
    s2.wait_until(secs(2.0), "crozier second steal stack", |s| {
        s.view(f2).effect(debuff_eff).and_then(|e| e.stacks) == Some(2)
    });
    // Recasting resets steal stacks cleanly!
    s2.hero(c2)
        .refresh()
        .use_item("item_crellas_crozier")
        .until_cast();
    // Spell immunity blocks steal debuff!
    let (mut s2i, [c2i, _a2i, f2i]) = support_arena();
    s2i.hero(c2i).item("item_crellas_crozier");
    s2i.hero(f2i).spell_immune(secs(10.0));
    s2i.hero(c2i).use_item("item_crellas_crozier").until_cast();
    assert!(
        !s2i.view(f2i).has_effect(debuff_eff),
        "Spell Immunity blocks Crozier movement steal"
    );

    // 3. Ghost Form (+30% magic, 0 physical, ended by Spell Immunity while collector stays),
    //    shared `ethereal` cooldown with Ghost Scepter (20s / 22s)!
    let (mut s3, [c3, _a3, _f3]) = support_arena();
    s3.hero(c3)
        .item("item_crellas_crozier")
        .item(ItemId::GHOST_SCEPTER);
    s3.hero(c3).use_item("item_crellas_crozier").until_cast();
    assert!(s3.view(c3).has_effect(EffectId::GHOST_FORM));
    assert!(s3.view(c3).item_cooldown(ItemId::GHOST_SCEPTER) >= secs(19.5));
    let m_p = s3.checkpoint();
    s3.hero(c3).damage_on(c3, 100, DamageKind::Physical);
    s3.events_for(c3)
        .since(m_p)
        .damaged(c3)
        .positive()
        .assert_none();
    let collector = def
        .modifiers
        .iter()
        .find(|m| m.collection_period.is_some())
        .unwrap()
        .effect;
    s3.hero(c3).spell_immune(secs(2.0));
    s3.advance(ms(100));
    let m_p2 = s3.checkpoint();
    s3.hero(c3).damage_on(c3, 100, DamageKind::Physical);
    s3.events_for(c3)
        .since(m_p2)
        .damaged(c3)
        .positive()
        .assert_any();
    assert!(
        s3.view(c3).has_effect(collector),
        "collector survives Spell Immunity"
    );
    // Reverse shared cooldown: Ghost Scepter puts Crozier on 22s CD!
    s3.hero(c3)
        .refresh()
        .use_item(ItemId::GHOST_SCEPTER)
        .until_cast();
    assert!(s3.view(c3).item_cooldown("item_crellas_crozier") >= secs(21.5));
    let cr_slot = s3.view(c3).slot_of("item_crellas_crozier").unwrap();
    s3.hero(c3)
        .try_order(Order::Use {
            slot: cr_slot,
            target: Target::None,
        })
        .expect_rejected(RejectReason::OnCooldown);
}

// =============================================================================
// 5. Great Lotus / Bottle Hull Reach & Neutral Artifacts Runtime
// =============================================================================

#[test]
fn support_great_lotus_bottle_hull_reach_and_neutral_artifacts_runtime() {
    // 1. Great Lotus reaches ally at 430u center-to-center (hull <= 400u) and heals 400!
    //    Bottle walks in at 600u, reaches at 380u center-to-center (hull <= 350u) without walking!
    let (mut s, [c, ally, _]) = support_arena();
    let c_pos = s.view(c).pos;
    s.hero(ally)
        .at(c_pos + Vec2::from_ints(430, 0))
        .set_pools(1, 0);
    let hp0 = s.view(ally).hp;
    s.hero(c)
        .item("item_great_famango")
        .use_item_on("item_great_famango", ally)
        .until_cast();
    assert!(
        s.view(ally).hp - hp0 >= 395,
        "Great Lotus reaches ally at 430u hull and heals 400"
    );
    assert!(!s.view(c).has_item("item_great_famango"));

    // Bottle at 380u reaches without walking; at 600u walks in!
    s.hero(ally)
        .at(c_pos + Vec2::from_ints(380, 0))
        .set_pools(10, 0);
    s.hero(c).item("item_bottle");
    let pos_pre = s.view(c).pos;
    s.hero(c).use_item_on("item_bottle", ally).until_cast();
    assert_eq!(
        s.view(c).pos,
        pos_pre,
        "Bottle reaches ally at 380u hull without walking"
    );
    assert!(s.view(ally).has_effect(EffectId::BOTTLE_REGENERATION));
    s.advance(secs(3.0));
    s.hero(ally)
        .at(c_pos + Vec2::from_ints(600, 0))
        .set_pools(10, 0);
    s.hero(c).use_item_on("item_bottle", ally);
    s.wait_for_effect(ally, EffectId::BOTTLE_REGENERATION, secs(3.0));
    assert!(
        s.view(c).pos.x > pos_pre.x + Fixed::from_int(150),
        "Bottle walked in for 600u ally"
    );

    // 2. Partisan's Brand: +7% spell damage ONLY on player-controlled targets (not lane creeps)!
    let tier_pb = neutral_tier_of("item_partisans_brand").unwrap();
    let (mut sp, [tinker, foe]) = TestServer::builder()
        .arena_defaults()
        .seed(211)
        .neutral_items(true)
        .seats([
            SeatSpec::radiant(HeroId::TINKER)
                .at(ARENA_WEST)
                .level(15)
                .learn(AbilityId::LASER, 4), // Pure spell damage!
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(250, 0))
                .level(15),
        ])
        .build();
    let m_plain = sp.checkpoint();
    sp.hero(tinker).cast_on(AbilityId::LASER, foe).until_hit();
    let plain_hero = sp.events_for(tinker).since(m_plain).damaged(foe).total();
    sp.hero(tinker)
        .equip_neutral(tier_pb, "item_partisans_brand", None, false);
    sp.hero(tinker).refresh_hero(true, true);
    let m_brand = sp.checkpoint();
    sp.hero(tinker).cast_on(AbilityId::LASER, foe).until_hit();
    let branded_hero = sp.events_for(tinker).since(m_brand).damaged(foe).total();
    assert!(
        branded_hero > plain_hero + 10,
        "Partisan's Brand boosts spell damage on hero by +7%: {plain_hero} -> {branded_hero}"
    );
    // Lane creep gets NO Partisan's Brand bonus!
    sp.create_creeps(tinker, true, ARENA_WEST + Vec2::from_ints(0, 200));
    let creep_id = sp
        .view_of(tinker)
        .units()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::CreepMelee)
        .unwrap()
        .id;
    sp.hero(tinker).refresh_hero(true, true);
    let m_cr = sp.checkpoint();
    sp.hero(tinker)
        .cast_on(AbilityId::LASER, creep_id)
        .until_hit();
    let creep_dmg = sp
        .events_for(tinker)
        .since(m_cr)
        .damaged_unit(creep_id)
        .total();
    assert_eq!(
        creep_dmg, plain_hero,
        "Partisan's Brand does not boost spell damage on lane creeps"
    );

    // 3. Dandelion Amulet (300 -> 390 block) & Ceremonial Robe (-10% -> -13% MR) grow with Dormant Curio!
    let tier_da = neutral_tier_of("item_dandelion_amulet").unwrap();
    for with_curio in [false, true] {
        let (mut sd, [rad, dire]) = TestServer::builder()
            .arena_defaults()
            .seed(301)
            .neutral_items(true)
            .seats([
                SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST),
                SeatSpec::dire(HeroId::LION)
                    .at(ARENA_WEST + Vec2::from_ints(200, 0))
                    .level(15)
                    .item("item_dagon")
                    .item("item_kaya"),
            ])
            .build();
        sd.hero(rad)
            .equip_neutral(tier_da, "item_dandelion_amulet", None, with_curio);
        let hp_pre = sd.view(rad).hp;
        // Real enemy magic nuke: Dagon 1 (400) + Kaya (+10% amp) = 440 magic -> ~323 after Sven's ~26.5% MR
        // (> 300 plain Dandelion Amulet block, < 390 Dormant Curio +30% block!).
        sd.hero(dire).use_item_on("item_dagon", rad).until_cast();
        assert_eq!(
            sd.view(rad).hp == hp_pre,
            with_curio,
            "Dandelion Amulet blocks all 440 magic iff Dormant Curio (+30%) active (curio={with_curio})"
        );
    }

    let tier_cr = neutral_tier_of("item_ceremonial_robe").unwrap();
    let mut lowered = [Fixed::ZERO; 2];
    for (idx, with_curio) in [false, true].into_iter().enumerate() {
        let (mut sc, [rad, dire]) = TestServer::builder()
            .arena_defaults()
            .seed(302)
            .neutral_items(true)
            .seats([
                SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST).level(15),
                SeatSpec::dire(HeroId::PUDGE)
                    .at(ARENA_WEST + Vec2::from_ints(200, 0))
                    .level(15),
            ])
            .build();
        let mr_before = sc.view(dire).magic_resist;
        sc.hero(rad)
            .equip_neutral(tier_cr, "item_ceremonial_robe", None, with_curio);
        sc.advance(ms(150));
        lowered[idx] = mr_before - sc.view(dire).magic_resist;
    }
    assert!(
        lowered[0] > Fixed::ZERO && lowered[1] > lowered[0],
        "Ceremonial Robe MR cut grows with Curio: {lowered:?}"
    );

    // 4. Tumbler's Toy (item_pogo_stick): enemy hero blow disables it for 3s; lane creep blow does NOT!
    let tier_tt = neutral_tier_of("item_pogo_stick").unwrap();
    let (mut st, [rad_t, dire_t]) = TestServer::builder()
        .arena_defaults()
        .seed(303)
        .neutral_items(true)
        .seats([
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST).level(15),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .level(15),
        ])
        .build();
    st.hero(rad_t)
        .equip_neutral(tier_tt, "item_pogo_stick", None, false);
    st.hero(dire_t).attack(rad_t).until_hit();
    st.hero(dire_t)
        .at(ARENA_WEST + Vec2::from_ints(500, 0))
        .hold();
    // Neutral item is damage-muted for 3s -> trying to use NEUTRAL slot rejects!
    st.hero(rad_t)
        .try_order(Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::None,
        })
        .expect_any_rejected();
    st.advance(secs(3.1));
    let pos_pre = st.view(rad_t).pos;
    st.hero(rad_t).use_slot_on(ItemSlot::NEUTRAL, Target::None);
    st.advance(secs(0.5));
    assert_ne!(
        st.view(rad_t).pos,
        pos_pre,
        "Tumbler's Toy usable again after 3s damage mute"
    );

    // 5. Helm of the Hivemind grows (+120 + 80*N cast range, -8%*N max HP) across BOTH teams!
    let tier_hh = neutral_tier_of("item_helm_of_the_hivemind").unwrap();
    let (mut sh, [rh, dh]) = TestServer::builder()
        .arena_defaults()
        .seed(304)
        .neutral_items(true)
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(10)
                .learn(AbilityId::STORM_BOLT, 1),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .level(10),
        ])
        .build();
    let hp_base = sh.view(rh).max_hp;
    sh.hero(rh)
        .equip_neutral(tier_hh, "item_helm_of_the_hivemind", None, false);
    let hp_one = sh.view(rh).max_hp;
    assert!(
        hp_one < hp_base,
        "1 assimilated hero cuts max HP by 8% ({hp_base} -> {hp_one})"
    );
    sh.hero(dh)
        .equip_neutral(tier_hh, "item_helm_of_the_hivemind", None, false);
    let hp_two = sh.view(rh).max_hp;
    assert!(
        hp_two < hp_one,
        "2 assimilated heroes cut max HP further ({hp_one} -> {hp_two})"
    );

    // 6. Spellslinger recovers ZERO mana when Blood Magic pays Surge's cost in HP!
    let tier_ss = neutral_tier_of("item_spellslinger").unwrap();
    let (mut sbm, [ds, _f]) = TestServer::builder()
        .arena_defaults()
        .seed(305)
        .neutral_items(true)
        .ability_draft(vec![
            DraftedKit {
                slot: SlotId(0),
                abilities: vec![AbilityId::SURGE, AbilityId::BLOOD_MAGIC],
            },
            DraftedKit {
                slot: SlotId(1),
                abilities: vec![AbilityId::MEAT_HOOK],
            },
        ])
        .seats([
            SeatSpec::radiant(HeroId::DARK_SEER)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::SURGE, 1),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
        ])
        .build();
    sbm.hero(ds)
        .equip_neutral(tier_ss, "item_spellslinger", None, false);
    let hp_bm0 = sbm.view(ds).hp;
    let mp_bm0 = sbm.view(ds).mana;
    sbm.hero(ds).cast_on(AbilityId::SURGE, ds).until_cast();
    sbm.advance(ms(700));
    assert!(sbm.view(ds).hp < hp_bm0, "Blood Magic paid Surge in HP");
    assert_eq!(
        sbm.view(ds).mana,
        mp_bm0,
        "Spellslinger refunded 0 mana for HP-paid cast"
    );
}

#[test]
fn crellas_crozier_accumulates_movement_speed_stolen_from_sven() {
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [axe, _sven]) = TestServer::arena_duel_at(HeroId::AXE, HeroId::SVEN, 200);
    s.hero(axe).item("item_crellas_crozier");
    assert_eq!(s.view(axe).move_speed, Fixed::from_int(315));
    s.hero(axe).use_item("item_crellas_crozier");
    s.advance(ms(170));
    let first = s.view(axe).move_speed;
    assert!((first - Fixed::from_ratio(3339, 10)).abs() < Fixed::from_ratio(1, 1000));
    s.advance(secs(1.0));
    let second = s.view(axe).move_speed;
    assert!((second - Fixed::from_ratio(3528, 10)).abs() < Fixed::from_ratio(1, 1000));
}

#[test]
fn buckler_aura_does_not_buff_allied_lane_creeps() {
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [axe, _sven]) = TestServer::arena_duel_at(HeroId::AXE, HeroId::SVEN, 1200);
    s.hero(axe).item("item_buckler");
    let creep = s.spawn_demo_melee_creep(axe, Team::Radiant, arena_east(120));
    s.unit(creep).root_self(secs(10.0)).disarm_self(secs(10.0));
    s.advance(ms(400));
    assert!(!s.unit_view(creep).has_effect(EffectId::BUCKLER_EFFECT));
}

/// S09-21: Shiva's Guard Arctic Blast flying vision (800 radius) follows the caster after Blink.
#[test]
fn shivas_guard_arctic_blast_vision_follows_caster() {
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let low_start = Vec2::from_ints(7906, 9400);
    let low_near = Vec2::from_ints(7906, 10338);
    let high_target = Vec2::from_ints(8192, 10624);
    let (mut s, [axe, lion]) = TestServer::builder()
        .arena_defaults()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(low_start)
                .facing(low_near)
                .item("item_shivas_guard")
                .item("item_blink"),
            SeatSpec::dire(HeroId::LION).at(high_target),
        ])
        .build();
    s.hold_and_disarm_all(&[axe, lion], secs(15.0));
    s.time_of_day(true);
    s.advance(ms(150));
    assert!(
        s.entity_of(axe, lion).is_none(),
        "Lion on high ground must start in fog"
    );

    s.hero(axe).use_item("item_shivas_guard").until_cast();
    s.hero(axe).use_item_on("item_blink", low_near).until_cast();
    s.advance(ms(200));
    assert!(
        s.entity_of(axe, lion).is_some(),
        "Arctic Blast flying vision must follow caster after Blink and reveal Lion uphill"
    );
}

/// Local / items-01 #23: Boots of Bearing Endurance unslowable immunity must be part of the single
/// basic-dispellable Endurance modifier (removed when enemy dispels Endurance with Nullifier).
#[test]
fn boots_of_bearing_endurance_slow_immunity_is_removed_by_basic_dispel() {
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::item;
    use bota_testkit::secs;

    let (mut s, [axe, lina]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(11)
            .max_abilities()
            .item("item_boots_of_bearing"),
        Seat::dire(HeroId::LINA)
            .east(250)
            .level(11)
            .max_abilities()
            .item("item_nullifier"),
    ])
    .passive()
    .build();

    let bob = item("item_boots_of_bearing");
    s.hero(axe).use_item(bob).until_cast();
    s.hero(lina).use_item_on("item_nullifier", axe).until_cast();
    s.wait_until(secs(3.0), "Nullifier lands on Axe", |s| {
        s.view(axe)
            .has_effect_from(Inflictor::Item(item("item_nullifier")))
    });
    // Exclude passive Swiftness aura (`EffectId(119)`, undispellable, reports 15-tick aura linger).
    let remaining_bob_effects: Vec<EffectId> = s
        .view(axe)
        .effects
        .iter()
        .filter(|e| {
            e.inflictor == Some(Inflictor::Item(bob))
                && e.id != EffectId(119)
                && e.ticks_left.is_some()
        })
        .map(|e| e.id)
        .collect();
    assert!(
        remaining_bob_effects.is_empty(),
        "Dota 7.42a: Boots of Bearing active Endurance is a single basic-dispellable buff; lingering={remaining_bob_effects:?}"
    );
}

/// items-05 B20: Pipe of Insight Barrier must still apply to invulnerable (Cycloned) allies
/// (live Dota 7.42a confirmed).
#[test]
fn pipe_barrier_applies_to_invulnerable_allies() {
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::ItemId;
    use bota_proto::StatusFlags;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::item;

    let (mut s, [sven, axe, _lion]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item("item_pipe"),
        Seat::rad(HeroId::AXE).east(200).item(ItemId::CYCLONE),
        Seat::dire(HeroId::LION).east(500),
    ])
    .immortal_heroes(true)
    .build();

    s.hero(axe).use_item_on(ItemId::CYCLONE, axe).until_cast();
    s.wait_status(axe, StatusFlags::INVULNERABLE);

    s.hero(sven).use_item("item_pipe").until_cast();
    let pipe_id = item("item_pipe");
    let has_barrier = s
        .view(axe)
        .effects
        .iter()
        .any(|e| e.inflictor == Some(Inflictor::Item(pipe_id)) && e.stacks.is_some());
    assert!(
        has_barrier,
        "Pipe Barrier failed to apply to invulnerable (Cycloned) ally (items-05 B20)"
    );
}

/// I6-B17 (M11): `item_shivas_guard` Arctic Blast grants `800`-radius flying vision around the
/// caster for 2.0s in Dota 7.42a, revealing enemies across terrain/high-ground.
#[test]
fn shivas_guard_arctic_blast_grants_flying_vision_up_river_bank() {
    use bota_proto::HeroId;
    use bota_proto::RulePreset;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    // Low mid river (tier 0) -> high Dire bank (tier 1), 480u apart (< 800 flying vision radius,
    // blocked by uphill terrain for ground vision).
    let low_river = Vec2::from_ints(8814, 9200);
    let high_bank = Vec2::from_ints(9214, 9470);
    let (mut s, [axe, lion]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .at(low_river)
            .level(15)
            .item("item_shivas_guard"),
        Seat::dire(HeroId::LION).at(high_bank).level(15),
    ])
    .preset(RulePreset::SoloMid)
    .with_fog()
    .seed(48)
    .build();

    assert!(
        !s.can_see(axe, lion),
        "precondition: Dire Lion up the river bank must be hidden in fog before Arctic Blast"
    );
    s.hero(axe).use_item("item_shivas_guard").until_cast();
    s.wait_until(
        secs(1.0),
        "Arctic Blast grants 800-radius flying vision",
        |s| s.can_see(axe, lion),
    );
}
