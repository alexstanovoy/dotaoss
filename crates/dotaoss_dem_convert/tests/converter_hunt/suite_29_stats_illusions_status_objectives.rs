//! converter RED contract tests (`DC-298`..`DC-307`).
//!
//! Covers on-attack item slow stacking, illusion passive exclusions (Scarab Metabolism,
//! Leviathan's Catch, Refraction untold damage), Ability Draft Switch Stance attack range,
//! Meepo clone Shrine of Wisdom activation, overlapping hex base move speed and debuff-immunity
//! suppression, Firefly vs Jetpack flying-vision status flags, Song of the Siren
//! `SONG_SLEEP_ONLY` alongside Cyclone or banish, and Outpost capture hero attribution.

use crate::support::*;
use dotadem::Handle;
use dotaoss_proto::{
    EventKind, Fixed, ObjectiveReadiness, StatusFlags, Team, UnitKind, UnitView, WorldView,
};

fn find_hero(view: &WorldView, team: Team) -> &UnitView {
    view.units
        .iter()
        .find(|u| u.kind == UnitKind::Hero && u.team == team && !u.is_illusion)
        .expect("expected real hero unit")
}

/// DC-298: `ActiveStats::add_modifier` (`CataloguedModifier::Hit`, `scripted_modifiers.rs:690`)
/// additively stacks every on-attack item move-speed slow into `pace_slow` instead of taking
/// the strongest slow (`sums.laid_slow_bp.max(...)` in `dotaoss_world` `fold.rs:438`). A melee
/// hero (Axe, 315 base MS) slowed simultaneously by Orb of Corrosion (-8%) and Eye of Skadi
/// (-20%) is projected at -28% (226.8 MS) instead of -20% (252 MS).
#[test]
#[ignore = "pv3 RED: CataloguedModifier::Hit additively stacks on-attack item move slows (Orb of Corrosion + Eye of Skadi) instead of taking the maximum slow"]
fn on_attack_item_move_slows_take_maximum_without_stacking() {
    let run = |with_ooc: bool, with_skadi: bool| -> Fixed {
        let mut demo = SyntheticDemo::new(HERO_AXE, HERO_LINA);
        let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
        let dire_h = Handle::new(demo.dire_hero.idx, 1).raw();

        if with_ooc {
            let ooc_it = demo.give_dire_item(30, 0, "item_orb_of_corrosion");
            let ooc_name = demo.add_modifier_name("modifier_item_orb_of_corrosion_debuff");
            let mut m = ModSpec::new(rad_h, 0, ooc_name);
            m.caster_handle = Some(dire_h);
            m.ability_handle = Some(ooc_it);
            demo.modifiers.push(m);
        }
        if with_skadi {
            let skadi_it = demo.give_dire_item(31, 1, "item_skadi");
            let skadi_name = demo.add_modifier_name("modifier_item_skadi_slow");
            let mut m = ModSpec::new(rad_h, 1, skadi_name);
            m.caster_handle = Some(dire_h);
            m.ability_handle = Some(skadi_it);
            demo.modifiers.push(m);
        }

        let decoded = convert_and_validate(demo.build());
        find_hero(&decoded.snapshots[0], Team::Radiant).move_speed
    };

    let base_ms = run(false, false);
    let ooc_only = run(true, false);
    let skadi_only = run(false, true);
    let both = run(true, true);

    assert_eq!(
        base_ms,
        Fixed::from_int(315),
        "sanity: unbuffed Axe moves at 315 MS"
    );
    assert!(
        ooc_only < base_ms && ooc_only > skadi_only,
        "sanity: melee Axe under Orb of Corrosion alone (-8%) must sit between 315 and 252 MS (got {ooc_only})"
    );
    assert_eq!(
        skadi_only,
        Fixed::from_int(252),
        "sanity: melee Axe under Eye of Skadi alone (-20%) moves at 252 MS"
    );
    assert_eq!(
        both, skadi_only,
        "Orb of Corrosion (-8%) and Eye of Skadi (-20%) must not stack additively (got {both}, expected max slow {skadi_only})"
    );
}

/// DC-299: `add_scripted_modifier` arm `modifier_nyx_assassin_scarab_metabolism`
/// (`scripted_modifiers.rs:1240`) gates only on `!context.broken` and omits `!self.illusion`,
/// granting Nyx Assassin illusions full Scarab Metabolism bonus move speed (+35 MS at level 20)
/// contrary to `dotaoss_world` `stats/mod.rs:1975`.
#[test]
#[ignore = "pv3 RED: scripted_modifiers arm modifier_nyx_assassin_scarab_metabolism omits !self.illusion, granting Scarab Metabolism bonus move speed to Nyx illusions"]
fn nyx_assassin_illusion_does_not_gain_scarab_metabolism_move_speed() {
    let mut demo = SyntheticDemo::new(HERO_NYX_ASSASSIN, HERO_LINA);
    demo.rad_hero.level = 20;
    demo.rad_hero.move_speed = 300;
    let scarab_ab = demo.give_rad_ability(30, "nyx_assassin_scarab_metabolism", 1);

    let ill_idx = 20u32;
    let ill_h = Handle::new(ill_idx, 1).raw();
    let mut ill = HeroSpec::new(ill_idx, demo.rad_hero.class_id, TEAM_RADIANT, 0);
    ill.level = 20;
    ill.move_speed = 300;
    ill.replicating_hero = Some(Handle::new(demo.rad_hero.idx, 1).raw());
    demo.extra_heroes.push(ill);

    let scarab_name = demo.add_modifier_name("modifier_nyx_assassin_scarab_metabolism");
    let ill_name = demo.add_modifier_name("modifier_illusion");

    let mut real_m = ModSpec::new(Handle::new(demo.rad_hero.idx, 1).raw(), 0, scarab_name);
    real_m.caster_handle = Some(Handle::new(demo.rad_hero.idx, 1).raw());
    real_m.ability_handle = Some(scarab_ab);
    demo.modifiers.push(real_m);

    let mut ill_m = ModSpec::new(ill_h, 1, scarab_name);
    ill_m.caster_handle = Some(ill_h);
    ill_m.ability_handle = Some(scarab_ab);
    demo.modifiers.push(ill_m);

    let mut ill_tag = ModSpec::new(ill_h, 2, ill_name);
    ill_tag.caster_handle = Some(Handle::new(demo.rad_hero.idx, 1).raw());
    demo.modifiers.push(ill_tag);

    let decoded = convert_and_validate(demo.build());
    let snap = &decoded.snapshots[0];
    let real = find_hero(snap, Team::Radiant);
    let illusion = snap
        .units
        .iter()
        .find(|u| u.id.index() == ill_idx)
        .expect("sanity: Nyx illusion unit must exist");
    assert!(illusion.is_illusion, "sanity: unit must be an illusion");
    assert!(
        real.move_speed > Fixed::from_int(300),
        "sanity: real level-20 Nyx must gain Scarab Metabolism bonus MS: got {}",
        real.move_speed
    );
    assert_eq!(
        illusion.move_speed,
        Fixed::from_int(300),
        "Nyx illusion must not gain Scarab Metabolism bonus MS (real={}, illusion={})",
        real.move_speed,
        illusion.move_speed
    );
}

/// DC-300: `add_scripted_modifier` arm `modifier_tidehunter_leviathans_catch_stacks`
/// (`scripted_modifiers.rs:1169`) omits `!self.illusion`, adding Leviathan's Catch stack attack
/// range to Tidehunter illusions contrary to `dotaoss_world` `fold.rs:573`.
#[test]
#[ignore = "pv3 RED: scripted_modifiers arm modifier_tidehunter_leviathans_catch_stacks omits !self.illusion, granting Leviathan's Catch attack range to Tidehunter illusions"]
fn tidehunter_illusion_does_not_gain_leviathans_catch_attack_range() {
    let mut demo = SyntheticDemo::new(HERO_TIDEHUNTER, HERO_LINA);
    demo.rad_hero.attack_range = Some(150);
    let catch_name = demo.add_modifier_name("modifier_tidehunter_leviathans_catch_stacks");
    let ill_name = demo.add_modifier_name("modifier_illusion");

    let ill_idx = 20u32;
    let ill_h = Handle::new(ill_idx, 1).raw();
    let mut ill = HeroSpec::new(ill_idx, demo.rad_hero.class_id, TEAM_RADIANT, 0);
    ill.attack_range = Some(150);
    ill.replicating_hero = Some(Handle::new(demo.rad_hero.idx, 1).raw());
    demo.extra_heroes.push(ill);

    let mut real_m = ModSpec::new(Handle::new(demo.rad_hero.idx, 1).raw(), 0, catch_name);
    real_m.caster_handle = Some(Handle::new(demo.rad_hero.idx, 1).raw());
    real_m.stack_count = 10;
    demo.modifiers.push(real_m);

    let mut ill_m = ModSpec::new(ill_h, 1, catch_name);
    ill_m.caster_handle = Some(ill_h);
    ill_m.stack_count = 10;
    demo.modifiers.push(ill_m);

    let mut ill_tag = ModSpec::new(ill_h, 2, ill_name);
    ill_tag.caster_handle = Some(Handle::new(demo.rad_hero.idx, 1).raw());
    demo.modifiers.push(ill_tag);

    let decoded = convert_and_validate(demo.build());
    let snap = &decoded.snapshots[0];
    let real = find_hero(snap, Team::Radiant);
    let illusion = snap
        .units
        .iter()
        .find(|u| u.id.index() == ill_idx)
        .expect("sanity: Tidehunter illusion unit must exist");
    assert!(illusion.is_illusion, "sanity: unit must be an illusion");
    assert!(
        real.attack_range > Fixed::from_int(150),
        "sanity: real Tidehunter with 10 Leviathan's Catch stacks must gain bonus attack range: got {}",
        real.attack_range
    );
    assert_eq!(
        illusion.attack_range,
        Fixed::from_int(150),
        "Tidehunter illusion must not gain Leviathan's Catch attack range (real={}, illusion={})",
        real.attack_range,
        illusion.attack_range
    );
}

/// DC-301: `add_scripted_modifier` arm `modifier_templar_assassin_refraction_damage`
/// (`scripted_modifiers.rs:1340`) omits `!self.illusion`, adding untold Refraction bonus damage
/// to Templar Assassin illusions' shown `UnitView::attack_damage` contrary to `dotaoss_world`
/// `stats/mod.rs:1680`.
#[test]
#[ignore = "pv3 RED: scripted_modifiers arm modifier_templar_assassin_refraction_damage omits !self.illusion, inflating Templar Assassin illusion shown attack_damage"]
fn templar_assassin_illusion_does_not_gain_refraction_untold_damage() {
    let mut demo = SyntheticDemo::new(HERO_TEMPLAR_ASSASSIN, HERO_LINA);
    demo.rad_hero.damage = (60, 70, 0);
    let refr_ab = demo.give_rad_ability(30, "templar_assassin_refraction", 4);

    let ill_idx = 20u32;
    let ill_h = Handle::new(ill_idx, 1).raw();
    let mut ill = HeroSpec::new(ill_idx, demo.rad_hero.class_id, TEAM_RADIANT, 0);
    ill.damage = (60, 70, 0);
    ill.replicating_hero = Some(Handle::new(demo.rad_hero.idx, 1).raw());
    demo.extra_heroes.push(ill);

    let refr_name = demo.add_modifier_name("modifier_templar_assassin_refraction_damage");
    let ill_name = demo.add_modifier_name("modifier_illusion");

    let mut real_m = ModSpec::new(Handle::new(demo.rad_hero.idx, 1).raw(), 0, refr_name);
    real_m.caster_handle = Some(Handle::new(demo.rad_hero.idx, 1).raw());
    real_m.ability_handle = Some(refr_ab);
    real_m.ability_level = 4;
    real_m.stack_count = 6;
    demo.modifiers.push(real_m);

    let mut ill_m = ModSpec::new(ill_h, 1, refr_name);
    ill_m.caster_handle = Some(ill_h);
    ill_m.ability_handle = Some(refr_ab);
    ill_m.ability_level = 4;
    ill_m.stack_count = 6;
    demo.modifiers.push(ill_m);

    let mut ill_tag = ModSpec::new(ill_h, 2, ill_name);
    ill_tag.caster_handle = Some(Handle::new(demo.rad_hero.idx, 1).raw());
    demo.modifiers.push(ill_tag);

    let decoded = convert_and_validate(demo.build());
    let snap = &decoded.snapshots[0];
    let real = find_hero(snap, Team::Radiant);
    let illusion = snap
        .units
        .iter()
        .find(|u| u.id.index() == ill_idx)
        .expect("sanity: TA illusion must exist");
    assert!(illusion.is_illusion, "sanity: unit must be an illusion");
    assert!(
        real.attack_damage > 65,
        "sanity: real TA with rank-4 Refraction must gain untold bonus damage (got {})",
        real.attack_damage
    );
    assert_eq!(
        illusion.attack_damage, 65,
        "TA illusion must not gain Refraction untold bonus damage (real={}, illusion={})",
        real.attack_damage, illusion.attack_damage
    );
}

/// DC-302: `add_scripted_modifier` arm `modifier_troll_warlord_switch_stance`
/// (`scripted_modifiers.rs:1329`) hardcodes `self.base_range = Some(NPC_DOTA_HERO_TROLL_WARLORD.attack_range - 350)`
/// (`150`) instead of subtracting `bonus_range` (`350`) from the wearer's own base attack range
/// clamped to `150` (`dotaoss_world` `stats/mod.rs:2715`). In Ability Draft, Lina (base range
/// `670`) toggled into melee Switch Stance must have `320` attack range, not `150`.
#[test]
#[ignore = "pv3 RED: modifier_troll_warlord_switch_stance hardcodes Troll Warlord's 500-350=150 range instead of (wearer_base_range - 350).max(150) in Ability Draft"]
fn ability_draft_switch_stance_melee_subtracts_bonus_range_from_wearer_base_range() {
    let run = |melee_stance: bool| -> Fixed {
        let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
        demo.rad_hero.attack_range = Some(670);
        let sw_idx = 30u32;
        let sw_name = demo.add_entity_name("troll_warlord_switch_stance");
        let mut sw_ab = AbilitySpec::new(sw_idx, sw_name, 1);
        sw_ab.toggle_state = melee_stance;
        demo.abilities.push(sw_ab);
        let sw_h = Handle::new(sw_idx, 1).raw();
        demo.rad_hero.abilities.push(sw_h);

        let mod_name = demo.add_modifier_name("modifier_troll_warlord_switch_stance");
        let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
        let mut m = ModSpec::new(rad_h, 0, mod_name);
        m.caster_handle = Some(rad_h);
        m.ability_handle = Some(sw_h);
        demo.modifiers.push(m);

        let decoded = convert_and_validate(demo.build());
        find_hero(&decoded.snapshots[0], Team::Radiant).attack_range
    };

    let ranged_range = run(false);
    let melee_range = run(true);

    assert_eq!(
        ranged_range,
        Fixed::from_int(670),
        "sanity: Lina in ranged Switch Stance keeps 670 attack range"
    );
    assert_eq!(
        melee_range,
        Fixed::from_int(320),
        "Lina in melee Switch Stance must subtract 350 from her own 670 range (320), not hardcode Troll's 150 (got {melee_range})"
    );
}

/// DC-303: `project_objective_chats` (`source_events.rs:256`) passes only `hero_position(player)`
/// (the primary hero's position) into `WisdomClaim::sample`. When a Meepo clone stands inside
/// a Shrine of Wisdom and claims it while the primary Meepo hero stands across the map,
/// `nearby_shrine(view, primary_pos)` returns `None` and `EventKind::ShrineActivated` is dropped.
#[test]
#[ignore = "pv3 RED: project_objective_chats only checks primary hero position in WisdomClaim::sample, dropping EventKind::ShrineActivated when a Meepo clone claims a Shrine of Wisdom"]
fn meepo_clone_claiming_shrine_of_wisdom_emits_shrine_activated() {
    let mut demo = SyntheticDemo::new(HERO_MEEPO, HERO_LINA);
    demo.base_server_tick = 15_600;
    demo.game_start_time = 90.0;
    // Primary Meepo farms far away in Radiant base.
    demo.rad_hero.pos = (-6000.0, -6000.0);

    // Meepo clone stands right inside the Shrine of Wisdom at (100, 0).
    let dws_ab = demo.give_rad_ability(30, "meepo_divided_we_stand", 2);
    let clone_idx = 20u32;
    let mut clone = HeroSpec::new(clone_idx, demo.rad_hero.class_id, TEAM_RADIANT, 0);
    clone.pos = (100.0, 0.0);
    clone.is_clone = true;
    clone.abilities.push(dws_ab);
    demo.extra_heroes.push(clone);

    let shrine_cls = demo.register_npc_class("CDOTA_BaseNPC_XP_Fountain");
    let mut shrine = NpcSpec::new(50, shrine_cls, TEAM_NEUTRAL, (100.0, 0.0));
    shrine.hp = 100;
    shrine.max_hp = 100;
    demo.npcs.push(shrine);

    // Tick 15602: Radiant Meepo's wisdom counter increments and chat announces 280 XP.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 15_602,
        ops: vec![DeltaEnt::Update(3, vec![(&[2, 0, 4], Val::I32(1))])],
        msgs: vec![(DOTA_UM_CHAT_EVENT, encode_chat_event_wisdom(0, 280))],
    });

    let decoded = convert_and_validate(demo.build());
    assert!(
        decoded.snapshots[0]
            .units
            .iter()
            .any(|u| u.id.index() == 50 && u.kind == UnitKind::Shrine),
        "sanity: Shrine of Wisdom must be projected"
    );
    assert!(
        decoded.snapshots[0]
            .units
            .iter()
            .any(|u| u.id.index() == clone_idx && !u.is_illusion),
        "sanity: Meepo clone must be projected as a real Hero unit"
    );
    let shrine_ready = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.id.index() == 50)
        .unwrap()
        .objective_ready;
    assert_eq!(
        shrine_ready,
        Some(ObjectiveReadiness {
            radiant: true,
            dire: true,
        }),
        "sanity: Shrine of Wisdom must be ready before activation"
    );

    let activated = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .find(|ev| {
            matches!(
                ev,
                EventKind::ShrineActivated {
                    unit,
                    team: Team::Radiant,
                    xp: 280,
                    ..
                } if unit.index() == 50
            )
        });
    assert!(
        activated.is_some(),
        "Meepo clone claiming a Shrine of Wisdom while primary Meepo is across the map must emit EventKind::ShrineActivated"
    );
}

/// DC-304: `scripted_modifiers.rs:658,1487` overwrites `self.pace_base = Some(speed)` instead
/// of taking `.min()` (`dotaoss_world` `fold.rs:391`), and the hand-listed hex arms
/// (`modifier_lion_voodoo`, `modifier_shadow_shaman_voodoo`, `modifier_hexxed`) omit
/// `!context.debuff_immune`. When Scythe of Vyse (140 MS) is applied alongside Shadow Shaman
/// Voodoo (100 MS), move speed rises from 100 to 140; and a Debuff-Immune hero wearing
/// `modifier_lion_voodoo` is falsely slowed to 120 MS.
#[test]
#[ignore = "pv3 RED: scripted_modifiers overwrites pace_base on overlapping hexes instead of taking min and omits !context.debuff_immune on hand-listed hex arms"]
fn overlapping_hexes_use_minimum_base_move_speed_and_respect_debuff_immunity() {
    // Part A: Shadow Shaman Voodoo (100 MS) + Scythe of Vyse (140 MS) -> min is 100 MS.
    let overlap_speed = {
        let mut demo = SyntheticDemo::new(HERO_AXE, HERO_SHADOW_SHAMAN);
        demo.rad_hero.move_speed = 300;
        let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
        let dire_h = Handle::new(demo.dire_hero.idx, 1).raw();
        let voodoo_ab = demo.give_dire_ability(30, "shadow_shaman_voodoo", 4);
        let sheep_it = demo.give_dire_item(31, 0, "item_sheepstick");

        let voodoo_name = demo.add_modifier_name("modifier_shadow_shaman_voodoo");
        let sheep_name = demo.add_modifier_name("modifier_sheepstick_debuff");

        // Slot 0: Shadow Shaman Voodoo (100 MS). Slot 1: Scythe of Vyse (140 MS).
        let mut m1 = ModSpec::new(rad_h, 0, voodoo_name);
        m1.caster_handle = Some(dire_h);
        m1.ability_handle = Some(voodoo_ab);
        m1.ability_level = 4;
        demo.modifiers.push(m1);

        let mut m2 = ModSpec::new(rad_h, 1, sheep_name);
        m2.caster_handle = Some(dire_h);
        m2.ability_handle = Some(sheep_it);
        demo.modifiers.push(m2);

        let decoded = convert_and_validate(demo.build());
        find_hero(&decoded.snapshots[0], Team::Radiant).move_speed
    };

    // Part B: Debuff-Immune hero wearing modifier_lion_voodoo must keep 300 MS (not 120 MS).
    let bkb_hex_speed = {
        let mut demo = SyntheticDemo::new(HERO_AXE, HERO_LION);
        demo.rad_hero.move_speed = 300;
        demo.rad_hero.state64 = S2_DEBUFF_IMMUNE;
        let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
        let dire_h = Handle::new(demo.dire_hero.idx, 1).raw();
        let lion_voodoo = demo.give_dire_ability(30, "lion_voodoo", 4);
        let lion_name = demo.add_modifier_name("modifier_lion_voodoo");
        let mut m = ModSpec::new(rad_h, 0, lion_name);
        m.caster_handle = Some(dire_h);
        m.ability_handle = Some(lion_voodoo);
        m.ability_level = 4;
        demo.modifiers.push(m);

        let decoded = convert_and_validate(demo.build());
        let axe = find_hero(&decoded.snapshots[0], Team::Radiant);
        assert!(
            axe.statuses.bits & StatusFlags::DEBUFF_IMMUNE != 0,
            "sanity: Axe must be Debuff Immune"
        );
        axe.move_speed
    };

    assert_eq!(
        (overlap_speed, bkb_hex_speed),
        (Fixed::from_int(100), Fixed::from_int(300)),
        "overlapping Voodoo (100) + Scythe (140) must use min 100 MS, and Debuff Immunity must suppress Lion Hex speed override (300 MS): got overlap={overlap_speed}, bkb_hex={bkb_hex_speed}"
    );
}

/// DC-305: `modifiers.rs:425` hardcodes `modifier_batrider_firefly` as `ModFlagTag::FlyingVision`
/// (even though Dota 7.42a Firefly grants only `FLIES | FREE_PATHING` and NOT `FLYING_VISION`
/// per `dotaoss_world` `batrider.rs:408`) while omitting `modifier_rattletrap_jetpack` (which
/// DOES grant `ModFlags::FLYING_VISION` per `rattletrap.rs:413`).
#[test]
#[ignore = "pv3 RED: modifiers.rs falsely maps modifier_batrider_firefly to ModFlagTag::FlyingVision while omitting modifier_rattletrap_jetpack"]
fn batrider_firefly_and_clockwerk_jetpack_project_exact_flying_vision_status() {
    // Part A: Batrider in Firefly (FLYING_FOR_PATHING, no FORCED_FLYING_VISION) must NOT get FLYING_VISION.
    let bat_flying_vision = {
        let mut demo = SyntheticDemo::new(HERO_BATRIDER, HERO_LINA);
        demo.rad_hero.state64 = S2_FLYING_FOR_PATHING;
        let ff_ab = demo.give_rad_ability(30, "batrider_firefly", 4);
        let ff_name = demo.add_modifier_name("modifier_batrider_firefly");
        let mut m = ModSpec::new(Handle::new(demo.rad_hero.idx, 1).raw(), 0, ff_name);
        m.caster_handle = Some(Handle::new(demo.rad_hero.idx, 1).raw());
        m.ability_handle = Some(ff_ab);
        m.ability_level = 4;
        demo.modifiers.push(m);

        let decoded = convert_and_validate(demo.build());
        let bat = find_hero(&decoded.snapshots[0], Team::Radiant);
        assert!(
            bat.statuses.bits & StatusFlags::FLYING_MOVEMENT != 0,
            "sanity: Batrider in Firefly must have FLYING_MOVEMENT"
        );
        bat.statuses.bits & StatusFlags::FLYING_VISION != 0
    };

    // Part B: Clockwerk in Jetpack (FLYING_FOR_PATHING + modifier_rattletrap_jetpack) MUST get FLYING_VISION.
    let clock_flying_vision = {
        let mut demo = SyntheticDemo::new(HERO_CLOCKWERK, HERO_LINA);
        demo.rad_hero.state64 = S2_FLYING_FOR_PATHING;
        let jp_ab = demo.give_rad_ability(30, "rattletrap_jetpack", 1);
        let jp_name = demo.add_modifier_name("modifier_rattletrap_jetpack");
        let mut m = ModSpec::new(Handle::new(demo.rad_hero.idx, 1).raw(), 0, jp_name);
        m.caster_handle = Some(Handle::new(demo.rad_hero.idx, 1).raw());
        m.ability_handle = Some(jp_ab);
        demo.modifiers.push(m);

        let decoded = convert_and_validate(demo.build());
        let clock = find_hero(&decoded.snapshots[0], Team::Radiant);
        assert!(
            clock.statuses.bits & StatusFlags::FLYING_MOVEMENT != 0,
            "sanity: Clockwerk in Jetpack must have FLYING_MOVEMENT"
        );
        clock.statuses.bits & StatusFlags::FLYING_VISION != 0
    };

    assert_eq!(
        (bat_flying_vision, clock_flying_vision),
        (false, true),
        "Firefly must not grant FLYING_VISION (got {bat_flying_vision}) and Clockwerk Jetpack must grant FLYING_VISION (got {clock_flying_vision})"
    );
}

/// DC-306: `compute_unit_status_bits` (`convert.rs:6191`) sets `StatusFlags::SONG_SLEEP_ONLY`
/// whenever `mod_flags.song_sleep && (status_bits & StatusFlags::INVULNERABLE != 0)`, without
/// excluding independent invulnerability or banish sources (such as Eul's Scepter Cyclone or
/// `OUT_OF_GAME` Disruption/Phase Shift). In `dotaoss_world` `fold.rs:110`,
/// `song_sleep_only = asleep && !now.invulnerable && !now.out_of_world`.
#[test]
#[ignore = "pv3 RED: compute_unit_status_bits unconditionally sets SONG_SLEEP_ONLY whenever song_sleep and INVULNERABLE coincide, ignoring Eul's Cyclone or OUT_OF_GAME banish"]
fn naga_song_sleep_with_cyclone_or_banish_does_not_set_song_sleep_only() {
    let run = |with_cyclone: bool, with_out_of_game: bool| -> bool {
        let mut demo = SyntheticDemo::new(HERO_AXE, HERO_NAGA_SIREN);
        demo.rad_hero.state64 = S2_INVULNERABLE | if with_out_of_game { S2_OUT_OF_GAME } else { 0 };
        let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
        let dire_h = Handle::new(demo.dire_hero.idx, 1).raw();
        let song_ab = demo.give_dire_ability(30, "naga_siren_song_of_the_siren", 1);

        let song_name = demo.add_modifier_name("modifier_naga_siren_song_of_the_siren");
        let mut m = ModSpec::new(rad_h, 0, song_name);
        m.caster_handle = Some(dire_h);
        m.ability_handle = Some(song_ab);
        demo.modifiers.push(m);

        if with_cyclone {
            let eul_it = demo.give_rad_item(31, 0, "item_cyclone");
            let eul_name = demo.add_modifier_name("modifier_eul_cyclone");
            let mut cm = ModSpec::new(rad_h, 1, eul_name);
            cm.caster_handle = Some(rad_h);
            cm.ability_handle = Some(eul_it);
            demo.modifiers.push(cm);
        }

        let decoded = convert_and_validate(demo.build());
        let axe = find_hero(&decoded.snapshots[0], Team::Radiant);
        assert!(
            axe.statuses.bits & StatusFlags::INVULNERABLE != 0,
            "sanity: hero under Song must be INVULNERABLE"
        );
        axe.statuses.bits & StatusFlags::SONG_SLEEP_ONLY != 0
    };

    let song_alone = run(false, false);
    let song_with_cyclone = run(true, false);
    let song_with_banish = run(false, true);

    assert!(
        song_alone,
        "sanity: Naga Song alone must set StatusFlags::SONG_SLEEP_ONLY"
    );
    assert!(
        !song_with_cyclone && !song_with_banish,
        "Naga Song combined with Eul's Cyclone ({song_with_cyclone}) or OUT_OF_GAME banish ({song_with_banish}) must NOT set StatusFlags::SONG_SLEEP_ONLY"
    );
}

/// DC-307: `tick_passes.rs:1244` emits `EventKind::Captured { unit, team, by: None }`
/// unconditionally whenever an Outpost or Watcher changes owning team, omitting the channeling
/// hero `by: Some(hero_eid)` projected by `dotaoss_world` `objective.rs:154`.
#[test]
#[ignore = "pv3 RED: tick_passes hardcodes by=None on EventKind::Captured instead of attributing the hero channeling Outpost or Watcher capture"]
fn outpost_capture_attributes_channeling_hero_on_captured_event() {
    let mut demo = SyntheticDemo::new(HERO_AXE, HERO_LINA);
    demo.rad_hero.pos = (200.0, 0.0);
    // Give Radiant Axe `ability_capture` actively channeling at tick 3000 (game time 100.0s).
    let cap_ab_idx = 30u32;
    let cap_name = demo.add_entity_name("ability_capture");
    let mut cap_ab = AbilitySpec::new(cap_ab_idx, cap_name, 1);
    cap_ab.channel_start_time = 98.0;
    demo.abilities.push(cap_ab);
    demo.rad_hero
        .abilities
        .push(Handle::new(cap_ab_idx, 1).raw());

    // Dire Outpost stands right beside Radiant Axe at (250, 0).
    let mut outpost = NpcSpec::new(50, CLS_OUTPOST, TEAM_DIRE, (250.0, 0.0));
    outpost.hp = 100;
    outpost.max_hp = 100;
    demo.npcs.push(outpost);

    // Tick 3002: Outpost finishes capture and flips m_iTeamNum (field path &[3]) to Radiant.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(50, vec![(&[3], Val::I32(TEAM_RADIANT))])],
        msgs: vec![],
    });

    let decoded = convert_and_validate(demo.build());
    let axe_id = find_hero(&decoded.snapshots[0], Team::Radiant).id;
    assert_eq!(
        find_hero(&decoded.snapshots[0], Team::Radiant).team,
        Team::Radiant
    );

    let captured_by = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .find_map(|ev| match ev {
            EventKind::Captured {
                unit,
                team: Team::Radiant,
                by,
            } if unit.index() == 50 => Some(*by),
            _ => None,
        })
        .expect("sanity: flipping Outpost team must emit EventKind::Captured");

    assert_eq!(
        captured_by,
        Some(axe_id),
        "Outpost capture completed by channeling Radiant Axe must attribute EventKind::Captured::by = Some(axe_id), got {captured_by:?}"
    );
}
