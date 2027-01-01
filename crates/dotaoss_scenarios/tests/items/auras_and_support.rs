//! E2E tests for Support Items (Auras, Restoration, Barriers, Radiance, Shiva's, Tranquils,
//! Illusion MKB Pierce, Crella's Crozier, Great Lotus / Bottle hull reach, and Neutral Artifacts).

use dotaoss_core::item_def;
use dotaoss_proto::{
    AbilityId, DamageKind, DraftedKit, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId,
    ItemSlot, ModifierSpec, Order, RejectReason, RulePreset, RuneKind, RuneSet, SlotId,
    StatusFlags, Target, Team, UnitKind, Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::arena_offset;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Rounding, Seat, SeatHandle, TestServer, arena_east, item,
    neutral_tier_of, offset,
};

fn support_arena() -> (TestServer, [SeatHandle; 3]) {
    TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::rad(HeroId::SHADOW_FIEND).east(-200),
        Seat::dire(HeroId::SHADOW_FIEND).east(600),
    ])
    .immortal_heroes(true)
    .build()
}

// =============================================================================
// 1. Passive Auras (Headdress, Basilius, Buckler, Assault, AoE Expansion, Vladmir)
// =============================================================================

#[test]
fn headdress_basilius_and_buckler_auras_linger_dedup_and_backpack() {
    let (mut s, [c, ally, foe]) = support_arena();
    let (ally_reg0, foe_reg0) = (s.view(ally).hp_regen, s.view(foe).hp_regen);
    s.hero(c).item("item_headdress");
    s.advance(100.ms());
    Interval::regen(&s, Fixed::from_int(2), Rounding::Floor)
        .assert_contains(s.view(ally).hp_regen - ally_reg0, "passive regen");
    assert_eq!(s.view(foe).hp_regen, foe_reg0);
    s.hero(ally).at(arena_east(-2500));
    Interval::regen(&s, Fixed::from_int(2), Rounding::Floor)
        .assert_contains(s.view(ally).hp_regen - ally_reg0, "passive regen");
    s.advance(0.6.s());
    assert_eq!(s.view(ally).hp_regen, ally_reg0);

    let (mut s2, [c2, ally2, foe2]) = support_arena();
    let (mreg0, foe_mreg0) = (s2.view(ally2).mana_regen, s2.view(foe2).mana_regen);
    s2.hero(c2).item("item_ring_of_basilius");
    s2.advance(100.ms());
    let shared_mreg = s2.view(ally2).mana_regen;
    Interval::regen(&s2, Fixed::from_int(1), Rounding::Floor)
        .assert_contains(shared_mreg - mreg0, "passive regen");
    s2.hero(c2).item("item_ring_of_basilius");
    s2.advance(100.ms());
    assert_eq!(s2.view(ally2).mana_regen, shared_mreg);
    assert_eq!(s2.view(foe2).mana_regen, foe_mreg0);

    let (arm0, foe_arm0) = (s2.view(ally2).armor, s2.view(foe2).armor);
    s2.hero(c2).item("item_buckler");
    s2.advance(100.ms());
    assert_eq!(s2.view(ally2).armor - arm0, Fixed::ONE);
    assert_eq!(s2.view(foe2).armor, foe_arm0);
    s2.hero(c2).backpack("item_buckler", 0);
    s2.advance(0.6.s());
    assert_eq!(s2.view(ally2).armor, arm0);
}

#[test]
fn assault_cuirass_aura_buffs_allied_and_debuffs_enemy_heroes_and_towers() {
    let (mut s, [c, ally, foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .immortal_heroes(true)
        .seats([
            Seat::rad(HeroId::SHADOW_FIEND),
            Seat::rad(HeroId::SHADOW_FIEND),
            Seat::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    let at = s
        .view_of(c)
        .building_of(Team::Radiant, UnitKind::Tower)
        .unwrap();
    let (at_id, at_pos, at_arm0, at_as0) = (at.id, at.pos, at.armor, at.attack_speed);
    let et = s
        .view_of(c)
        .building_of(Team::Dire, UnitKind::Tower)
        .unwrap();
    let (et_id, et_pos, et_arm0, et_as0) = (et.id, et.pos, et.armor, et.attack_speed);

    s.hero(c).at(offset(at_pos, 200, 0));
    s.hero(ally).at(offset(at_pos, 300, 0));
    s.hero(foe).at(offset(at_pos, 400, 0));
    s.advance(0.6.s());
    let (a_arm0, a_as0, f_arm0) = (
        s.view(ally).armor,
        s.view(ally).attack_speed,
        s.view(foe).armor,
    );
    s.hero(c).item("item_assault");
    s.advance(100.ms());
    assert_eq!(s.view(ally).armor - a_arm0, Fixed::from_int(5));
    assert_eq!(s.view(ally).attack_speed - a_as0, Fixed::from_int(30));
    assert_eq!(s.view(foe).armor - f_arm0, Fixed::from_int(-5));
    let at_now = s.view_of(c).unit(at_id).unwrap();
    assert_eq!(
        (at_now.armor - at_arm0, at_now.attack_speed - at_as0),
        (Fixed::from_int(5), Fixed::from_int(30))
    );

    s.hero(c).at(offset(et_pos, -200, 0));
    s.advance(100.ms());
    let et_now = s.view_of(c).unit(et_id).unwrap();
    assert_eq!(
        (et_now.armor - et_arm0, et_now.attack_speed),
        (Fixed::from_int(-5), et_as0)
    );
}

#[test]
fn aura_aoe_expansion_with_shivas_and_vladmirs_offering_lifesteal() {
    let (mut s, [c, ally, _]) = support_arena();
    let reg0 = s.view(ally).hp_regen;
    let c_pos = s.view(c).pos;
    s.hero(c).item("item_headdress");
    s.hero(ally).at(offset(c_pos, -1230, 0));
    s.advance(0.6.s());
    assert_eq!(s.view(ally).hp_regen, reg0);
    s.hero(c).item("item_shivas_guard");
    s.advance(100.ms());
    Interval::regen(&s, Fixed::from_int(2), Rounding::Floor)
        .assert_contains(s.view(ally).hp_regen - reg0, "passive regen");
    s.hero(c).backpack("item_shivas_guard", 0);
    s.advance(0.6.s());
    assert_eq!(s.view(ally).hp_regen, reg0);

    let (mut sv, [cv, ally_v, foe_v]) = support_arena();
    let (d0, ar0, mr0) = (
        sv.view(ally_v).attack_damage,
        sv.view(ally_v).armor,
        sv.view(ally_v).mana_regen,
    );
    sv.hero(cv).item("item_vladmir");
    sv.advance(100.ms());
    assert!(sv.view(ally_v).attack_damage > d0);
    assert_eq!(sv.view(ally_v).armor - ar0, Fixed::ONE);
    Interval::regen(&sv, Fixed::from_int(1), Rounding::Floor)
        .assert_contains(sv.view(ally_v).mana_regen - mr0, "passive regen");
    let fpos = sv.view(foe_v).pos;
    sv.hero(ally_v).at(offset(fpos, -250, 0)).set_pools(25, 100);
    let hp0 = sv.view(ally_v).hp;
    let reg_sec = sv.view(ally_v).hp_regen.to_int() + 2;
    sv.hero(ally_v).attack(foe_v).until_hit();
    assert!(sv.view(ally_v).hp > hp0 + reg_sec);
}

// =============================================================================
// 2. Mekansm, Arcane Boots, Greaves, Recovery Lockout & Dispel
// =============================================================================

#[test]
fn mekansm_lockout_and_arcane_boots_restore_with_replay_parity() {
    let (mut s, [c, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).item("item_mekansm"),
        Seat::rad(HeroId::SHADOW_FIEND)
            .east(-200)
            .item("item_mekansm")
            .pools(25, 100),
        Seat::dire(HeroId::SHADOW_FIEND).east(600).pools(25, 100),
    ])
    .immortal_heroes(true)
    .with_replay_parity()
    .build();
    let m1 = s.checkpoint();
    s.hero(c).use_item("item_mekansm").until_cast();
    let h = s.events_for(ally).since(m1).heals().on(ally);
    assert_eq!((h.total(), h.total_mana()), (250, 0));
    s.events_for(foe).since(m1).heals().on(foe).assert_none();

    s.hero(ally).set_pools(25, 100);
    let m2 = s.checkpoint();
    s.hero(ally).use_item("item_mekansm").until_cast();
    assert_eq!(s.events_for(ally).since(m2).heals().on(ally).total(), 0);
    s.assert_replay_parity_since(Team::Radiant, m1);

    // Arcane Boots (+150 MP to ally, 0 to enemy, no Boots MS stack).
    let (mut s2, [c2, ally2, foe2]) = support_arena();
    s2.hero(c2).item("item_arcane_boots");
    for h in [c2, ally2, foe2] {
        s2.hero(h).set_pools(100, 0);
    }
    // A positive fraction displays as one mana. The restore event reports the
    // actual amount without the starting fraction or passive mana regeneration.
    let mark = s2.checkpoint();
    let enemy_mana = s2.view(foe2).mana;
    s2.hero(c2).use_item("item_arcane_boots").until_cast();
    assert_eq!(
        s2.events_for(ally2)
            .since(mark)
            .heals()
            .on(ally2)
            .total_mana(),
        150
    );
    s2.events_for(foe2)
        .since(mark)
        .heals()
        .on(foe2)
        .assert_none();
    assert_eq!(s2.view(ally2).mana, 150);
    assert_eq!(s2.view(foe2).mana, enemy_mana);
    let ms_arc = s2.view(c2).move_speed;
    s2.hero(c2).item("item_boots");
    assert_eq!(s2.view(c2).move_speed, ms_arc);
}

#[test]
fn guardian_greaves_mana_hp_restore_and_no_empty_heal_events() {
    let (mut s, [c, ally, _]) = support_arena();
    s.hero(c).item("item_guardian_greaves");
    assert_eq!(s.view(c).max_mana - s.view(ally).max_mana, 150);
    s.hero(ally).set_pools(10, 0);
    let log = s.measure(ally, |s| {
        s.hero(c).use_item("item_guardian_greaves").until_cast();
    });
    let gr = log.heals().on(ally).by(item("item_guardian_greaves"));
    assert_eq!((gr.total(), gr.total_mana()), (325, 200));

    for h in [c, ally] {
        s.hero(h).set_pools(100, 100);
    }
    s.hero(c).refresh();
    let m_full = s.checkpoint();
    s.hero(c).use_item("item_guardian_greaves").until_cast();
    assert!(s.events_for(c).since(m_full).all().all(|e| !matches!(
        e.kind,
        EventKind::Healed {
            amount: 0,
            mana: 0,
            ..
        }
    )));
}

#[test]
fn guardian_greaves_restores_mana_during_mek_lockout_and_self_dispels() {
    let (mut s, [c, ally, foe]) = support_arena();
    s.hero(c).item("item_mekansm");
    s.hero(ally).item("item_guardian_greaves");
    s.hero(c).use_item("item_mekansm").until_cast();
    s.hero(c).set_pools(25, 0);
    let log = s.measure(c, |s| {
        s.hero(ally).use_item("item_guardian_greaves").until_cast();
    });
    let h = log.heals().on(c).by(item("item_guardian_greaves"));
    assert_eq!((h.total(), h.total_mana()), (0, 200));

    let shiva_slow = item_def(item("item_shivas_guard")).unwrap().modifiers[1].effect;
    s.hero(foe)
        .item("item_shivas_guard")
        .use_item("item_shivas_guard")
        .until_cast();
    s.wait_for_effect(ally, shiva_slow, 3.s());
    let slowed_ms = s.view(ally).move_speed;
    s.hero(ally)
        .refresh_hero(true, true)
        .use_item("item_guardian_greaves")
        .until_cast();
    s.expect_no_effect(ally, shiva_slow);
    assert!(s.view(ally).move_speed > slowed_ms);
}

#[test]
fn recovery_lockout_scales_with_caster_cdr_and_clears_on_death() {
    let (mut s, [c, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).item("item_mekansm"),
        Seat::rad(HeroId::SHADOW_FIEND)
            .east(-200)
            .item("item_guardian_greaves"),
        Seat::dire(HeroId::SHADOW_FIEND).east(600),
    ])
    .fixed_respawn(2.s())
    .build();
    s.hero(c).apply_modifier(
        c,
        ModifierSpec {
            cooldown_rate: 5000,
            ..ModifierSpec::NOMINAL
        },
        120.s(),
    );
    s.hero(c).use_item("item_mekansm").until_cast();
    let mek_lock = item_def(item("item_mekansm")).unwrap().modifiers[1].effect;
    s.expect_effect(ally, mek_lock);
    s.advance(26.s());
    s.hero(c).set_pools(25, 100);
    let hp_pre = s.view(c).hp;
    s.hero(ally).use_item("item_guardian_greaves").until_cast();
    assert!(s.view(c).hp - hp_pre >= 320);

    s.hero(foe).destroy(c);
    s.wait_for_death(c, 1.s());
    s.hero(c).respawn();
    s.wait_for_respawn(c, 1.s());
    s.hero(c).at(ARENA_WEST);
    s.advance(3.2.s());
    s.hero(c).set_pools(25, 100);
    let hp_re = s.view(c).hp;
    s.hero(ally)
        .refresh_hero(true, true)
        .use_item("item_guardian_greaves")
        .until_cast();
    assert!(s.view(c).hp - hp_re >= 320);
}

// =============================================================================
// 3. Pipe, Drums/Bearing, Radiance, Shiva's, Tranquils & Illusion MKB
// =============================================================================

#[test]
fn pipe_of_insight_barrier_soaks_magic_skips_physical_and_protects_towers() {
    let (mut s, [c, ally, _]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .immortal_heroes(true)
        .seats([
            Seat::rad(HeroId::SHADOW_FIEND),
            Seat::rad(HeroId::SHADOW_FIEND),
            Seat::dire(HeroId::SHADOW_FIEND).east(1500),
        ])
        .build();
    let rad_t = s
        .view_of(c)
        .building_of(Team::Radiant, UnitKind::Tower)
        .unwrap();
    let (tid, tpos) = (rad_t.id, rad_t.pos);
    s.hero(c).at(offset(tpos, 200, 0));
    s.hero(ally).at(offset(tpos, 300, 0));
    s.advance(3.2.s());
    let mr0 = s.view(ally).magic_resist;
    s.hero(c).item("item_pipe");
    s.hero(ally).item("item_pipe");
    s.advance(100.ms());
    assert!(s.view(ally).magic_resist > mr0);

    s.hero(c).use_item("item_pipe").until_cast();
    let pipe_def = item_def(item("item_pipe")).unwrap();
    let (barrier_id, lockout_id) = (pipe_def.modifiers[1].effect, pipe_def.modifiers[2].effect);
    let b0 = s.view(ally).barrier_remaining(barrier_id);
    assert_eq!(b0, 425);
    assert_eq!(s.view(ally).effect(barrier_id).unwrap().stacks, None);
    s.expect_effect(ally, lockout_id);

    let hp0 = s.view(ally).hp;
    s.hero(ally).damage_on(ally, 100, DamageKind::Magical);
    let b1 = s.view(ally).barrier_remaining(barrier_id);
    assert!(b1 < b0 && s.view(ally).hp == hp0);
    s.hero(ally).damage_on(ally, 100, DamageKind::Physical);
    assert_eq!(s.view(ally).barrier_remaining(barrier_id), b1);
    assert!(s.view(ally).hp < hp0);

    let left0 = s.view(ally).effect_remaining(barrier_id).unwrap();
    s.hero(ally).use_item("item_pipe").until_cast();
    assert!(s.view(ally).effect_remaining(barrier_id).unwrap() <= left0);

    let t_b0 = s
        .view_of(c)
        .unit(tid)
        .unwrap()
        .barrier_remaining(barrier_id);
    let t_hp0 = s.view_of(c).unit(tid).unwrap().hp;
    s.hero(c).damage_on(tid, 100, DamageKind::Magical);
    let t_now = s.view_of(c).unit(tid).unwrap();
    assert!(t_now.barrier_remaining(barrier_id) < t_b0 && t_now.hp == t_hp0);
}

#[test]
fn drums_and_boots_of_bearing_buffs_slow_immunity_and_shared_cooldown() {
    let (mut s, [c, ally, foe]) = support_arena();
    s.hero(c).item("item_ancient_janggo");
    let (ms0, as0) = (s.view(ally).move_speed, s.view(ally).attack_speed);
    s.hero(c).use_item("item_ancient_janggo").until_cast();
    assert_eq!(s.view(ally).attack_speed - as0, Fixed::from_int(35));
    assert_eq!(s.view(ally).move_speed, ms0.scale_pct(113));
    s.advance(6.2.s());
    assert_eq!(s.view(ally).attack_speed, as0);

    s.hero(c).item("item_boots_of_bearing").refresh();
    let shiva_slow = item_def(item("item_shivas_guard")).unwrap().modifiers[1].effect;
    s.hero(foe)
        .item("item_shivas_guard")
        .use_item("item_shivas_guard")
        .until_cast();
    s.wait_for_effect(ally, shiva_slow, 3.s());
    let (slowed, as_pre) = (s.view(ally).move_speed, s.view(ally).attack_speed);
    s.hero(c).use_item("item_boots_of_bearing").until_cast();
    assert!(s.view(ally).move_speed > slowed);
    assert_eq!(s.view(ally).attack_speed - as_pre, Fixed::from_int(50));
    assert!(s.view(c).item_cooldown("item_ancient_janggo") >= 29.s());
    s.hero(c)
        .refresh()
        .use_item("item_ancient_janggo")
        .until_cast();
    assert!(s.view(c).item_cooldown("item_boots_of_bearing") >= 44.s());
}

#[test]
fn radiance_toggle_non_stacking_fog_tp_safe_and_illusion_yield() {
    let (mut s, [c, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).item("item_radiance"),
        Seat::rad(HeroId::SHADOW_FIEND).east(-200),
        Seat::dire(HeroId::SHADOW_FIEND).east(550),
    ])
    .with_fog()
    .immortal_heroes(true)
    .rule(|r| r.runes = RuneSet::of(RuneKind::Invisibility))
    .build();
    let single = s
        .measure(c, |s| s.advance(1.1.s()))
        .damaged(foe)
        .by_item("item_radiance")
        .total();
    assert!(single > 0);
    s.hero(ally).item("item_radiance");
    let pair = s
        .measure(c, |s| s.advance(1.s()))
        .damaged(foe)
        .by_item("item_radiance")
        .total();
    // Two Radiances burn once: the same beats.
    assert_eq!(pair, single);
    s.hero(ally).use_item("item_radiance").until_cast();

    // Toggling Radiance while invisible hides ItemUsed from enemy and never emits RetiredItemState.
    s.hero(c)
        .item(ItemId::SHADOW_BLADE)
        .use_item(ItemId::SHADOW_BLADE)
        .until_cast();
    s.wait_for_status(c, StatusFlags::INVISIBLE, 1.s());
    let m_inv = s.checkpoint();
    s.hero(c).use_item("item_radiance");
    s.advance(150.ms());
    s.expect_status(c, StatusFlags::INVISIBLE);
    s.events_for(foe)
        .since(m_inv)
        .item_uses()
        .item("item_radiance")
        .assert_none();

    // Toggling Radiance during TP channel preserves channel.
    let home = s.fountain_pos(Team::Radiant);
    s.start_game();
    s.hero(c)
        .item(ItemId::TOWN_PORTAL_SCROLL)
        .refresh_hero(true, true);
    s.hero(c).use_item_on(ItemId::TOWN_PORTAL_SCROLL, home);
    s.advance(200.ms());
    assert!(!s.view_of(c).teleports.is_empty());
    s.hero(c).use_item("item_radiance");
    assert!(!s.view_of(c).teleports.is_empty());

    // Illusion Radiance burns at 35 magic and yields to real carrier's 60 magic.
    let (mut si, [ci, _, fi]) = support_arena();
    si.hero(ci).item("item_radiance").item("item_manta");
    let ill = si.spawn_manta_illusions(ci)[0];
    let fi_pos = si.view(fi).pos;
    si.hero(ci).at(arena_east(-2000));
    si.unit(ill).at(offset(fi_pos, -100, 0));
    let m_il = si.checkpoint();
    si.wait_until(2.5.s(), "illusion Radiance burn", |s| {
        s.events_for(ci)
            .since(m_il)
            .damaged(fi)
            .by_item("item_radiance")
            .any()
    });
    let ill_burn = si
        .events_for(ci)
        .since(m_il)
        .damaged(fi)
        .by_item("item_radiance")
        .amounts()[0];
    si.hero(ci).at(offset(fi_pos, -100, 0));
    let m_real = si.checkpoint();
    si.wait_until(2.5.s(), "real hero Radiance burn", |s| {
        s.events_for(ci)
            .since(m_real)
            .damaged(fi)
            .by_item("item_radiance")
            .any()
    });
    let real_burn = *si
        .events_for(ci)
        .since(m_real)
        .damaged(fi)
        .by_item("item_radiance")
        .amounts()
        .last()
        .unwrap();
    assert!(real_burn > ill_burn + 10);
}

#[test]
fn shivas_guard_wave_sr_halving_and_bkb_piercing_aura_and_damage() {
    let shiva_slow = item_def(item("item_shivas_guard")).unwrap().modifiers[1].effect;
    let (mut s, [c, ally, foe]) = support_arena();
    s.hero(c).item("item_shivas_guard");
    s.hero(foe).apply_modifier(
        foe,
        ModifierSpec {
            status_resist: 5000,
            ..ModifierSpec::NOMINAL
        },
        30.s(),
    );
    let foe_ms0 = s.view(foe).move_speed;
    let m = s.checkpoint();
    s.hero(c).use_item("item_shivas_guard").until_cast();
    s.wait_for_effect(foe, shiva_slow, 3.s());
    assert!(s.view(foe).effect_remaining(shiva_slow).unwrap() <= 2.1.s());
    assert_eq!(s.view(foe).move_speed, foe_ms0.scale_pct(70));
    s.advance(1.5.s());
    assert_eq!(
        s.events_for(c)
            .since(m)
            .damaged(foe)
            .by_item("item_shivas_guard")
            .count(),
        1
    );
    s.events_for(c)
        .since(m)
        .damaged(ally)
        .by_item("item_shivas_guard")
        .assert_none();

    let (mut sb, [cb, _, fb]) = support_arena();
    let f_as0 = sb.view(fb).attack_speed;
    sb.hero(fb).spell_immune(10.s());
    sb.hero(cb).item("item_shivas_guard");
    sb.advance(100.ms());
    assert_eq!(sb.view(fb).attack_speed, f_as0 - Fixed::from_int(40));
    sb.measure(cb, |s| {
        s.hero(cb).use_item("item_shivas_guard").until_cast();
        s.advance(2.5.s());
    })
    .damaged(fb)
    .positive()
    .assert_any();
}

#[test]
fn tranquil_boots_break_repair_illusions_and_stash_disassembly() {
    let (mut s, [c, _, f]) = support_arena();
    let base_reg = s.view(c).hp_regen;
    s.hero(c).item("item_tranquil_boots");
    let (ok_ms, ok_reg) = (s.view(c).move_speed, s.view(c).hp_regen);
    // Tranquil Boots add 14 HP/s. The wire displays the truncated frame gain times 30.
    Interval::regen(&s, Fixed::from_int(14), Rounding::Floor)
        .assert_contains(ok_reg - base_reg, "passive regen");

    s.hero(f).damage_on(c, 40, DamageKind::Magical);
    assert_eq!(s.view(c).hp_regen, ok_reg);
    s.hero(f).attack(c).until_hit();
    s.hero(f).at(arena_east(1200)).hold();
    Interval::regen(&s, Fixed::from_int(2), Rounding::Floor)
        .assert_contains(s.view(c).hp_regen - base_reg, "passive regen");
    assert_eq!(ok_ms - s.view(c).move_speed, Fixed::from_int(25));

    s.hero(c).refresh();
    assert!(s.view(c).hp_regen < ok_reg);
    s.advance(13.2.s());
    assert_eq!(s.view(c).hp_regen, ok_reg);

    s.hero(c).item("item_manta");
    let ill = s.spawn_manta_illusions(c)[0];
    assert!(s.unit_view(ill).hp_regen < ok_reg);

    // Stash disassembly & reassembly remembers break.
    let (mut sd, [hd, _]) = TestServer::fountain_duel(HeroId::SHADOW_FIEND, HeroId::PUDGE);
    sd.start_game();
    sd.hero(hd).set_gold(10_000).buy("item_tranquil_boots");
    let st0 = ItemSlot::new(dotaoss_proto::HERO_ITEM_SLOTS as u8).expect("slot");
    sd.hero(hd)
        .move_item(ItemSlot::of::<0>(), st0)
        .order(Order::Disassemble { slot: st0 });
    for i in 0..3u8 {
        sd.hero(hd).order(Order::SetCombineLock {
            slot: ItemSlot::new(dotaoss_proto::HERO_ITEM_SLOTS as u8 + i).expect("slot"),
            locked: false,
        });
    }
    let re_slot = sd.player(hd).stash_slot_of("item_tranquil_boots").unwrap();
    sd.hero(hd)
        .move_item(re_slot, ItemSlot::of::<0>())
        .at(ARENA_WEST);
    sd.advance(3.2.s());
    assert!(
        sd.view(hd).item_cooldown("item_tranquil_boots") > 0.s() || sd.view(hd).hp_regen < ok_reg
    );
}

#[test]
fn illusion_monkey_king_bar_pierce_uses_illusion_magic_value() {
    let (mut s, [c, _, f]) = support_arena();
    s.hero(c).item("item_monkey_king_bar").item("item_manta");
    let ill = s.spawn_manta_illusions(c)[0];
    let f_pos = s.view(f).pos;
    s.unit(ill).at(offset(f_pos, -120, 0)).attack(f);
    let m = s.checkpoint();
    s.wait_until(10.s(), "illusion triggers MKB magic pierce", |s| {
        s.events_for(c)
            .since(m)
            .damaged(f)
            .by_attack()
            .kind(DamageKind::Magical)
            .any()
    });
    let dmg = s
        .events_for(c)
        .since(m)
        .damaged(f)
        .by_attack()
        .kind(DamageKind::Magical)
        .amounts()[0];
    // `bonus_chance_damage_illu` 30 Magical through the target's resistance, rounded.
    let pierce = Fixed::from_int(30) - s.view(f).magic_resist.mul_ratio(30, 1);
    let floor = pierce.to_int();
    assert!((floor..=floor + 1).contains(&dmg), "got {dmg}");
}

// =============================================================================
// 4. Crella's Crozier (Restoration Redirect, Movement Steal, Ghost, Recast)
// =============================================================================

#[test]
fn crellas_crozier_passive_heal_reduction_and_active_restoration_redirect() {
    let (mut s, [c, _, foe]) = support_arena();
    s.hero(c).item("item_crellas_crozier");
    s.hero(foe).item("item_mekansm").set_pools(25, 100);
    let passive_heal = s
        .measure(foe, |s| {
            s.hero(foe).use_item("item_mekansm").until_cast();
        })
        .heals()
        .on(foe)
        .by(item("item_mekansm"))
        .total();
    assert_eq!(passive_heal, 175);

    let (mut sa, [ca, _, foea]) = support_arena();
    sa.hero(ca).item("item_crellas_crozier").set_pools(10, 100);
    sa.hero(foea).item("item_mekansm").set_pools(25, 100);
    sa.hero(ca).use_item("item_crellas_crozier").until_cast();
    let c_hp0 = sa.view(ca).hp;
    let act_heal = sa
        .measure(foea, |s| {
            s.hero(foea).use_item("item_mekansm").until_cast();
        })
        .heals()
        .on(foea)
        .by(item("item_mekansm"))
        .total();
    assert_eq!(act_heal, 25);
    sa.advance(1.1.s());
    assert!(sa.view(ca).hp - c_hp0 >= 215);
}

#[test]
fn crellas_crozier_movement_steal_stacks_aoe_snapshot_recast_and_bkb() {
    let def = item_def(item("item_crellas_crozier")).unwrap();
    let steal = def.modifiers.iter().find_map(|m| m.movement_steal).unwrap();
    let (buff_eff, debuff_eff) = (
        def.modifiers[usize::from(steal.buff)].effect,
        def.modifiers[usize::from(steal.debuff)].effect,
    );
    let (mut s, [c, _, f]) = support_arena();
    s.hero(c)
        .item("item_crellas_crozier")
        .item("item_chasm_stone");
    let c_pos = s.view(c).pos;
    s.hero(f).at(offset(c_pos, steal.radius + 20, 0));
    s.hero(c).use_item("item_crellas_crozier").until_cast();
    assert_eq!(s.view(f).effect(debuff_eff).unwrap().stacks, Some(1));
    assert_eq!(s.view(c).effect(buff_eff).unwrap().stacks, Some(1));
    s.hero(c).backpack("item_chasm_stone", 0);
    s.wait_stacks(f, debuff_eff, 2);
    s.hero(c)
        .refresh()
        .use_item("item_crellas_crozier")
        .until_cast();

    let (mut si, [ci, _, fi]) = support_arena();
    si.hero(ci).item("item_crellas_crozier");
    si.hero(fi).spell_immune(10.s());
    si.hero(ci).use_item("item_crellas_crozier").until_cast();
    si.expect_no_effect(fi, debuff_eff);
}

#[test]
fn crellas_crozier_ghost_form_spell_immunity_and_shared_ethereal_cd() {
    let def = item_def(item("item_crellas_crozier")).unwrap();
    let collector = def
        .modifiers
        .iter()
        .find(|m| m.collection_period.is_some())
        .unwrap()
        .effect;
    let (mut s, [c, _, _]) = support_arena();
    s.hero(c)
        .item("item_crellas_crozier")
        .item(ItemId::GHOST_SCEPTER);
    s.hero(c).use_item("item_crellas_crozier").until_cast();
    s.expect_effect(c, EffectId::GHOST_FORM);
    assert!(s.view(c).item_cooldown(ItemId::GHOST_SCEPTER) >= 19.5.s());
    s.measure(c, |s| {
        s.hero(c).damage_on(c, 100, DamageKind::Physical);
    })
    .damaged(c)
    .positive()
    .assert_none();

    s.hero(c).spell_immune(2.s());
    s.advance(100.ms());
    s.measure(c, |s| {
        s.hero(c).damage_on(c, 100, DamageKind::Physical);
    })
    .damaged(c)
    .positive()
    .assert_any();
    s.expect_effect(c, collector);

    s.hero(c)
        .refresh()
        .use_item(ItemId::GHOST_SCEPTER)
        .until_cast();
    assert!(s.view(c).item_cooldown("item_crellas_crozier") >= 21.5.s());
    let cr_slot = s.view(c).slot_of("item_crellas_crozier").unwrap();
    s.hero(c)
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
fn great_lotus_and_bottle_hull_reach_and_walk_in() {
    let (mut s, [c, ally, _]) = support_arena();
    let c_pos = s.view(c).pos;
    s.hero(ally).at(offset(c_pos, 430, 0)).set_pools(1, 0);
    let hp0 = s.view(ally).hp;
    s.hero(c)
        .item("item_great_famango")
        .use_item_on("item_great_famango", ally)
        .until_cast();
    assert!(s.view(ally).hp - hp0 >= 395);
    assert!(!s.view(c).has_item("item_great_famango"));

    s.hero(ally).at(offset(c_pos, 380, 0)).set_pools(10, 0);
    s.hero(c).item("item_bottle");
    let pos_pre = s.view(c).pos;
    s.hero(c).use_item_on("item_bottle", ally).until_cast();
    assert_eq!(s.view(c).pos, pos_pre);
    s.expect_effect(ally, EffectId::BOTTLE_REGENERATION);

    s.wait_effect_end(ally, EffectId::BOTTLE_REGENERATION);
    s.hero(ally).at(offset(c_pos, 600, 0)).set_pools(10, 0);
    s.hero(c).use_item_on("item_bottle", ally);
    s.wait_for_effect(ally, EffectId::BOTTLE_REGENERATION, 3.s());
    assert!(s.view(c).pos.x > pos_pre.x + Fixed::from_int(150));
}

#[test]
fn partisans_brand_boosts_hero_spell_damage_and_skips_lane_creeps() {
    let tier = neutral_tier_of("item_partisans_brand").unwrap();
    let (mut s, [tinker, foe]) = TestServer::arena([
        Seat::rad(HeroId::TINKER)
            .level(15)
            .learn(AbilityId::LASER, 4),
        Seat::dire(HeroId::PUDGE).east(250).level(15),
    ])
    .seed(211)
    .build();
    let plain = s
        .measure(tinker, |s| {
            s.hero(tinker).cast_on(AbilityId::LASER, foe).until_hit();
        })
        .damaged(foe)
        .total();
    s.hero(tinker)
        .equip_neutral(tier, "item_partisans_brand", None, false)
        .refresh_hero(true, true);
    let branded = s
        .measure(tinker, |s| {
            s.hero(tinker).cast_on(AbilityId::LASER, foe).until_hit();
        })
        .damaged(foe)
        .total();
    assert!(branded > plain + 10);

    s.create_creeps(tinker, true, offset(ARENA_WEST, 0, 200));
    let creep = s
        .view_of(tinker)
        .units()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::CreepMelee)
        .unwrap()
        .id;
    s.hero(tinker).refresh_hero(true, true);
    let creep_dmg = s
        .measure(tinker, |s| {
            s.hero(tinker).cast_on(AbilityId::LASER, creep).until_hit();
        })
        .damaged_unit(creep)
        .total();
    assert_eq!(creep_dmg, plain);
}

#[test]
fn dandelion_amulet_and_ceremonial_robe_scale_with_dormant_curio() {
    let tier_da = neutral_tier_of("item_dandelion_amulet").unwrap();
    let mut lost = [0; 2];
    for (idx, with_curio) in [false, true].into_iter().enumerate() {
        let (mut s, [rad, dire]) = TestServer::arena([
            Seat::rad(HeroId::SVEN),
            Seat::dire(HeroId::LION)
                .east(200)
                .level(15)
                .items(["item_dagon", "item_kaya"]),
        ])
        .seed(301)
        .build();
        s.hero(rad)
            .equip_neutral(tier_da, "item_dandelion_amulet", None, with_curio);
        let hp0 = s.view(rad).hp;
        s.hero(dire).use_item_on("item_dagon", rad).until_cast();
        lost[idx] = hp0 - s.view(rad).hp;
    }
    // The block comes off before magic resistance, as Infused Raindrops' does (see
    // `dotaoss_bug_infused_raindrop_blocks_magical_damage_before_resistance`): the curio's +30 % raises
    // the 300 block by 90, which saves 90 × (1 - 0.26998) = 65.70 health; each loss is whole health,
    // so the difference is within one of that.
    assert!(lost[0] > 0, "lost={lost:?}");
    assert!((65..=67).contains(&(lost[0] - lost[1])), "lost={lost:?}");

    let tier_cr = neutral_tier_of("item_ceremonial_robe").unwrap();
    let mut lowered = [Fixed::ZERO; 2];
    for (idx, with_curio) in [false, true].into_iter().enumerate() {
        let (mut s, [rad, dire]) = TestServer::arena([
            Seat::rad(HeroId::SVEN).level(15),
            Seat::dire(HeroId::PUDGE).east(200).level(15),
        ])
        .seed(302)
        .build();
        let mr0 = s.view(dire).magic_resist;
        s.hero(rad)
            .equip_neutral(tier_cr, "item_ceremonial_robe", None, with_curio);
        s.advance(150.ms());
        lowered[idx] = mr0 - s.view(dire).magic_resist;
    }
    assert!(lowered[0] > Fixed::ZERO && lowered[1] > lowered[0]);
}

#[test]
fn tumblers_toy_damage_mute_and_hivemind_cross_team_scaling() {
    let tier_tt = neutral_tier_of("item_pogo_stick").unwrap();
    let (mut st, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(15)
            .neutral(tier_tt, "item_pogo_stick", None),
        Seat::dire(HeroId::PUDGE).east(120).level(15),
    ])
    .seed(303)
    .build();
    st.hero(dire).attack(rad).until_hit();
    st.hero(dire).at(arena_east(500)).hold();
    st.hero(rad)
        .try_order(Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::None,
        })
        .expect_any_rejected();
    st.advance(3.1.s());
    let pos0 = st.view(rad).pos;
    st.hero(rad).use_slot_on(ItemSlot::NEUTRAL, Target::None);
    st.advance(0.5.s());
    assert_ne!(st.view(rad).pos, pos0);

    // Helm of the Hivemind grows across both teams.
    let tier_hh = neutral_tier_of("item_helm_of_the_hivemind").unwrap();
    let (mut sh, [rh, dh]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(10)
            .learn(AbilityId::STORM_BOLT, 1),
        Seat::dire(HeroId::PUDGE).east(300).level(10),
    ])
    .seed(304)
    .build();
    let hp_base = sh.view(rh).max_hp;
    sh.hero(rh)
        .equip_neutral(tier_hh, "item_helm_of_the_hivemind", None, false);
    let hp_one = sh.view(rh).max_hp;
    sh.hero(dh)
        .equip_neutral(tier_hh, "item_helm_of_the_hivemind", None, false);
    let hp_two = sh.view(rh).max_hp;
    assert!(hp_one < hp_base && hp_two < hp_one);
}

#[test]
fn spellslinger_recovers_zero_mana_for_blood_magic_hp_cast() {
    let tier_ss = neutral_tier_of("item_spellslinger").unwrap();
    let (mut s, [ds, _]) = TestServer::builder()
        .arena_defaults()
        .seed(305)
        .ability_draft(vec![
            DraftedKit {
                slot: SlotId::of::<0>(),
                abilities: vec![AbilityId::SURGE, AbilityId::BLOOD_MAGIC],
            },
            DraftedKit {
                slot: SlotId::of::<1>(),
                abilities: vec![AbilityId::MEAT_HOOK],
            },
        ])
        .seats([
            Seat::rad(HeroId::DARK_SEER)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::SURGE, 1)
                .neutral(tier_ss, "item_spellslinger", None),
            Seat::dire(HeroId::PUDGE).east(400),
        ])
        .build();
    let (hp0, mp0) = (s.view(ds).hp, s.view(ds).mana);
    s.hero(ds).cast_on(AbilityId::SURGE, ds).until_cast();
    s.advance(700.ms());
    assert!(s.view(ds).hp < hp0 && s.view(ds).mana == mp0);
}

// =============================================================================
// 6. Targeted Regressions (Crozier, Buckler, Shiva's Vision, Bearing, Pipe)
// =============================================================================

#[test]
fn crellas_crozier_accumulates_movement_speed_stolen_from_sven() {
    let (mut s, [axe, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE).item("item_crellas_crozier"),
        Seat::dire(HeroId::SVEN).east(200),
    ])
    .build();
    assert_eq!(s.view(axe).move_speed, Fixed::from_int(315));
    s.hero(axe).use_item("item_crellas_crozier");
    s.advance(170.ms());
    // One 6% stack on activation and another a second later.
    assert_eq!(s.view(axe).move_speed, Fixed::from_int(315).scale_pct(106));
    s.advance(1.s());
    assert_eq!(s.view(axe).move_speed, Fixed::from_int(315).scale_pct(112));
}

#[test]
fn buckler_aura_does_not_buff_allied_lane_creeps() {
    let (mut s, [axe, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE).item("item_buckler"),
        Seat::dire(HeroId::SVEN).east(1200),
    ])
    .build();
    let creep = s.spawn_demo_melee_creep(axe, Team::Radiant, arena_east(120));
    s.unit(creep).root_self(10.s()).disarm_self(10.s());
    s.advance(400.ms());
    s.expect_no_effect(creep, EffectId::BUCKLER_EFFECT);
}

#[test]
fn shivas_guard_arctic_blast_vision_follows_caster() {
    let low_start = Vec2::from_ints(7906, 9400);
    let low_near = Vec2::from_ints(7906, 10338);
    let high_target = Vec2::from_ints(8192, 10624);
    let (mut s, [axe, lion]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .at(low_start)
            .facing(low_near)
            .items(["item_shivas_guard", "item_blink"]),
        Seat::dire(HeroId::LION).at(high_target),
    ])
    .with_fog()
    .night()
    .passive()
    .build();
    s.advance(150.ms());
    assert!(!s.can_see(axe, lion));
    s.hero(axe).use_item("item_shivas_guard").until_cast();
    s.hero(axe).use_item_on("item_blink", low_near).until_cast();
    s.wait_until(1.s(), "Arctic Blast reveals Lion uphill", |s| {
        s.can_see(axe, lion)
    });
}

#[test]
fn boots_of_bearing_endurance_slow_immunity_is_removed_by_basic_dispel() {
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
    s.wait_for_effect_from(axe, Inflictor::Item(item("item_nullifier")), 3.s());
    // Exclude passive Swiftness aura (`EffectId(119)`, undispellable, 15-tick linger).
    let remaining: Vec<EffectId> = s
        .view(axe)
        .effects
        .iter()
        .filter(|e| {
            e.inflictor == Some(Inflictor::Item(bob)) && e.id != EffectId(119) && e.time.is_some()
        })
        .map(|e| e.id)
        .collect();
    assert!(remaining.is_empty(), "{remaining:?}");
}

#[test]
fn pipe_barrier_applies_to_invulnerable_allies() {
    let (mut s, [sven, axe, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item("item_pipe"),
        Seat::rad(HeroId::AXE).east(200).item(ItemId::CYCLONE),
        Seat::dire(HeroId::LION).east(500),
    ])
    .immortal_heroes(true)
    .build();
    s.hero(axe).use_item_on(ItemId::CYCLONE, axe).until_cast();
    s.wait_status(axe, StatusFlags::INVULNERABLE);
    s.hero(sven).use_item("item_pipe").until_cast();
    let pipe = item("item_pipe");
    assert!(s.view(axe).effects.iter().any(|e| {
        e.inflictor == Some(Inflictor::Item(pipe))
            && e.id == EffectId::PIPE_BARRIER
            && e.stacks.is_none()
    }));
    assert!(s.view(axe).barrier_remaining(EffectId::PIPE_BARRIER) > 0);
}

#[test]
fn shivas_guard_arctic_blast_grants_flying_vision_up_river_bank() {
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
    assert!(!s.can_see(axe, lion));
    s.hero(axe).use_item("item_shivas_guard").until_cast();
    s.wait_until(1.s(), "Arctic Blast grants 800r flying vision", |s| {
        s.can_see(axe, lion)
    });
}

/// Assault Cuirass's positive armor aura keeps reaching units asleep under Song of the Siren.
#[test]
fn dotaoss_bug_assault_cuirass_aura_persists_while_invulnerable() {
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [naga, spectre]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_naga_siren"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("naga_siren_song_of_the_siren"), 1)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_spectre"))
            .east(300)
            .level(15)
            .item("item_assault")
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    let arm_before = s.observe(spectre).armor.into_inner();
    s.hero(naga).cast(ab("naga_siren_song_of_the_siren"));
    // Observe after the aura linger has elapsed. Song changes neither agility nor
    // the +5 armor aura, so the same fixed-point inputs must give exactly zero change.
    s.advance(1.5.s());
    s.observe(spectre).invulnerable.assert_true();
    s.observe(spectre).armor.assert_eq(arm_before);
}

#[test]
fn item_effects_tell_the_speed_they_change() {
    // Dota 7029 writes `MODIFIER_PROPERTY_MOVESPEED_BONUS_PERCENTAGE` into the tooltip of each. Read
    // off a hero of 325 and of 315 speed: 357.5 under Kobold Cup, 236.25 under Witch Blade, 252
    // under Eye of Skadi, 344.5 and 296.1 under one stack of Crella's Crozier.
    use dotaoss_core::{Laying, effect_stat};
    let (mut s, [sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item(ItemId::SKADI),
        Seat::dire(HeroId::AXE).east(150),
    ])
    .passive()
    .build();
    s.hero(sven).attack(axe).until_hit_on(axe);
    s.advance(100.ms());
    // Control: the slow itself works, and by as much.
    assert_eq!(s.view(axe).move_speed, Fixed::from_int(252));
    let told = [
        (EffectId::KOBOLD_CUP, "item_kobold_cup"),
        (EffectId::WITCH_BLADE_SLOW, "item_witch_blade"),
        (EffectId::SKADI_SLOW, "item_skadi"),
        (
            EffectId::CRELLAS_CROZIER_MOVESPEED_BUFF,
            "item_crellas_crozier",
        ),
        (
            EffectId::CRELLAS_CROZIER_MOVESPEED_DEBUFF,
            "item_crellas_crozier",
        ),
    ]
    .map(|(effect, item_key)| {
        let laying = Laying::unbonused(0).with_item(item(item_key), 1, 0);
        effect_stat(effect, &laying).map(|stat| stat.delta.move_speed_bp / 100)
    });
    assert_eq!(told, [Some(10), Some(-25), Some(-20), Some(6), Some(-6)]);
}

fn arena<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats).passive().build()
}

/// Lion with `item` beside Sven, who is a third of a second into his own Eul's Scepter with 200
/// health and 20 mana left.
fn beside_a_cycloned_ally(item: &str) -> (TestServer, SeatHandle, SeatHandle) {
    let (mut s, [holder, ally]) = arena([
        Seat::rad(HeroId::LION).level(25).item(item),
        Seat::rad(HeroId::SVEN)
            .offset(250, 0)
            .level(5)
            .item("item_cyclone"),
    ]);
    s.hero(ally).use_item_on("item_cyclone", ally).until_cast();
    s.wait_effect(ally, EffectId::CYCLONE);
    s.advance(300.ms());
    s.hero(ally).set_vitals(Some(200), Some(20));
    s.hero(holder).use_item(item).until_cast();
    s.advance(100.ms());
    s.observe(ally).has_effect(EffectId::CYCLONE).assert_true();
    (s, holder, ally)
}

/// Live: 202 health in the cyclone, 455 on the tick after Mekansm.
#[test]
#[ignore = "pv3 RED: Mekansm passes over an ally in a cyclone"]
fn mekansm_heals_an_ally_in_a_cyclone() {
    let (s, _, ally) = beside_a_cycloned_ally("item_mekansm");
    s.observe(ally)
        .hp
        .assert_in(Interval::data("200 + 250 and regeneration", 450..=455));
}

/// Live: 202 health and 20 mana in the cyclone, 528 and 220 on the tick after Mend.
#[test]
#[ignore = "pv3 RED: Guardian Greaves pass over an ally in a cyclone"]
fn guardian_greaves_restore_an_ally_in_a_cyclone() {
    let (s, _, ally) = beside_a_cycloned_ally("item_guardian_greaves");
    s.observe(ally)
        .hp
        .assert_in(Interval::data("200 + 325 and regeneration", 525..=530));
    s.observe(ally)
        .mana
        .assert_in(Interval::data("20 + 200 and regeneration", 220..=223));
}

/// Live: 20 mana in the cyclone, 170 after Replenish Mana.
#[test]
#[ignore = "pv3 RED: Arcane Boots pass over an ally in a cyclone"]
fn arcane_boots_restore_mana_to_an_ally_in_a_cyclone() {
    let (s, _, ally) = beside_a_cycloned_ally("item_arcane_boots");
    s.observe(ally)
        .mana
        .assert_in(Interval::data("20 + 150 and regeneration", 170..=173));
}

/// Live: `modifier_item_crimson_guard_extra` runs its 7 s on the cycloned ally, who comes down with
/// the guard still up.
#[test]
#[ignore = "pv3 RED: Crimson Guard passes over an ally in a cyclone"]
fn crimson_guard_covers_an_ally_in_a_cyclone() {
    let (s, _, ally) = beside_a_cycloned_ally("item_crimson_guard");
    s.observe(ally)
        .has_effect(EffectId::CRIMSON_GUARD_EXTRA)
        .assert_true();
}

/// Live: the active of Drums of Endurance runs its 6 s on the cycloned ally.
#[test]
#[ignore = "pv3 RED: Drums of Endurance pass over an ally in a cyclone"]
fn drums_of_endurance_haste_an_ally_in_a_cyclone() {
    let (s, _, ally) = beside_a_cycloned_ally("item_ancient_janggo");
    s.observe(ally)
        .has_effect(EffectId::ANCIENT_JANGGO_ACTIVE)
        .assert_true();
}

/// Whether the active `effect` of `item` lies on an allied lane creep, beside a hero who wears it.
fn active_reaches_a_lane_creep(item: &str, effect: EffectId) -> dotaoss_testkit::Observed<bool> {
    let (mut s, [holder, ally]) = arena([
        Seat::rad(HeroId::LION).level(25).item(item),
        Seat::rad(HeroId::SVEN).offset(250, 0),
    ]);
    let creep = s.spawn_demo_melee_creep(holder, Team::Radiant, arena_offset(0, 250));
    s.advance(100.ms());
    s.hero(holder).use_item(item).until_cast();
    s.advance(100.ms());
    s.observe(ally).has_effect(effect).assert_true();
    s.observe(creep).has_effect(effect)
}

/// Live: heroes, their illusions and what a player controls got it. A lane creep and a siege engine
/// that nobody controls stood beside them, wore the aura and got no active.
#[test]
#[ignore = "pv3 RED: the active of Drums of Endurance speeds lane creeps up"]
fn drums_of_endurance_active_passes_over_lane_creeps() {
    active_reaches_a_lane_creep("item_ancient_janggo", EffectId::ANCIENT_JANGGO_ACTIVE)
        .assert_false();
}

/// Live: a lane creep and a siege engine in a player's hands got it, the same two without an owner
/// did not.
#[test]
#[ignore = "pv3 RED: the active of Boots of Bearing speeds lane creeps up"]
fn boots_of_bearing_active_passes_over_lane_creeps() {
    active_reaches_a_lane_creep("item_boots_of_bearing", EffectId::BOOTS_OF_BEARING_ACTIVE)
        .assert_false();
}

/// Live: of the auras on an ally in a cyclone Vladmir's and Assault Cuirass's are renewed, those of
/// Mekansm, Pipe, Drums and Buckler lapse.
#[test]
#[ignore = "pv3 RED: the aura of Vladmir's Offering lapses on an ally in a cyclone"]
fn vladmirs_aura_holds_an_ally_in_a_cyclone() {
    let (mut s, [_, ally]) = arena([
        Seat::rad(HeroId::LION).items(["item_vladmir", "item_assault"]),
        Seat::rad(HeroId::SVEN).offset(250, 0).item("item_cyclone"),
    ]);
    s.advance(500.ms());
    s.observe(ally)
        .has_effect(EffectId::VLADMIR_AURA)
        .assert_true();
    s.hero(ally).use_item_on("item_cyclone", ally).until_cast();
    s.advance(1.5.s());
    s.observe(ally).has_effect(EffectId::CYCLONE).assert_true();
    s.observe(ally)
        .has_effect(EffectId::ASSAULT_POSITIVE_ARMOR)
        .assert_true();
    s.observe(ally)
        .has_effect(EffectId::VLADMIR_AURA)
        .assert_true();
}
