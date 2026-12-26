//! converter RED tests (`DC-348`..`DC-357`).
//!
//! Covers:
//! - `DC-348`: Riki Cloak and Dagger bonus move speed while faded and revealed by True Sight
//! - `DC-349`: Hand-listed non-piercing enemy slows suppressed by Debuff Immunity
//! - `DC-350`: Roshan migration speed exceeds the 550 move-speed cap via unbounded pace
//! - `DC-351`: Full-vision illusions (Dark Portrait and Vengeance Illusion) keep hero vision
//! - `DC-352`: Terrorblade Metamorphosis adds bonus attack range instead of overwriting base range
//! - `DC-353`: Teleportation Shield and Reactive Armor Bomb barriers preserve ability inflictor
//! - `DC-354`: Vengeful Spirit Wave of Terror buff adds stolen armor without bogus move speed
//! - `DC-355`: Naga Siren `ENSNARE` `AbilityView::on` reflects `REEL_IN_AD` alt-cast toggle
//! - `DC-356`: `resolve_cast_or_use` uses `effective_targeting` for Scepter point-only casts
//! - `DC-357`: Windup aggro (`nearest_faced`) skips invulnerable units for attackable enemies

use crate::support::{
    AbilitySpec, CLS_CREEP_LANE, CLS_ROSHAN, DOTA_UM_SPECTATOR_UNIT_ORDERS, DeltaEnt, ExtraTick,
    HERO_ANTIMAGE, HERO_GRIMSTROKE, HERO_HOODWINK, HERO_LINA, HERO_NAGA_SIREN, HERO_QUEEN_OF_PAIN,
    HERO_RIKI, HERO_VENGEFUL, HeroClass, HeroSpec, ModSpec, NpcSpec, S2_DEBUFF_IMMUNE,
    S2_INVISIBLE, S2_INVULNERABLE, ST_ACTIVE_MODIFIERS, SVC_UPDATE_STRING_TABLE, SyntheticDemo,
    TEAM_DIRE, TEAM_NEUTRAL, TEAM_RADIANT, Val, convert_and_validate, encode_order_cast_target,
    update_string_table,
};
use dotadem::Handle;
use dotaoss_proto::{
    AbilityId, Aim, BarrierKind, EffectId, Fixed, HeroId, Inflictor, Order, RecordedOrder,
    StatusFlags, Target, UnitActionPhase, UnitKind, UnitView, WorldView,
};

const HERO_FURION: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Furion",
    valve_id: 53,
};

const HERO_SHREDDER: HeroClass = HeroClass {
    class_name: "CDOTA_Unit_Hero_Shredder",
    valve_id: 98,
};

fn handle_raw(idx: u32) -> u32 {
    Handle::new(idx, 1).raw()
}

fn find_hero(snapshots: &[WorldView], tick_idx: usize, hero: HeroId) -> &UnitView {
    snapshots[tick_idx]
        .units
        .iter()
        .find(|u| u.hero == Some(hero))
        .unwrap_or_else(|| panic!("expected hero {hero:?} at snapshot {tick_idx}"))
}

// ============================================================================
// DC-348: Riki Cloak and Dagger keeps bonus move speed while faded & revealed
// ============================================================================

#[test]
#[ignore = "pv3 RED: scripted_modifiers guards Riki Cloak and Dagger bonus move speed on context.unseen instead of faded, stripping move speed under enemy True Sight"]
fn riki_cloak_and_dagger_keeps_bonus_move_speed_when_revealed_by_truesight() {
    let mut demo = SyntheticDemo::new(HERO_RIKI, HERO_LINA);
    demo.rad_hero.move_speed = 315;
    demo.rad_hero.state64 = S2_INVISIBLE;
    let cloak_h = demo.give_rad_ability(200, "riki_backstab", 3);
    let _talent_h =
        demo.give_rad_ability(201, dotaoss_core::Talent::CloakAndDaggerMoveSpeed.key(), 1);
    let mod_invis = demo.add_modifier_name("modifier_invisible");
    let mod_ts = demo.add_modifier_name("modifier_truesight");

    let rad_h = handle_raw(demo.rad_hero.idx);
    let dire_h = handle_raw(demo.dire_hero.idx);

    // Tick 0: Riki is faded and unrevealed (sanity control: L10 +10% Cloak MS applies).
    let mut cloak_mod = ModSpec::new(rad_h, 0, mod_invis);
    cloak_mod.caster_handle = Some(rad_h);
    cloak_mod.ability_handle = Some(cloak_h);
    cloak_mod.ability_level = 3;
    cloak_mod.creation_time = 98.0;
    cloak_mod.duration = -1.0;
    cloak_mod.subtle = Some(true);
    cloak_mod.fade_time = Some(0.0);
    let cloak_bytes = cloak_mod.encode();
    demo.modifiers.push(cloak_mod);

    // Tick 1: Enemy hero reveals Riki with True Sight (Source 2 clears `unit_state::INVISIBLE`
    // while `modifier_invisible` remains active and faded).
    let mut truesight = ModSpec::new(rad_h, 1, mod_ts);
    truesight.caster_handle = Some(dire_h);
    truesight.creation_time = 100.0;
    truesight.duration = 10.0;
    let ts_bytes = truesight.encode();
    let ts_update = update_string_table(
        ST_ACTIVE_MODIFIERS,
        &[(0, "0", Some(&cloak_bytes)), (1, "1", Some(&ts_bytes))],
    );
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3030,
        ops: vec![DeltaEnt::Update(
            demo.rad_hero.idx,
            vec![(&[4], Val::U64(0))],
        )],
        msgs: vec![(SVC_UPDATE_STRING_TABLE, ts_update)],
    });

    let decoded = convert_and_validate(demo.build());
    assert!(
        decoded.snapshots.len() >= 2,
        "expected baseline and revealed snapshots"
    );

    let unseen_ms = find_hero(&decoded.snapshots, 0, HeroId::RIKI).move_speed;
    assert!(
        unseen_ms > Fixed::from_int(330),
        "sanity control: faded unrevealed Riki with L10 talent should gain Cloak and Dagger move speed (got {unseen_ms})"
    );

    let revealed_ms = find_hero(&decoded.snapshots, 1, HeroId::RIKI).move_speed;
    assert_eq!(
        revealed_ms, unseen_ms,
        "faded Riki revealed by enemy True Sight must retain Cloak and Dagger bonus move speed \
         (got {revealed_ms}, expected {unseen_ms})"
    );
}

// ============================================================================
// DC-349: Hand-listed non-piercing enemy slows suppressed by Debuff Immunity
// ============================================================================

#[test]
#[ignore = "pv3 RED: scripted_modifiers hand-listed enemy slows (hunters_mark, plasma_field_slow, noxious_plague_secondary) omit !context.debuff_immune"]
fn hand_listed_non_piercing_enemy_slows_suppressed_by_debuff_immunity() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_HOODWINK);
    demo.rad_hero.move_speed = 300;
    let mod_mark = demo.add_modifier_name("modifier_hoodwink_hunters_mark");
    let mod_plasma = demo.add_modifier_name("modifier_razor_plasma_field_slow");
    let mod_plague = demo.add_modifier_name("modifier_venomancer_noxious_plague_secondary");

    let rad_h = handle_raw(demo.rad_hero.idx);
    let dire_h = handle_raw(demo.dire_hero.idx);

    for (idx, (mclass, stacks)) in [(mod_mark, 0), (mod_plasma, 25), (mod_plague, 0)]
        .into_iter()
        .enumerate()
    {
        let mut m = ModSpec::new(rad_h, idx as i32, mclass);
        m.caster_handle = Some(dire_h);
        m.ability_level = 1;
        m.stack_count = stacks;
        m.creation_time = 99.0;
        m.duration = 8.0;
        demo.modifiers.push(m);
    }

    // Tick 1: Radiant hero activates Debuff Immunity (Black King Bar).
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3030,
        ops: vec![DeltaEnt::Update(
            demo.rad_hero.idx,
            vec![(&[4], Val::U64(S2_DEBUFF_IMMUNE))],
        )],
        msgs: Vec::new(),
    });

    let decoded = convert_and_validate(demo.build());
    assert!(
        decoded.snapshots.len() >= 2,
        "expected pre-BKB and BKB snapshots"
    );

    let slowed_ms = find_hero(&decoded.snapshots, 0, HeroId::LINA).move_speed;
    assert!(
        slowed_ms < Fixed::from_int(250),
        "sanity control: non-BKB hero should be slowed by hand-listed enemy debuffs (got {slowed_ms})"
    );

    let bkb_hero = find_hero(&decoded.snapshots, 1, HeroId::LINA);
    assert_ne!(
        bkb_hero.statuses.bits & StatusFlags::DEBUFF_IMMUNE,
        0,
        "sanity control: hero must have StatusFlags::DEBUFF_IMMUNE on tick 1"
    );
    assert_eq!(
        bkb_hero.move_speed,
        Fixed::from_int(300),
        "Debuff Immune hero must not be slowed by non-piercing hunters_mark, plasma_field_slow, \
         or noxious_plague_secondary (got {}, expected 300)",
        bkb_hero.move_speed
    );
}

// ============================================================================
// DC-350: Roshan migration speed exceeds 550 cap via unbounded pace
// ============================================================================

#[test]
#[ignore = "pv3 RED: derived_stats adds Roshan migration stop bonus speed without setting active.unbounded = true, clamping migrating Roshan at 550 MS"]
fn roshan_migration_speed_exceeds_move_speed_cap() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
    let rosh_name = demo.add_entity_name("npc_dota_roshan");
    let mod_moving = demo.add_modifier_name("modifier_roshan_moving");
    let mod_grab = demo.add_modifier_name("modifier_roshan_grab_self");

    let rosh_idx = 180u32;
    let rosh_h = handle_raw(rosh_idx);
    let mut roshan = NpcSpec::new(rosh_idx, CLS_ROSHAN, TEAM_NEUTRAL, (0.0, 0.0));
    roshan.entity_name_idx = Some(rosh_name);
    roshan.hp = 6000;
    roshan.max_hp = 6000;
    demo.npcs.push(roshan);

    // Tick 0: Roshan starts migrating with 1 grab interrupt (`stops == 1`).
    let mut moving = ModSpec::new(rosh_h, 0, mod_moving);
    moving.caster_handle = Some(rosh_h);
    moving.creation_time = 99.0;
    moving.duration = -1.0;
    let moving_bytes = moving.encode();
    demo.modifiers.push(moving);

    let mut grab0 = ModSpec::new(rosh_h, 1, mod_grab);
    grab0.serial_num = 100;
    grab0.caster_handle = Some(rosh_h);
    grab0.creation_time = 99.0;
    grab0.duration = 2.0;
    demo.modifiers.push(grab0);

    // Ticks 1..=5: 5 more grab interrupts with distinct serial numbers (`stops == 6`, +300 MS ->
    // 645 MS, exceeding the 550 cap).
    for step in 1..=5u32 {
        let mut grab = ModSpec::new(rosh_h, 1, mod_grab);
        grab.serial_num = 100 + step as i32;
        grab.caster_handle = Some(rosh_h);
        grab.creation_time = 99.0 + step as f32;
        grab.duration = 2.0;
        let grab_bytes = grab.encode();
        let upd = update_string_table(
            ST_ACTIVE_MODIFIERS,
            &[(0, "0", Some(&moving_bytes)), (1, "1", Some(&grab_bytes))],
        );
        demo.extra_ticks.push(ExtraTick {
            server_tick: 3000 + step * 30,
            ops: Vec::new(),
            msgs: vec![(SVC_UPDATE_STRING_TABLE, upd)],
        });
    }

    let decoded = convert_and_validate(demo.build());
    assert!(
        decoded.snapshots.len() >= 6,
        "expected 6 snapshots across 6 stops"
    );

    let roshan_at = |tick_idx: usize| -> &UnitView {
        decoded.snapshots[tick_idx]
            .units
            .iter()
            .find(|u| u.kind == UnitKind::Roshan)
            .unwrap_or_else(|| panic!("expected Roshan at snapshot {tick_idx}"))
    };

    let migration = &dotaoss_core::ROSHAN_MIGRATION;
    let ms_stop1 = roshan_at(0).move_speed;
    let ms_stop2 = roshan_at(1).move_speed;
    assert_eq!(
        ms_stop2 - ms_stop1,
        Fixed::from_int(migration.speed_per_stop),
        "sanity control: each migration interrupt should add +{} MS below cap \
         (stop1={ms_stop1}, stop2={ms_stop2})",
        migration.speed_per_stop
    );

    let ms_stop6 = roshan_at(5).move_speed;
    let base_ms = ms_stop1 - Fixed::from_int(migration.speed_per_stop);
    let expected = base_ms + Fixed::from_int(migration.max_speed_bonus);
    assert!(
        expected > Fixed::from_int(550),
        "sanity control: max migration bonus must exceed 550 cap (expected {expected})"
    );
    assert_eq!(
        ms_stop6, expected,
        "migrating Roshan (`ModifierKind::Journey`) has unbounded move speed and must reach \
         {expected} instead of clamping at 550 (got {ms_stop6})"
    );
}

// ============================================================================
// DC-351: Full-vision illusions preserve hero vision instead of 800/400 clamp
// ============================================================================

#[test]
#[ignore = "pv3 RED: derived_stats clamps every non-Spectre illusion to standard_illusion_vision (800/400), stripping full hero vision from Vengeance Illusion and Grimstroke Dark Portrait"]
fn full_vision_illusions_preserve_hero_vision_radius() {
    let mut demo = SyntheticDemo::new(HERO_VENGEFUL, HERO_GRIMSTROKE);
    let mod_illu = demo.add_modifier_name("modifier_illusion");
    let mod_venge = demo.add_modifier_name("modifier_vengefulspirit_hybrid_special");
    let mod_dark = demo.add_modifier_name("modifier_grimstroke_scepter_buff");

    // Radiant Vengeful Spirit Scepter Vengeance Illusion (full vision = 1800 day).
    let venge_illu_idx = 181u32;
    let mut venge_illu = HeroSpec::new(venge_illu_idx, demo.rad_hero.class_id, TEAM_RADIANT, 0);
    venge_illu.pos = (100.0, 0.0);
    venge_illu.is_phantom = true;
    venge_illu.vision = Some((1800, 800));
    demo.extra_heroes.push(venge_illu);

    let venge_illu_h = handle_raw(venge_illu_idx);
    demo.modifiers.push(ModSpec::new(venge_illu_h, 0, mod_illu));
    demo.modifiers
        .push(ModSpec::new(venge_illu_h, 1, mod_venge));

    // Dire Grimstroke Dark Portrait illusion of Radiant Vengeful Spirit (full vision = 1800 day).
    let dark_illu_idx = 182u32;
    let mut dark_illu = HeroSpec::new(dark_illu_idx, demo.rad_hero.class_id, TEAM_DIRE, 1);
    dark_illu.pos = (300.0, 0.0);
    dark_illu.is_phantom = true;
    dark_illu.vision = Some((1800, 800));
    demo.extra_heroes.push(dark_illu);

    let dark_illu_h = handle_raw(dark_illu_idx);
    demo.modifiers.push(ModSpec::new(dark_illu_h, 2, mod_illu));
    demo.modifiers.push(ModSpec::new(dark_illu_h, 3, mod_dark));

    let decoded = convert_and_validate(demo.build());
    let view = &decoded.snapshots[0];

    let venge_view = view
        .units
        .iter()
        .find(|u| u.id.index() == venge_illu_idx)
        .expect("Vengeance Illusion must be present");
    assert!(
        venge_view
            .effects
            .iter()
            .any(|e| e.id == EffectId::ILLUSION),
        "sanity control: Vengeance Illusion must carry EffectId::ILLUSION"
    );

    let dark_view = view
        .units
        .iter()
        .find(|u| u.id.index() == dark_illu_idx)
        .expect("Dark Portrait illusion must be present");
    assert!(
        dark_view.effects.iter().any(|e| e.id == EffectId::ILLUSION),
        "sanity control: Dark Portrait must carry EffectId::ILLUSION"
    );

    assert_eq!(
        venge_view.vision_radius(),
        Some(Fixed::from_int(1800)),
        "Scepter Vengeance Illusion must preserve full 1800 daytime hero vision (got {:?})",
        venge_view.vision_radius()
    );
    assert_eq!(
        dark_view.vision_radius(),
        Some(Fixed::from_int(1800)),
        "Grimstroke Dark Portrait illusion must preserve full 1800 daytime hero vision (got {:?})",
        dark_view.vision_radius()
    );
}

// ============================================================================
// DC-352: Metamorphosis adds bonus_range instead of overwriting base_range
// ============================================================================

#[test]
#[ignore = "pv3 RED: scripted_modifiers overwrites self.base_range with tooltip_attack_range on modifier_terrorblade_metamorphosis instead of adding bonus_range to base attack range"]
fn metamorphosis_adds_bonus_attack_range_without_overwriting_ranged_base() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
    demo.rad_hero.attack_range = Some(670);
    let meta_h = demo.give_rad_ability(200, "terrorblade_metamorphosis", 1);
    let mod_meta = demo.add_modifier_name("modifier_terrorblade_metamorphosis");

    let rad_h = handle_raw(demo.rad_hero.idx);

    // Tick 1: Ranged Lina activates drafted Metamorphosis rank 1 (+300 bonus_range).
    let mut meta = ModSpec::new(rad_h, 0, mod_meta);
    meta.caster_handle = Some(rad_h);
    meta.ability_handle = Some(meta_h);
    meta.ability_level = 1;
    meta.creation_time = 100.5;
    meta.duration = 40.0;
    let meta_bytes = meta.encode();
    let meta_upd = update_string_table(ST_ACTIVE_MODIFIERS, &[(0, "0", Some(&meta_bytes))]);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3030,
        ops: Vec::new(),
        msgs: vec![(SVC_UPDATE_STRING_TABLE, meta_upd)],
    });

    let decoded = convert_and_validate(demo.build());
    assert!(
        decoded.snapshots.len() >= 2,
        "expected baseline and morphed snapshots"
    );

    let base_range = find_hero(&decoded.snapshots, 0, HeroId::LINA).attack_range;
    assert_eq!(
        base_range,
        Fixed::from_int(670),
        "sanity control: unmorphed Lina should have 670 base attack range"
    );

    let morphed_range = find_hero(&decoded.snapshots, 1, HeroId::LINA).attack_range;
    assert_eq!(
        morphed_range,
        Fixed::from_int(670 + 300),
        "Metamorphosis rank 1 must add +300 bonus_range to Lina's 670 base range (expected 970, \
         got {morphed_range})"
    );
}

// ============================================================================
// DC-353: Teleportation Shield & Reactive Armor Bomb preserve ability inflictor
// ============================================================================

#[test]
#[ignore = "pv3 RED: barriers::Worn::of_a_spell_that_tells_its_whole sets fallback ability=None for TELEPORTATION_SHIELD and REACTIVE_ARMOR_BOMB, dropping BarrierView::inflictor when ability_handle is absent"]
fn teleportation_shield_and_reactive_armor_bomb_barriers_preserve_ability_inflictor() {
    let mut demo = SyntheticDemo::new(HERO_FURION, HERO_SHREDDER);
    let mod_tp = demo.add_modifier_name("modifier_furion_teleport_shield");
    let mod_bomb = demo.add_modifier_name("modifier_shredder_reactive_armor_bomb");

    let rad_h = handle_raw(demo.rad_hero.idx);
    let dire_h = handle_raw(demo.dire_hero.idx);

    let mut tp_shield = ModSpec::new(rad_h, 0, mod_tp);
    tp_shield.caster_handle = Some(rad_h);
    tp_shield.armor = Some(250);
    tp_shield.creation_time = 99.0;
    tp_shield.duration = 10.0;
    demo.modifiers.push(tp_shield);

    let mut bomb_shield = ModSpec::new(dire_h, 1, mod_bomb);
    bomb_shield.caster_handle = Some(dire_h);
    bomb_shield.armor = Some(300);
    bomb_shield.creation_time = 99.0;
    bomb_shield.duration = 8.0;
    demo.modifiers.push(bomb_shield);

    let decoded = convert_and_validate(demo.build());
    let furion = find_hero(&decoded.snapshots, 0, HeroId::FURION);
    let shredder = find_hero(&decoded.snapshots, 0, HeroId::SHREDDER);

    let tp_bar = furion
        .barriers
        .iter()
        .find(|b| b.effect == Some(EffectId::TELEPORTATION_SHIELD))
        .expect("sanity control: TELEPORTATION_SHIELD barrier must be projected");
    assert_eq!(tp_bar.kind, BarrierKind::All);
    assert_eq!(tp_bar.remaining, 250);

    let bomb_bar = shredder
        .barriers
        .iter()
        .find(|b| b.effect == Some(EffectId::REACTIVE_ARMOR_BOMB))
        .expect("sanity control: REACTIVE_ARMOR_BOMB barrier must be projected");
    assert_eq!(bomb_bar.kind, BarrierKind::All);
    assert_eq!(bomb_bar.remaining, 300);

    assert_eq!(
        tp_bar.inflictor,
        Some(Inflictor::Ability(AbilityId::TELEPORTATION)),
        "TELEPORTATION_SHIELD barrier must default inflictor to AbilityId::TELEPORTATION \
         when ability_handle is absent (got {:?})",
        tp_bar.inflictor
    );
    assert_eq!(
        bomb_bar.inflictor,
        Some(Inflictor::Ability(AbilityId::REACTIVE_ARMOR)),
        "REACTIVE_ARMOR_BOMB barrier must default inflictor to AbilityId::REACTIVE_ARMOR \
         when ability_handle is absent (got {:?})",
        bomb_bar.inflictor
    );
}

// ============================================================================
// DC-354: Wave of Terror buff adds stolen armor and never alters move speed
// ============================================================================

#[test]
#[ignore = "pv3 RED: scripted_modifiers routes modifier_vengefulspirit_wave_of_terror_buff into delta.move_speed_bp and never reads LiveModifier::armor"]
fn vengeful_wave_of_terror_buff_adds_stolen_armor_without_move_speed() {
    let mut demo = SyntheticDemo::new(HERO_VENGEFUL, HERO_LINA);
    demo.rad_hero.move_speed = 295;
    let wave_h = demo.give_rad_ability(200, "vengefulspirit_wave_of_terror", 4);
    let mod_buff = demo.add_modifier_name("modifier_vengefulspirit_wave_of_terror_buff");

    let rad_h = handle_raw(demo.rad_hero.idx);

    // Tick 1: Vengeful Spirit gains L20 Wave of Terror steal buff with +6 stolen armor.
    let mut buff = ModSpec::new(rad_h, 0, mod_buff);
    buff.caster_handle = Some(rad_h);
    buff.ability_handle = Some(wave_h);
    buff.ability_level = 4;
    buff.armor = Some(6);
    buff.movement_speed = Some(15);
    buff.creation_time = 100.5;
    buff.duration = 8.0;
    let buff_bytes = buff.encode();
    let buff_upd = update_string_table(ST_ACTIVE_MODIFIERS, &[(0, "0", Some(&buff_bytes))]);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3030,
        ops: Vec::new(),
        msgs: vec![(SVC_UPDATE_STRING_TABLE, buff_upd)],
    });

    let decoded = convert_and_validate(demo.build());
    assert!(
        decoded.snapshots.len() >= 2,
        "expected baseline and buffed snapshots"
    );

    let before = find_hero(&decoded.snapshots, 0, HeroId::VENGEFUL_SPIRIT);
    let after = find_hero(&decoded.snapshots, 1, HeroId::VENGEFUL_SPIRIT);
    assert!(
        after
            .effects
            .iter()
            .any(|e| e.id == EffectId::WAVE_OF_TERROR_BUFF),
        "sanity control: Vengeful Spirit must carry EffectId::WAVE_OF_TERROR_BUFF on tick 1"
    );
    assert_eq!(
        after.armor,
        before.armor + Fixed::from_int(6),
        "WAVE_OF_TERROR_BUFF must add stolen armor (+6) to Vengeful Spirit (before={}, after={})",
        before.armor,
        after.armor
    );
    assert_eq!(
        after.move_speed, before.move_speed,
        "WAVE_OF_TERROR_BUFF steals armor and damage only and must not modify move speed \
         (before={}, after={})",
        before.move_speed, after.move_speed
    );
}

// ============================================================================
// DC-355: Naga Siren ENSNARE AbilityView::on reflects REEL_IN_AD alt-cast
// ============================================================================

#[test]
#[ignore = "pv3 RED: kit::read_hero_kit discards ability_autocast and omits REEL_IN_AD autocast propagation onto ENSNARE AbilityView::on"]
fn naga_siren_ensnare_on_reflects_reel_in_ad_alt_cast_toggle() {
    let mut demo = SyntheticDemo::new(HERO_NAGA_SIREN, HERO_LINA);
    let _ensnare_h = demo.give_rad_ability(200, "naga_siren_ensnare", 1);
    let reel_name = demo.add_entity_name("naga_siren_reel_in_ad");
    let mut reel_ab = AbilitySpec::new(201, reel_name, 1);
    reel_ab.hidden = true;
    reel_ab.autocast = true;
    demo.rad_hero.abilities.push(handle_raw(201));
    demo.abilities.push(reel_ab);

    let decoded = convert_and_validate(demo.build());
    let naga = find_hero(&decoded.snapshots, 0, HeroId::NAGA_SIREN);

    let ensnare = naga
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::ENSNARE)
        .expect("sanity control: ENSNARE must be on Naga Siren's ability bar");
    assert!(
        ensnare.on,
        "ENSNARE AbilityView::on must be true when paired REEL_IN_AD alt-cast is toggled on"
    );
}

// ============================================================================
// DC-356: resolve_cast_or_use uses effective_targeting for Scepter point-only
// ============================================================================

#[test]
#[ignore = "pv3 RED: orders::resolve_cast_or_use checks static ability_def instead of effective_targeting, leaving CAST_TARGET on Scepter Shadow Strike as illegal Target::Unit instead of Target::Pos"]
fn scepter_shadow_strike_unit_click_projects_to_target_position() {
    let mut demo = SyntheticDemo::new(HERO_QUEEN_OF_PAIN, HERO_LINA);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (500.0, 200.0);
    let _ss_h = demo.give_rad_ability(200, "queenofpain_shadow_strike", 4);
    let mod_scepter = demo.add_modifier_name("modifier_item_ultimate_scepter_consumed");

    let rad_h = handle_raw(demo.rad_hero.idx);
    let mut scep = ModSpec::new(rad_h, 0, mod_scepter);
    scep.caster_handle = Some(rad_h);
    scep.creation_time = 95.0;
    scep.duration = -1.0;
    demo.modifiers.push(scep);

    // Tick 1: Scepter Queen of Pain issues CAST_TARGET on the Dire hero (entity index 200).
    let order_msg = encode_order_cast_target(
        5,
        &[demo.rad_hero.idx as i32],
        200,
        demo.dire_hero.idx as i32,
    );
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3001,
        ops: Vec::new(),
        msgs: vec![(DOTA_UM_SPECTATOR_UNIT_ORDERS, order_msg)],
    });
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: Vec::new(),
        msgs: Vec::new(),
    });

    let decoded = convert_and_validate(demo.build());
    let qop = find_hero(&decoded.snapshots, 0, HeroId::QUEEN_OF_PAIN);
    let ss_view = qop
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::SHADOW_STRIKE)
        .expect("sanity control: SHADOW_STRIKE must be on QoP's ability bar");
    assert_eq!(
        ss_view.aim,
        Aim::Point,
        "sanity control: Scepter Shadow Strike must project Aim::Point on UnitView"
    );

    let cast_target = decoded
        .orders
        .iter()
        .find_map(|so| match so.order {
            RecordedOrder::Unit {
                order: Order::Cast { target, .. },
                ..
            } => Some(target),
            _ => None,
        })
        .expect("sanity control: Order::Cast must be emitted for Shadow Strike");
    assert!(
        matches!(cast_target, Target::Pos(_)),
        "Scepter Shadow Strike is ground-only (Aim::Point) in effective_targeting, so clicking an \
         enemy unit must resolve to Target::Pos instead of {cast_target:?}"
    );
}

// ============================================================================
// DC-357: Windup aggro (nearest_faced) skips invulnerable units
// ============================================================================

#[test]
#[ignore = "pv3 RED: aggro::nearest_faced checks hostile() without excluding INVULNERABLE/OUT_OF_GAME/UNTARGETABLE units, locking windup AggroView::target onto an invulnerable hero instead of an attackable enemy creep"]
fn windup_aggro_skips_invulnerable_unit_for_attackable_enemy() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_LINA);
    demo.rad_hero.pos = (0.0, 0.0);
    // Invulnerable Dire hero stands dead-ahead (0 degrees East) inside melee reach.
    demo.dire_hero.pos = (100.0, 0.0);
    demo.dire_hero.state64 = S2_INVULNERABLE;

    // Attackable Dire lane creep stands slightly off-axis (~9 degrees East-Northeast) in reach.
    let creep_idx = 185u32;
    let mut creep = NpcSpec::new(creep_idx, CLS_CREEP_LANE, TEAM_DIRE, (120.0, 20.0));
    creep.hp = 550;
    creep.max_hp = 550;
    demo.npcs.push(creep);

    // Tick 1: Radiant Anti-Mage enters attack windup (`m_NetworkActivity = 1503`) facing East.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(
            demo.rad_hero.idx,
            vec![(&[21], Val::I32(1503))],
        )],
        msgs: Vec::new(),
    });

    let decoded = convert_and_validate(demo.build());
    assert!(decoded.snapshots.len() >= 2, "expected windup snapshot");
    let snap = &decoded.snapshots[1];
    let am = find_hero(&decoded.snapshots, 1, HeroId::ANTIMAGE);
    let dire_hero_id = find_hero(&decoded.snapshots, 1, HeroId::LINA).id;
    let creep_id = snap
        .units
        .iter()
        .find(|u| u.id.index() == creep_idx)
        .expect("Dire creep must be present")
        .id;

    assert_eq!(
        am.action_phase().map(|p| p.phase),
        Some(UnitActionPhase::AttackWindup),
        "sanity control: Anti-Mage must be in AttackWindup on tick 1"
    );

    let am_aggro = snap
        .aggro
        .iter()
        .find(|a| a.unit == am.id)
        .expect("sanity control: winding-up Anti-Mage must emit AggroView");
    assert_ne!(
        am_aggro.target,
        Some(dire_hero_id),
        "windup aggro must not lock onto an invulnerable enemy hero ({dire_hero_id:?})"
    );
    assert_eq!(
        am_aggro.target,
        Some(creep_id),
        "windup aggro must select the attackable enemy creep ({creep_id:?}), got {:?}",
        am_aggro.target
    );
}
