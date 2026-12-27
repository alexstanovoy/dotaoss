//! RED parity contracts for `dotaoss_dem_convert`:
//! Slardar puddle attribution, Rubick illusion & Bane Enfeeble cast range,
//! conditional `effective_controls` (Static Storm, Doom, Demonic Purge, Cold Feet),
//! clone linear cast inflictor, non-finite linear projectile origin rejection,
//! and relocation discontinuity metadata (Nether Swap target & Twin Gate warp).

use crate::support::*;
use dotadem::Handle;
use dotaoss_proto::{
    AbilityId, EffectId, EventKind, Inflictor, RelocationCause, StatusFlags, UnitKind,
};

// ============================================================================
// DC-258: Twin Gate warp PositionDiscontinuity must carry
//         inflictor=Some(Ability(TWIN_GATE_WARP)) (`convert/combat_state.rs:424`).
// ============================================================================

#[test]
#[ignore = "pv3 RED: collect_relocation_causes sets inflictor=None on EventKind::GateWarped, dropping TWIN_GATE_WARP inflictor from PositionDiscontinuity"]
fn twin_gate_warp_position_discontinuity_preserves_inflictor() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_LINA);
    demo.rad_hero.pos = (900.0, 0.0);
    demo.dire_hero.pos = (0.0, 0.0);

    let gate_a = NpcSpec::new(50, CLS_TWIN_GATE, TEAM_NEUTRAL, (900.0, 0.0));
    let gate_b = NpcSpec::new(51, CLS_TWIN_GATE, TEAM_NEUTRAL, (5000.0, 0.0));
    demo.npcs.push(gate_a);
    demo.npcs.push(gate_b);

    let warp_cls = demo.register_npc_class("CDOTA_Ability_Twin_Gate_Portal_Warp");
    let warp_name = demo.add_entity_name("twin_gate_portal_warp");
    let mut warp_ab = AbilitySpec::new(35, warp_name, 1);
    warp_ab.class_id = warp_cls;
    demo.abilities.push(warp_ab);

    let warp_mod_cls = demo.add_modifier_name("modifier_twin_gate_warp_channel");
    let mut warp_mod = ModSpec::new(Handle::new(10, 1).raw(), 1, warp_mod_cls);
    warp_mod.caster_handle = Some(Handle::new(10, 1).raw());
    warp_mod.ability_handle = Some(Handle::new(35, 1).raw());
    warp_mod.creation_time = 100.067;
    warp_mod.duration = 4.0;
    let warp_blob = warp_mod.encode();

    // Tick 3002: hero begins channeling Twin Gate warp at gate_a.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![(
            SVC_UPDATE_STRING_TABLE,
            update_string_table(ST_ACTIVE_MODIFIERS, &[(0, "0", Some(&warp_blob))]),
        )],
    });

    // Tick 3120 (3.933s elapsed): still channeling.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3120,
        ops: vec![],
        msgs: vec![],
    });

    // Tick 3122 (4.0s elapsed = WARP_CHANNEL_TICKS): warp completes at gate_b exit.
    let (gx, gy, gvx, gvy) = s2_pos(5000.0, -(dotaoss_core::WARP_EXIT_SOUTH as f32));
    let remove_warp = encode_modifier_removed(Handle::new(10, 1).raw(), 1, 2);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3122,
        ops: vec![DeltaEnt::Update(
            10,
            vec![
                (&[0, 0], Val::U32(gx)),
                (&[0, 1], Val::U32(gy)),
                (&[0, 2], Val::F32(gvx)),
                (&[0, 3], Val::F32(gvy)),
            ],
        )],
        msgs: vec![(
            SVC_UPDATE_STRING_TABLE,
            update_string_table(ST_ACTIVE_MODIFIERS, &[(0, "0", Some(&remove_warp))]),
        )],
    });

    let replay = convert_and_validate(demo.build());
    let all_events: Vec<&EventKind> = replay
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .collect();
    assert!(
        all_events
            .iter()
            .any(|ev| matches!(ev, EventKind::GateWarped { unit: Some(u), .. } if u.index() == 10)),
        "setup sanity: GateWarped event emitted on Twin Gate warp completion"
    );

    let warp_jump = all_events.iter().find_map(|ev| match **ev {
        EventKind::PositionDiscontinuity {
            entity,
            cause: RelocationCause::Teleport,
            inflictor,
            ..
        } if entity.index() == 10 => Some(inflictor),
        _ => None,
    });
    assert_eq!(
        warp_jump,
        Some(Some(Inflictor::Ability(AbilityId::TWIN_GATE_WARP))),
        "Twin Gate warp PositionDiscontinuity must carry inflictor=Some(Ability(TWIN_GATE_WARP))"
    );
}

// ============================================================================
// DC-259: Slardar Corrosive Haze puddle thinker projects AbilityId::CORROSIVE_HAZE
//         and its 100u puddle_radius rather than SLITHEREEN_CRUSH 325u
//         (`modifiers.rs:1936`).
// ============================================================================

#[test]
#[ignore = "pv3 RED: ground_zone_spec hardcodes modifier_slardar_puddle_thinker to SLITHEREEN_CRUSH (325u), misattributing Corrosive Haze puddles and radius (100u)"]
fn slardar_corrosive_haze_puddle_projects_corrosive_haze_and_haze_radius() {
    let mut demo = SyntheticDemo::new(HERO_SLARDAR, HERO_LINA);
    let haze_h = demo.give_rad_ability(30, "slardar_amplify_damage", 3);

    // Source 2 thinker entity holding `modifier_slardar_puddle_thinker` with ability = Corrosive Haze.
    let thinker = NpcSpec::new(50, CLS_THINKER, TEAM_RADIANT, (300.0, 200.0));
    demo.npcs.push(thinker);

    let puddle_cls = demo.add_modifier_name("modifier_slardar_puddle_thinker");
    let mut puddle = ModSpec::new(Handle::new(50, 1).raw(), 1, puddle_cls);
    puddle.ability_level = 3;
    puddle.caster_handle = Some(Handle::new(10, 1).raw());
    puddle.ability_handle = Some(haze_h);
    puddle.creation_time = 99.5;
    puddle.duration = 4.0;
    demo.modifiers.push(puddle);

    let replay = convert_and_validate(demo.build());
    let snap = replay.snapshots.last().expect("snapshot");
    assert_eq!(
        snap.ground_zones.len(),
        1,
        "setup sanity: exactly one Slardar puddle ground zone emitted, got {:?}",
        snap.ground_zones
    );
    let zone = &snap.ground_zones[0];
    let radius = match zone.shape {
        dotaoss_proto::ZoneShape::Circle { radius } => radius,
        dotaoss_proto::ZoneShape::Ring { outer, .. } => outer,
        dotaoss_proto::ZoneShape::Wall { half_width, .. } => half_width,
    };
    assert_eq!(
        (zone.inflictor, radius),
        (
            dotaoss_proto::Inflictor::Ability(AbilityId::CORROSIVE_HAZE),
            100
        ),
        "Corrosive Haze puddle thinker must emit (CORROSIVE_HAZE, 100) rather than (SLITHEREEN_CRUSH, 325)"
    );
}

// ============================================================================
// DC-260: Rubick illusions do not inherit Arcane Supremacy cast-range bonus
//         (`kit.rs:2151`).
// ============================================================================

#[test]
#[ignore = "pv3 RED: project_cast_ranges omits !flags.is_illusion on Arcane Supremacy, inflating Rubick illusion spell cast ranges by +200"]
fn rubick_illusion_does_not_inherit_arcane_supremacy_cast_range() {
    let mut demo = SyntheticDemo::new(HERO_RUBICK, HERO_LINA);
    let rubick_cls = demo.rad_hero.class_id;
    demo.give_rad_ability(30, "rubick_fade_bolt", 4);
    demo.give_rad_ability(31, "rubick_arcane_supremacy", 4);

    // Spawn an allied Rubick Manta illusion carrying level-4 Fade Bolt + Arcane Supremacy.
    let mut illu = HeroSpec::new(20, rubick_cls, TEAM_RADIANT, 0);
    illu.pos = (150.0, 0.0);
    illu.is_phantom = true;
    let fb_name = demo.add_entity_name("rubick_fade_bolt");
    let as_name = demo.add_entity_name("rubick_arcane_supremacy");
    demo.abilities.push(AbilitySpec::new(32, fb_name, 4));
    demo.abilities.push(AbilitySpec::new(33, as_name, 4));
    illu.abilities.push(Handle::new(32, 1).raw());
    illu.abilities.push(Handle::new(33, 1).raw());
    demo.extra_heroes.push(illu);

    let illu_cls = demo.add_modifier_name("modifier_illusion");
    let mut im = ModSpec::new(Handle::new(20, 1).raw(), 1, illu_cls);
    im.duration = 20.0;
    demo.modifiers.push(im);

    let replay = convert_and_validate(demo.build());
    let snap = replay.snapshots.last().expect("snapshot");
    let real_rubick = snap
        .units
        .iter()
        .find(|u| u.id.index() == 10 && u.kind == UnitKind::Hero)
        .expect("real Rubick");
    let illu_rubick = snap
        .units
        .iter()
        .find(|u| u.id.index() == 20 && u.kind == UnitKind::Hero)
        .expect("Rubick illusion");
    assert!(
        illu_rubick.is_illusion,
        "setup sanity: entity 20 is classified as an illusion"
    );
    let real_fb = real_rubick
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::FADE_BOLT)
        .and_then(|a| a.range())
        .expect("real Fade Bolt range");
    let illu_fb = illu_rubick
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::FADE_BOLT)
        .and_then(|a| a.range())
        .expect("illusion Fade Bolt range");
    let base_fb = dotaoss_core::ability_cast_range(AbilityId::FADE_BOLT, 4);
    assert!(
        real_fb > base_fb,
        "setup sanity: real Rubick receives Arcane Supremacy cast-range bonus ({base_fb} -> {real_fb})"
    );
    assert_eq!(
        illu_fb, base_fb,
        "Rubick illusion must not inherit Arcane Supremacy cast-range bonus (expected base {base_fb}, got {illu_fb})"
    );
}

// ============================================================================
// DC-261: Bane Enfeeble reduces target's AbilityView::range by 30%
//         (`kit.rs:2125`).
// ============================================================================

#[test]
#[ignore = "pv3 RED: project_cast_ranges omits Bane Enfeeble -30% cast-range reduction, leaving enfeebled hero AbilityView::range unreduced"]
fn bane_enfeeble_reduces_target_ability_cast_range() {
    let run = |enfeebled: bool| {
        let mut demo = SyntheticDemo::new(HERO_LINA, HERO_BANE);
        demo.give_rad_ability(30, "lina_laguna_blade", 1);
        let enf_h = demo.give_dire_ability(31, "bane_enfeeble", 1);
        if enfeebled {
            let enf_key = EffectId::BANE_ENFEEBLE.key().expect("enfeeble key");
            let enf_cls = demo.add_modifier_name(enf_key);
            let mut enf = ModSpec::new(Handle::new(10, 1).raw(), 1, enf_cls);
            enf.ability_level = 1;
            enf.caster_handle = Some(Handle::new(11, 1).raw());
            enf.ability_handle = Some(enf_h);
            enf.duration = 9.0;
            demo.modifiers.push(enf);
        }
        let replay = convert_and_validate(demo.build());
        let snap = replay.snapshots.last().expect("snapshot");
        let lina = snap
            .units
            .iter()
            .find(|u| u.id.index() == 10)
            .expect("Lina");
        if enfeebled {
            assert!(
                lina.effects.iter().any(|e| e.id == EffectId::BANE_ENFEEBLE),
                "setup sanity: Lina wears EffectId::BANE_ENFEEBLE"
            );
        }
        lina.abilities
            .iter()
            .find(|a| a.id == AbilityId::LAGUNA_BLADE)
            .and_then(|a| a.range())
            .expect("Laguna Blade range")
    };

    let base_range = run(false);
    let enfeebled_range = run(true);
    let expected = base_range * 70 / 100;
    assert_eq!(
        enfeebled_range, expected,
        "Bane Enfeeble must reduce Laguna Blade AbilityView::range by 30% ({base_range} -> {expected}, got {enfeebled_range})"
    );
}

// ============================================================================
// DC-262: Unupgraded Disruptor Static Storm (without Aghanim's Scepter) must
//         not claim StatusFlags::MUTED in effective_controls (`modifiers.rs:1695`).
// ============================================================================

#[test]
#[ignore = "pv3 RED: effect_intrinsic_controls unconditionally maps modifier_disruptor_static_storm to SILENCED | MUTED, claiming MUTED without Aghanim's Scepter"]
fn unupgraded_static_storm_does_not_claim_muted_effective_controls() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_DISRUPTOR);
    let storm_h = demo.give_dire_ability(30, "disruptor_static_storm", 1);
    // Target is silenced by Static Storm AND muted by another effect (Hex), so live status has both.
    demo.rad_hero.state64 = S2_SILENCED | S2_MUTED | S2_DISARMED;

    let storm_cls = demo.add_modifier_name("modifier_disruptor_static_storm");
    let mut storm = ModSpec::new(Handle::new(10, 1).raw(), 1, storm_cls);
    storm.caster_handle = Some(Handle::new(11, 1).raw());
    storm.ability_handle = Some(storm_h);
    storm.duration = 5.0;
    demo.modifiers.push(storm);

    let hex_cls = demo.add_modifier_name("modifier_hexxed");
    let mut hex = ModSpec::new(Handle::new(10, 1).raw(), 2, hex_cls);
    hex.caster_handle = Some(Handle::new(11, 1).raw());
    hex.duration = 3.0;
    demo.modifiers.push(hex);

    let replay = convert_and_validate(demo.build());
    let snap = replay.snapshots.last().expect("snapshot");
    let am = snap
        .units
        .iter()
        .find(|u| u.id.index() == 10)
        .expect("Anti-Mage");
    assert_ne!(
        am.statuses.bits & StatusFlags::MUTED,
        0,
        "setup sanity: Anti-Mage is muted by Hex"
    );
    let storm_eff = am
        .effects
        .iter()
        .find(|e| e.id == EffectId::STATIC_STORM)
        .expect("setup sanity: Anti-Mage wears EffectId::STATIC_STORM");
    assert_eq!(
        storm_eff.effective_controls,
        StatusFlags::SILENCED,
        "non-Scepter Static Storm silences only and must not claim StatusFlags::MUTED, got {:#x}",
        storm_eff.effective_controls
    );
}

// ============================================================================
// DC-263: Unupgraded Doom and Shadow Demon Demonic Purge must not claim
//         unearned MUTED or BROKEN in effective_controls (`modifiers.rs:1545`).
// ============================================================================

#[test]
#[ignore = "pv3 RED: effect_intrinsic_controls unconditionally assigns SILENCED|MUTED|BROKEN to DOOM and BROKEN to SHADOW_DEMON_PURGE_SLOW even without Scepter or mute talent"]
fn unupgraded_doom_and_demonic_purge_do_not_claim_unearned_mute_or_break() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_DOOM);
    let doom_h = demo.give_dire_ability(30, "doom_bringer_doom", 1);
    let sd_cls = demo.register_hero_class(HERO_SHADOW_DEMON);
    let mut sd = HeroSpec::new(20, sd_cls, TEAM_DIRE, 2);
    sd.pos = (100.0, 0.0);
    let purge_name = demo.add_entity_name("shadow_demon_demonic_purge");
    demo.abilities.push(AbilitySpec::new(31, purge_name, 1));
    sd.abilities.push(Handle::new(31, 1).raw());
    demo.extra_heroes.push(sd);

    // Target is simultaneously broken & muted by independent sources, plus hit by base Doom & base Purge.
    demo.rad_hero.state64 = S2_SILENCED | S2_MUTED | S2_PASSIVES_DISABLED;

    let doom_cls = demo.add_modifier_name(EffectId::DOOM.key().expect("doom key"));
    let mut doom = ModSpec::new(Handle::new(10, 1).raw(), 1, doom_cls);
    doom.caster_handle = Some(Handle::new(11, 1).raw());
    doom.ability_handle = Some(doom_h);
    doom.duration = 12.0;
    demo.modifiers.push(doom);

    let purge_cls =
        demo.add_modifier_name(EffectId::SHADOW_DEMON_PURGE_SLOW.key().expect("purge key"));
    let mut purge = ModSpec::new(Handle::new(10, 1).raw(), 2, purge_cls);
    purge.caster_handle = Some(Handle::new(20, 1).raw());
    purge.ability_handle = Some(Handle::new(31, 1).raw());
    purge.duration = 7.0;
    demo.modifiers.push(purge);

    let replay = convert_and_validate(demo.build());
    let snap = replay.snapshots.last().expect("snapshot");
    let am = snap
        .units
        .iter()
        .find(|u| u.id.index() == 10)
        .expect("Anti-Mage");
    assert_eq!(
        am.statuses.bits & (StatusFlags::SILENCED | StatusFlags::MUTED | StatusFlags::BROKEN),
        StatusFlags::SILENCED | StatusFlags::MUTED | StatusFlags::BROKEN,
        "setup sanity: Anti-Mage status flags carry SILENCED | MUTED | BROKEN"
    );
    let doom_eff = am
        .effects
        .iter()
        .find(|e| e.id == EffectId::DOOM)
        .expect("setup sanity: Anti-Mage wears DOOM");
    let purge_eff = am
        .effects
        .iter()
        .find(|e| e.id == EffectId::SHADOW_DEMON_PURGE_SLOW)
        .expect("setup sanity: Anti-Mage wears SHADOW_DEMON_PURGE_SLOW");

    assert_eq!(
        doom_eff.effective_controls,
        StatusFlags::SILENCED,
        "base Doom without Scepter or L25 mute talent must report SILENCED only, got {:#x}",
        doom_eff.effective_controls
    );
    assert_eq!(
        purge_eff.effective_controls, 0,
        "non-Scepter Demonic Purge must not report BROKEN in effective_controls, got {:#x}",
        purge_eff.effective_controls
    );
}

// ============================================================================
// DC-264: Untalented Ancient Apparition Cold Feet must not claim LEASHED in
//         effective_controls (`modifiers.rs:1677`).
// ============================================================================

#[test]
#[ignore = "pv3 RED: effect_intrinsic_controls unconditionally maps EffectId::COLD_FEET to StatusFlags::LEASHED even without the level-20 leash talent"]
fn untalented_cold_feet_does_not_claim_leashed_effective_controls() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_ANCIENT_APPARITION);
    let cf_h = demo.give_dire_ability(30, "ancient_apparition_cold_feet", 4);
    // Target is simultaneously leashed by another spell (e.g. Pounce), so live status has LEASHED.
    demo.rad_hero.state64 = S2_TETHERED;

    let cf_cls = demo.add_modifier_name(EffectId::COLD_FEET.key().expect("cold feet key"));
    let mut cf = ModSpec::new(Handle::new(10, 1).raw(), 1, cf_cls);
    cf.ability_level = 4;
    cf.caster_handle = Some(Handle::new(11, 1).raw());
    cf.ability_handle = Some(cf_h);
    cf.duration = 4.0;
    demo.modifiers.push(cf);

    let replay = convert_and_validate(demo.build());
    let snap = replay.snapshots.last().expect("snapshot");
    let am = snap
        .units
        .iter()
        .find(|u| u.id.index() == 10)
        .expect("Anti-Mage");
    assert_ne!(
        am.statuses.bits & StatusFlags::LEASHED,
        0,
        "setup sanity: Anti-Mage has StatusFlags::LEASHED active"
    );
    let cf_eff = am
        .effects
        .iter()
        .find(|e| e.id == EffectId::COLD_FEET)
        .expect("setup sanity: Anti-Mage wears EffectId::COLD_FEET");
    assert_eq!(
        cf_eff.effective_controls, 0,
        "untalented Cold Feet must not claim StatusFlags::LEASHED in effective_controls, got {:#x}",
        cf_eff.effective_controls
    );
}

// ============================================================================
// DC-265: Clones (Tempest Double / Meepo) casting a linear projectile spell
//         must record note_linear_cast from cast phase (`tick_passes.rs:1461`).
// ============================================================================

#[test]
#[ignore = "pv3 RED: tick_passes calls orders.note_linear_cast only for primary heroes and omits clones, dropping ProjectileView::inflictor when a Tempest Double casts a linear spell from cast phase"]
fn clone_casting_linear_projectile_preserves_inflictor_from_cast_phase() {
    let mut demo = SyntheticDemo::new(HERO_ARC_WARDEN, HERO_LINA);
    let aw_cls = demo.rad_hero.class_id;
    demo.give_rad_ability(30, "arc_warden_tempest_double", 1);

    // Spawn a Tempest Double clone (index 20) actively in cast point for allowlisted `lina_dragon_slave`.
    let mut double = HeroSpec::new(20, aw_cls, TEAM_RADIANT, 0);
    double.pos = (100.0, 0.0);
    let ds_name = demo.add_entity_name("lina_dragon_slave");
    let mut ds = AbilitySpec::new(35, ds_name, 4);
    ds.in_phase = true;
    ds.cast_start = 99.8;
    demo.abilities.push(ds);
    double.abilities.push(Handle::new(35, 1).raw());
    demo.extra_heroes.push(double);

    let clone_cls = demo.add_modifier_name("modifier_arc_warden_tempest_double");
    let mut cm = ModSpec::new(Handle::new(20, 1).raw(), 1, clone_cls);
    cm.duration = 20.0;
    demo.modifiers.push(cm);

    // Tick 3002: Tempest Double completes cast point and emits CreateLinearProjectile (no cast order in window).
    let lin = encode_create_linear_projectile(20, 77, (100.0, 0.0), (1200.0, 0.0), 1200.0, 1075.0);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(35, vec![(&[6], Val::Bool(false))])],
        msgs: vec![(DOTA_UM_CREATE_LINEAR_PROJECTILE, lin)],
    });

    let replay = convert_and_validate(demo.build());
    let snap0 = replay.snapshots.first().expect("snap0");
    let double0 = snap0
        .units
        .iter()
        .find(|u| u.id.index() == 20)
        .expect("setup sanity: Tempest Double unit present");
    assert!(
        !double0.is_illusion,
        "setup sanity: Tempest Double is classified as a clone, not an illusion"
    );
    assert_eq!(
        double0
            .action
            .filter(|a| a.phase == dotaoss_proto::ActionPhase::CastPoint)
            .and_then(|a| a.inflictor),
        Some(Inflictor::Ability(AbilityId::DRAGON_SLAVE)),
        "setup sanity: Tempest Double is in DRAGON_SLAVE cast phase on snapshot 0"
    );

    let snap1 = replay.snapshots.get(1).expect("snap1");
    let shot = snap1
        .projectiles
        .iter()
        .find(|p| p.source.is_some_and(|s| s.index() == 20))
        .expect("setup sanity: linear projectile from Tempest Double present on snapshot 1");
    assert_eq!(
        shot.inflictor,
        Some(Inflictor::Ability(AbilityId::DRAGON_SLAVE)),
        "clone casting allowlisted linear spell from cast phase must attribute ProjectileView::inflictor"
    );
}

// ============================================================================
// DC-266: Non-finite CreateLinearProjectile origin coordinates must be rejected
//         instead of admitting a phantom projectile at (0, 0) (`projectiles.rs:514`).
// ============================================================================

#[test]
#[ignore = "pv3 RED: ProjectileTracker::insert_linear checks finiteness on velocity/acceleration/distance but omits origin.x/origin.y, admitting a phantom projectile at (0, 0) for NaN origins"]
fn non_finite_linear_projectile_origin_is_rejected_without_phantom_missile() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
    let bad_lin =
        encode_create_linear_projectile(10, 99, (f32::NAN, f32::NAN), (800.0, 0.0), 800.0, 1200.0);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![(DOTA_UM_CREATE_LINEAR_PROJECTILE, bad_lin)],
    });

    let replay = convert_and_validate(demo.build());
    let phantom_views: usize = replay.snapshots.iter().map(|s| s.projectiles.len()).sum();
    let phantom_events: usize = replay
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .filter(|ev| matches!(ev, EventKind::ProjectileLaunched { .. }))
        .count();
    assert_eq!(
        (phantom_views, phantom_events),
        (0, 0),
        "CreateLinearProjectile with NaN origin must be rejected cleanly without phantom projectiles or ProjectileLaunched events"
    );
}

// ============================================================================
// DC-267: Nether Swap target must also receive PositionDiscontinuity with
//         RelocationCause::Swap and AbilityId::NETHER_SWAP
//         (`convert/combat_state.rs:440`).
// ============================================================================

#[test]
#[ignore = "pv3 RED: collect_relocation_causes registers only the caster of Nether Swap and omits its swapped target, emitting RelocationCause::Forced with inflictor=None on the swapped unit"]
fn nether_swap_target_receives_swap_position_discontinuity() {
    let mut demo = SyntheticDemo::new(HERO_VENGEFUL, HERO_LINA);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (900.0, 0.0);
    demo.give_rad_ability(30, "vengefulspirit_nether_swap", 1);
    demo.combat_log_names = vec![
        "npc_dota_hero_vengefulspirit",
        "npc_dota_hero_lina",
        "vengefulspirit_nether_swap",
    ];

    // Tick 3002: Vengeful Spirit casts Nether Swap on Lina; both swap (0,0) <-> (900,0).
    let (ax, ay, avx, avy) = s2_pos(900.0, 0.0);
    let (bx, by, bvx, bvy) = s2_pos(0.0, 0.0);
    let swap_log = encode_combat_log_ability_target(
        0,
        1,
        2,
        TEAM_RADIANT as u32,
        TEAM_DIRE as u32,
        1,
        100.067,
    );
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![
            DeltaEnt::Update(
                10,
                vec![
                    (&[0, 0], Val::U32(ax)),
                    (&[0, 1], Val::U32(ay)),
                    (&[0, 2], Val::F32(avx)),
                    (&[0, 3], Val::F32(avy)),
                ],
            ),
            DeltaEnt::Update(
                11,
                vec![
                    (&[0, 0], Val::U32(bx)),
                    (&[0, 1], Val::U32(by)),
                    (&[0, 2], Val::F32(bvx)),
                    (&[0, 3], Val::F32(bvy)),
                ],
            ),
        ],
        msgs: vec![(
            DOTA_UM_COMBAT_LOG_BULK_DATA,
            encode_combat_log_bulk(&[swap_log]),
        )],
    });

    let replay = convert_and_validate(demo.build());
    let all_events: Vec<&EventKind> = replay
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .collect();
    assert!(
        all_events.iter().any(|ev| matches!(
            ev,
            EventKind::PositionDiscontinuity {
                entity,
                cause: RelocationCause::Swap,
                inflictor: Some(Inflictor::Ability(AbilityId::NETHER_SWAP)),
                ..
            } if entity.index() == 10
        )),
        "setup sanity: caster Vengeful Spirit receives Swap PositionDiscontinuity"
    );

    let lina_jump = all_events.iter().find_map(|ev| match **ev {
        EventKind::PositionDiscontinuity {
            entity,
            cause,
            inflictor,
            ..
        } if entity.index() == 11 => Some((cause, inflictor)),
        _ => None,
    });
    assert_eq!(
        lina_jump,
        Some((
            RelocationCause::Swap,
            Some(Inflictor::Ability(AbilityId::NETHER_SWAP))
        )),
        "Nether Swap target must receive PositionDiscontinuity(Swap, NETHER_SWAP)"
    );
}
