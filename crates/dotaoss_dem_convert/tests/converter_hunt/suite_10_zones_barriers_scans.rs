//! converter parity RED tests: Scan detection rules, damage barriers,
//! Fiend's Gate warps, toggle-active mana costs, ground zone scaling and recasts,
//! projectile inflictor attribution, and moving-target teleport landing diffs.

use crate::support::*;
use dotadem::Handle;
use dotaoss_proto::{AbilityId, BarrierKind, EffectId, EventKind, Inflictor, Team, UnitKind};

fn s2_move_fields(x: f32, y: f32) -> Vec<(&'static [u16], Val)> {
    let (cx, cy, vx, vy) = s2_pos(x, y);
    vec![
        (&[0, 0], Val::U32(cx)),
        (&[0, 1], Val::U32(cy)),
        (&[0, 2], Val::F32(vx)),
        (&[0, 3], Val::F32(vy)),
    ]
}

fn run_radiant_scan_probe(
    scan_s2: (f32, f32),
    configure: impl FnOnce(&mut SyntheticDemo),
) -> (bool, bool) {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_LINA);
    demo.rad_hero.pos = (-4000.0, -4000.0);
    demo.dire_hero.pos = (5000.0, 5000.0);
    demo.extra_gr_fields.push((vec![0, 11], Val::I32(2))); // m_iGoodRadarCharges
    configure(&mut demo);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3001,
        ops: vec![],
        msgs: vec![(
            DOTA_UM_SPECTATOR_UNIT_ORDERS,
            encode_order_radar(5, scan_s2.0, scan_s2.1),
        )],
    });
    let out = convert_and_validate(demo.build());
    let radar = out.snapshots.iter().find_map(|view| {
        view.scans
            .iter()
            .find(|s| s.team == Team::Radiant)
            .and_then(|s| s.radars.first().copied())
    });
    match radar {
        Some(r) => (true, r.found),
        None => (false, false),
    }
}

/// Scan detection matches live 7.42a rules: enemy Spirit Bear, enemy heroes inside
/// the Roshan pit, and enemy hero illusions all trigger a positive Scan (`found = true`).
/// Currently `step_scans::enemy_hero_within` excludes `CreepHero`, `in_roshan_pit`,
/// and `EffectId::ILLUSION`.
#[test]
#[ignore = "pv3 RED: step_scans excludes enemy Spirit Bear, Roshan pit heroes, and enemy illusions"]
fn scan_detects_enemy_spirit_bear_roshan_pit_heroes_and_illusions() {
    // Sanity control: normal enemy hero in open ground is detected.
    let (present_ctrl, found_ctrl) = run_radiant_scan_probe((0.0, 0.0), |demo| {
        demo.dire_hero.pos = (0.0, 0.0);
    });
    assert!(
        present_ctrl && found_ctrl,
        "sanity: Radiant Scan over open-ground enemy hero must project found=true"
    );

    // 1. Enemy Spirit Bear (`CDOTA_Unit_SpiritBear`, UnitKind::CreepHero) triggers Scan.
    let (present_bear, found_bear) = run_radiant_scan_probe((0.0, 0.0), |demo| {
        let mut bear = NpcSpec::new(25, CLS_SPIRIT_BEAR, TEAM_DIRE, (0.0, 0.0));
        bear.player_id = 1;
        demo.npcs.push(bear);
    });
    assert!(
        present_bear,
        "sanity: Radiant Scan over enemy Spirit Bear must be active"
    );

    // 2. Enemy hero inside a Roshan pit triggers Scan.
    let map = dotaoss_core::map_of(dotaoss_core::DOTA_ID);
    let pit = &map.boss_zones[0];
    let pit_x = pit
        .corners
        .iter()
        .map(|c| i64::from(c.x.to_int()))
        .sum::<i64>()
        / pit.corners.len() as i64;
    let pit_y = pit
        .corners
        .iter()
        .map(|c| i64::from(c.y.to_int()))
        .sum::<i64>()
        / pit.corners.len() as i64;
    let pit_s2 = (pit_x as f32 - 9216.0, pit_y as f32 - 9216.0);
    let (present_pit, found_pit) = run_radiant_scan_probe(pit_s2, |demo| {
        demo.dire_hero.pos = pit_s2;
    });
    assert!(
        present_pit,
        "sanity: Radiant Scan over Roshan pit must be active"
    );

    // 3. Enemy hero illusion triggers Scan.
    let (present_illu, found_illu) = run_radiant_scan_probe((0.0, 0.0), |demo| {
        let dire_cls = demo.dire_hero.class_id;
        let mut illu = HeroSpec::new(26, dire_cls, TEAM_DIRE, 1);
        illu.pos = (0.0, 0.0);
        let illu_mod = demo.add_modifier_name("modifier_illusion");
        demo.modifiers
            .push(ModSpec::new(Handle::new(26, 1).raw(), 0, illu_mod));
        demo.extra_heroes.push(illu);
    });
    assert!(
        present_illu,
        "sanity: Radiant Scan over enemy hero illusion must be active"
    );

    assert!(
        found_bear && found_pit && found_illu,
        "Scan must detect enemy Spirit Bear (found={found_bear}), Roshan-pit hero (found={found_pit}), and enemy illusion (found={found_illu})"
    );
}

/// Vengeful Spirit's `modifier_vengefulspirit_nether_swap_damage_reduction` grants an
/// All-damage barrier equal to `VENGEFULSPIRIT_NETHER_SWAP_V.damage` with `armor`
/// counting damage already soaked. `barriers::Worn::of_a_spell` omits `NETHER_SWAP_SHIELD`.
#[test]
fn vengeful_nether_swap_shield_projects_all_damage_barrier() {
    let mut demo = SyntheticDemo::new(HERO_VENGEFUL, HERO_LINA);
    demo.rad_hero.level = 12;
    let swap_h = demo.give_rad_ability(40, "vengefulspirit_nether_swap", 2);
    let mod_idx = demo.add_modifier_name("modifier_vengefulspirit_nether_swap_damage_reduction");
    let rad_h = Handle::new(10, 1).raw();
    let mut shield = ModSpec::new(rad_h, 0, mod_idx);
    shield.ability_level = 2;
    shield.caster_handle = Some(rad_h);
    shield.ability_handle = Some(swap_h);
    shield.armor = Some(50); // damage soaked so far
    shield.duration = 10.0;
    demo.modifiers.push(shield);

    let out = convert_and_validate(demo.build());
    let venge = out.snapshots[0]
        .units
        .iter()
        .find(|u| u.hero == Some(dotaoss_proto::HeroId::VENGEFUL_SPIRIT))
        .expect("Vengeful Spirit must be present");
    assert!(
        venge
            .effects
            .iter()
            .any(|e| e.id == EffectId::NETHER_SWAP_SHIELD),
        "sanity: NETHER_SWAP_SHIELD effect must project on Vengeful Spirit"
    );
    let barrier = venge
        .barriers
        .iter()
        .find(|b| b.effect == Some(EffectId::NETHER_SWAP_SHIELD));
    assert!(
        barrier.is_some_and(|b| {
            b.kind == BarrierKind::All
                && b.maximum == 300
                && b.remaining == 250
                && b.inflictor == Some(Inflictor::Ability(AbilityId::NETHER_SWAP))
        }),
        "level-2 Nether Swap with 50 damage soaked must project All barrier 250/300, got {:?}",
        venge.barriers
    );
}

/// Eldwurm's Edda grants a fifth rank to four-rank spells, extending barrier values via
/// `dotaoss_core::edda_value` (level-5 Aphotic Shield = 225, not rank-4 210).
/// `barriers::Worn::value` indexes `Lv::held_at_hero_level` without `edda_value`, clamping rank 5 to rank 4.
#[test]
fn eldwurms_edda_rank_five_barrier_scales_beyond_rank_four() {
    let mut demo = SyntheticDemo::new(HERO_ABADDON, HERO_LINA);
    demo.rad_hero.level = 18;
    let shield_h = demo.give_rad_ability(40, "abaddon_aphotic_shield", 5);
    let mod_idx = demo.add_modifier_name("modifier_abaddon_aphotic_shield");
    let rad_h = Handle::new(10, 1).raw();
    let mut m = ModSpec::new(rad_h, 0, mod_idx);
    m.ability_level = 5;
    m.caster_handle = Some(rad_h);
    m.ability_handle = Some(shield_h);
    m.damage = Some(0);
    m.duration = 12.0;
    demo.modifiers.push(m);

    let out = convert_and_validate(demo.build());
    let abaddon = out.snapshots[0]
        .units
        .iter()
        .find(|u| u.hero == Some(dotaoss_proto::HeroId::ABADDON))
        .expect("Abaddon must be present");
    let barrier = abaddon
        .barriers
        .iter()
        .find(|b| b.effect == Some(EffectId::APHOTIC_SHIELD))
        .expect("sanity: Aphotic Shield barrier must project");
    let expected = dotaoss_core::edda_value(
        dotaoss_core::heroes::abaddon::data::ABADDON_APHOTIC_SHIELD_V
            .damage_absorb
            .ranks(),
        4,
        |r| {
            i64::from(
                dotaoss_core::heroes::abaddon::data::ABADDON_APHOTIC_SHIELD_V
                    .damage_absorb
                    .at(r)
                    .int(),
            )
        },
    ) as u32;
    assert_eq!(expected, 225, "sanity: Edda rank-5 Aphotic Shield is 225");
    assert_eq!(
        (barrier.remaining, barrier.maximum),
        (expected, expected),
        "Eldwurm's Edda rank-5 Aphotic Shield must project 225/225, not rank-4 210/210"
    );
}

/// When Marci's shared Bodyguard barrier has been completely spent (`damage >= shared_barrier`),
/// the buff `MARCI_BODYGUARDED` remains while `MARCI_BODYGUARD_BARRIER` must be removed.
/// `barriers::barrier_beside` unconditionally emits `MARCI_BODYGUARD_BARRIER` whenever
/// `MARCI_BODYGUARDED` is present.
#[test]
fn spent_marci_bodyguard_barrier_drops_barrier_beside_effect() {
    let mut demo = SyntheticDemo::new(HERO_MARCI, HERO_LINA);
    demo.rad_hero.level = 12;
    let bodyguard_h = demo.give_rad_ability(40, "marci_bodyguard", 4);
    let mod_idx = demo.add_modifier_name("modifier_marci_bodyguarded");
    let rad_h = Handle::new(10, 1).raw();
    let mut m = ModSpec::new(rad_h, 0, mod_idx);
    m.ability_level = 4; // shared_barrier = 300
    m.caster_handle = Some(rad_h);
    m.ability_handle = Some(bodyguard_h);
    m.damage = Some(350); // barrier completely spent
    m.duration = 7.0;
    demo.modifiers.push(m);

    let out = convert_and_validate(demo.build());
    let marci = out.snapshots[0]
        .units
        .iter()
        .find(|u| u.hero == Some(dotaoss_proto::HeroId::MARCI))
        .expect("Marci must be present");
    assert!(
        marci
            .effects
            .iter()
            .any(|e| e.id == EffectId::MARCI_BODYGUARDED),
        "sanity: MARCI_BODYGUARDED buff must remain active"
    );
    assert!(
        marci.barriers.is_empty(),
        "sanity: spent Bodyguard barrier must not appear in UnitView::barriers, got {:?}",
        marci.barriers
    );
    assert!(
        !marci
            .effects
            .iter()
            .any(|e| e.id == EffectId::MARCI_BODYGUARD_BARRIER),
        "spent Bodyguard barrier must not leave a ghost MARCI_BODYGUARD_BARRIER in UnitView::effects"
    );
}

/// Completing a warp through Underlord's Fiend's Gate (`CDOTA_Unit_Underlord_Portal`,
/// `modifier_underlord_portal_warp_channel`, `CDOTA_Ability_AbyssalUnderlord_Portal_Warp`)
/// must emit `EventKind::GateWarped`. `GateChannels` only recognizes neutral Twin Gates
/// and `modifier_twin_gate_warp_channel`.
#[test]
fn underlord_fiends_gate_warp_emits_gate_warped_event() {
    let mut demo = SyntheticDemo::new(HERO_UNDERLORD, HERO_LINA);
    demo.rad_hero.level = 18;
    demo.rad_hero.pos = (-2000.0, -2000.0);
    // Two Radiant-owned Fiend's Gate endpoints (`UnitKind::TwinGate`, Team::Radiant).
    let portal_name = demo.add_unit_name("npc_dota_unit_underlord_portal");
    let mut gate_a = NpcSpec::new(25, CLS_UNDERLORD_PORTAL, TEAM_RADIANT, (-2000.0, -2000.0));
    gate_a.unit_name_idx = Some(portal_name);
    let mut gate_b = NpcSpec::new(26, CLS_UNDERLORD_PORTAL, TEAM_RADIANT, (2000.0, 2000.0));
    gate_b.unit_name_idx = Some(portal_name);
    demo.npcs.push(gate_a);
    demo.npcs.push(gate_b);
    let warp_name_idx = demo.add_entity_name("abyssal_underlord_portal_warp");
    let mut warp_ab = AbilitySpec::new(40, warp_name_idx, 3);
    warp_ab.class_id = CLS_UNDERLORD_PORTAL_WARP;
    demo.abilities.push(warp_ab);
    let warp_ab_h = Handle::new(40, 1).raw();

    let mod_idx = demo.add_modifier_name("modifier_underlord_portal_warp_channel");
    let rad_h = Handle::new(10, 1).raw();
    let mut chan = ModSpec::new(rad_h, 0, mod_idx);
    chan.ability_level = 3;
    chan.creation_time = 100.0; // server_tick 3000 = 100.0s
    chan.duration = -1.0;
    chan.caster_handle = Some(rad_h);
    chan.ability_handle = Some(warp_ab_h);
    demo.modifiers.push(chan);

    // Tick 3088 (2 ticks before completion): still channeling at gate A.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3088,
        ops: vec![],
        msgs: vec![],
    });
    // Tick 3090 (exactly 3.0s = 90 ticks elapsed): channel modifier removed, Underlord arrives at gate B exit.
    let removed = encode_modifier_removed(rad_h, 0, 1);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3090,
        ops: vec![DeltaEnt::Update(10, s2_move_fields(2000.0, 1860.0))],
        msgs: vec![(
            SVC_UPDATE_STRING_TABLE,
            update_string_table(ST_ACTIVE_MODIFIERS, &[(0, "0", Some(&removed))]),
        )],
    });

    let out = convert_and_validate(demo.build());
    let portals: Vec<_> = out.snapshots[0]
        .units
        .iter()
        .filter(|u| u.kind == UnitKind::TwinGate && u.team == Team::Radiant)
        .collect();
    assert_eq!(
        portals.len(),
        2,
        "sanity: both Radiant Fiend's Gate portals must project as UnitKind::TwinGate"
    );
    let has_warped = out
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .any(|ev| matches!(ev, EventKind::GateWarped { unit: Some(_), .. }));
    assert!(
        has_warped,
        "completing Fiend's Gate warp channel must emit EventKind::GateWarped"
    );
}

#[test]
fn underlord_fiends_gate_uses_dark_portal_level_when_warp_modifier_reports_level_one() {
    for (dark_portal_level, complete_tick) in [(2i32, 3098u32), (3i32, 3090u32)] {
        let mut demo = SyntheticDemo::new(HERO_UNDERLORD, HERO_LINA);
        demo.rad_hero.level = 18;
        demo.rad_hero.pos = (-2000.0, -2000.0);
        demo.give_rad_ability(35, "abyssal_underlord_dark_portal", dark_portal_level);

        let portal_name = demo.add_unit_name("npc_dota_unit_underlord_portal");
        let mut gate_a = NpcSpec::new(25, CLS_UNDERLORD_PORTAL, TEAM_RADIANT, (-2000.0, -2000.0));
        gate_a.unit_name_idx = Some(portal_name);
        let mut gate_b = NpcSpec::new(26, CLS_UNDERLORD_PORTAL, TEAM_RADIANT, (2000.0, 2000.0));
        gate_b.unit_name_idx = Some(portal_name);
        demo.npcs.push(gate_a);
        demo.npcs.push(gate_b);

        // Live Source 2 always networks `ability_level = 1` on the portal warp ability/modifier
        // regardless of Dark Portal rank (levels 1/2/3 channel for 3.5s/3.25s/3.0s).
        let warp_name_idx = demo.add_entity_name("abyssal_underlord_portal_warp");
        let mut warp_ab = AbilitySpec::new(40, warp_name_idx, 1);
        warp_ab.class_id = CLS_UNDERLORD_PORTAL_WARP;
        demo.abilities.push(warp_ab);
        let warp_ab_h = Handle::new(40, 1).raw();

        let mod_idx = demo.add_modifier_name("modifier_underlord_portal_warp_channel");
        let rad_h = Handle::new(10, 1).raw();
        let mut chan = ModSpec::new(rad_h, 0, mod_idx);
        chan.ability_level = 1;
        chan.creation_time = 100.0;
        chan.duration = -1.0;
        chan.caster_handle = Some(rad_h);
        chan.ability_handle = Some(warp_ab_h);
        demo.modifiers.push(chan);

        demo.extra_ticks.push(ExtraTick {
            server_tick: complete_tick - 2,
            ops: vec![],
            msgs: vec![],
        });
        let removed = encode_modifier_removed(rad_h, 0, 1);
        demo.extra_ticks.push(ExtraTick {
            server_tick: complete_tick,
            ops: vec![DeltaEnt::Update(10, s2_move_fields(2000.0, 1860.0))],
            msgs: vec![(
                SVC_UPDATE_STRING_TABLE,
                update_string_table(ST_ACTIVE_MODIFIERS, &[(0, "0", Some(&removed))]),
            )],
        });

        let out = convert_and_validate(demo.build());
        let has_warped = out
            .events
            .iter()
            .flat_map(|(_, evs)| evs.iter())
            .any(|ev| matches!(ev, EventKind::GateWarped { unit: Some(_), .. }));
        assert!(
            has_warped,
            "Fiend's Gate at Dark Portal level {dark_portal_level} (warp modifier level 1) must emit EventKind::GateWarped at tick {complete_tick}"
        );
    }
}

#[test]
fn underlord_fiends_gate_keeps_starting_channel_duration_when_dark_portal_levels_up_mid_channel() {
    let mut demo = SyntheticDemo::new(HERO_UNDERLORD, HERO_LINA);
    demo.rad_hero.level = 11;
    demo.rad_hero.pos = (-2000.0, -2000.0);
    // Start channeling at Dark Portal level 1 (3.5s = 105 ticks).
    demo.give_rad_ability(35, "abyssal_underlord_dark_portal", 1);

    let portal_name = demo.add_unit_name("npc_dota_unit_underlord_portal");
    let mut gate_a = NpcSpec::new(25, CLS_UNDERLORD_PORTAL, TEAM_RADIANT, (-2000.0, -2000.0));
    gate_a.unit_name_idx = Some(portal_name);
    let mut gate_b = NpcSpec::new(26, CLS_UNDERLORD_PORTAL, TEAM_RADIANT, (2000.0, 2000.0));
    gate_b.unit_name_idx = Some(portal_name);
    demo.npcs.push(gate_a);
    demo.npcs.push(gate_b);

    let warp_name_idx = demo.add_entity_name("abyssal_underlord_portal_warp");
    let mut warp_ab = AbilitySpec::new(40, warp_name_idx, 1);
    warp_ab.class_id = CLS_UNDERLORD_PORTAL_WARP;
    demo.abilities.push(warp_ab);
    let warp_ab_h = Handle::new(40, 1).raw();

    let mod_idx = demo.add_modifier_name("modifier_underlord_portal_warp_channel");
    let rad_h = Handle::new(10, 1).raw();
    let mut chan = ModSpec::new(rad_h, 0, mod_idx);
    chan.ability_level = 1;
    chan.creation_time = 100.0;
    chan.duration = -1.0;
    chan.caster_handle = Some(rad_h);
    chan.ability_handle = Some(warp_ab_h);
    demo.modifiers.push(chan);

    // Mid-channel at tick 3050: Underlord levels Dark Portal from 1 -> 2 (3.25s = 98 ticks).
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3050,
        ops: vec![DeltaEnt::Update(35, vec![(&[1], Val::I32(2))])],
        msgs: vec![],
    });
    // Still channeling at tick 3103 (past level-2's 3098, 2 ticks before level-1's 3105).
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3103,
        ops: vec![],
        msgs: vec![],
    });
    // Completes at tick 3105 (3.5s = 105 ticks from start) and arrives at gate B.
    let removed = encode_modifier_removed(rad_h, 0, 1);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3105,
        ops: vec![DeltaEnt::Update(10, s2_move_fields(2000.0, 1860.0))],
        msgs: vec![(
            SVC_UPDATE_STRING_TABLE,
            update_string_table(ST_ACTIVE_MODIFIERS, &[(0, "0", Some(&removed))]),
        )],
    });

    let out = convert_and_validate(demo.build());
    let has_warped = out
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .any(|ev| matches!(ev, EventKind::GateWarped { unit: Some(_), .. }));
    assert!(
        has_warped,
        "Dark Portal channel started at level 1 and leveled to 2 mid-channel must still emit EventKind::GateWarped after the level-1 duration (105 ticks)"
    );
}

/// Active toggle-ON abilities (`VOODOO_RESTORATION`, `PULSE_NOVA`) cost 0 mana to toggle off
/// (`dotaoss_world` returns 0 whenever `on == true`), even though Source 2 keeps `m_iManaCost`
/// set to the activation cost (e.g. 25 for level-1 Voodoo Restoration).
#[test]
fn active_toggle_on_voodoo_restoration_reports_zero_mana_cost() {
    let mut demo = SyntheticDemo::new(HERO_WITCH_DOCTOR, HERO_LINA);
    let name_idx = demo.add_entity_name("witch_doctor_voodoo_restoration");
    let mut voodoo = AbilitySpec::new(40, name_idx, 1);
    voodoo.mana_cost = 25;
    voodoo.toggle_state = true;
    demo.abilities.push(voodoo);
    demo.rad_hero.abilities.push(Handle::new(40, 1).raw());

    let out = convert_and_validate(demo.build());
    let wd = out.snapshots[0]
        .units
        .iter()
        .find(|u| u.hero == Some(dotaoss_proto::HeroId::WITCH_DOCTOR))
        .expect("Witch Doctor must be present");
    let ab = wd
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::VOODOO_RESTORATION)
        .expect("sanity: Voodoo Restoration must be projected");
    assert!(ab.on, "sanity: Voodoo Restoration must project on=true");
    assert_eq!(
        ab.mana_cost(),
        Some(0),
        "toggled-ON Voodoo Restoration must report mana_cost=Some(0), got {:?}",
        ab.mana_cost()
    );
}

/// Ground zone radii scale with caster talents (e.g., Enigma `special_bonus_unique_enigma_9`
/// +200 Midnight Pulse radius -> 800) and carried AoE bonus items (e.g., Mars `item_shivas_guard`
/// +60 Arena of Blood radius -> 610). `active_ground_zones` calls `ZoneRadius::resolve(level)`
/// without caster talents or AoE bonus items.
#[test]
fn ground_zone_radius_scales_with_caster_aoe_item_and_talent() {
    let mut demo = SyntheticDemo::new(HERO_ENIGMA, HERO_MARS);
    demo.rad_hero.level = 20;
    demo.dire_hero.level = 18;
    // Radiant Enigma learns Midnight Pulse radius talent (`special_bonus_unique_enigma_9`, +200).
    let mp_h = demo.give_rad_ability(40, "enigma_midnight_pulse", 4);
    demo.give_rad_ability(41, "special_bonus_unique_enigma_9", 1);
    // Dire Mars carries Shiva's Guard (`item_shivas_guard`, +60 bonus_aoe).
    let arena_h = demo.give_dire_ability(42, "mars_arena_of_blood", 3);
    demo.give_dire_item(43, 0, "item_shivas_guard");

    // Thinker 25: Enigma Midnight Pulse at (400, 400).
    demo.npcs
        .push(NpcSpec::new(25, CLS_THINKER, TEAM_RADIANT, (400.0, 400.0)));
    let mp_mod = demo.add_modifier_name("modifier_enigma_midnight_pulse_thinker");
    let mut mp_m = ModSpec::new(Handle::new(25, 1).raw(), 0, mp_mod);
    mp_m.ability_level = 4;
    mp_m.caster_handle = Some(Handle::new(10, 1).raw());
    mp_m.ability_handle = Some(mp_h);
    mp_m.duration = 12.0;
    demo.modifiers.push(mp_m);

    // Thinker 26: Mars Arena of Blood at (-400, -400).
    demo.npcs
        .push(NpcSpec::new(26, CLS_THINKER, TEAM_DIRE, (-400.0, -400.0)));
    let arena_mod = demo.add_modifier_name("modifier_mars_arena_of_blood_thinker");
    let mut arena_m = ModSpec::new(Handle::new(26, 1).raw(), 0, arena_mod);
    arena_m.ability_level = 3;
    arena_m.caster_handle = Some(Handle::new(11, 1).raw());
    arena_m.ability_handle = Some(arena_h);
    arena_m.duration = 5.5;
    demo.modifiers.push(arena_m);

    let out = convert_and_validate(demo.build());
    let view = &out.snapshots[0];
    let mp_zone = view
        .ground_zones
        .iter()
        .find(|z| z.inflictor == dotaoss_proto::Inflictor::Ability(AbilityId::MIDNIGHT_PULSE))
        .expect("sanity: Midnight Pulse GroundZoneView must project");
    let arena_zone = view
        .ground_zones
        .iter()
        .find(|z| z.inflictor == dotaoss_proto::Inflictor::Ability(AbilityId::ARENA_OF_BLOOD))
        .expect("sanity: Arena of Blood GroundZoneView must project");
    let zone_r = |z: &dotaoss_proto::GroundZoneView| match z.shape {
        dotaoss_proto::ZoneShape::Circle { radius } => radius,
        dotaoss_proto::ZoneShape::Ring { outer, .. } => outer,
        dotaoss_proto::ZoneShape::Wall { half_width, .. } => half_width,
    };
    assert!(
        zone_r(mp_zone) >= 600 && zone_r(arena_zone) >= 550,
        "sanity: base radii must project (mp={}, arena={})",
        zone_r(mp_zone),
        zone_r(arena_zone)
    );
    assert_eq!(
        (zone_r(mp_zone), zone_r(arena_zone)),
        (800, 610),
        "Midnight Pulse with +200 talent must project radius 800 and Arena of Blood with Shiva's Guard (+60 AoE) must project radius 610"
    );
}

#[test]
fn backpack_aoe_item_does_not_widen_ground_zone_radius() {
    let run = |slot: usize| -> i32 {
        let mut demo = SyntheticDemo::new(HERO_ENIGMA, HERO_MARS);
        demo.dire_hero.level = 18;
        let arena_h = demo.give_dire_ability(42, "mars_arena_of_blood", 3);
        demo.give_dire_item(43, slot, "item_shivas_guard");

        demo.npcs
            .push(NpcSpec::new(26, CLS_THINKER, TEAM_DIRE, (-400.0, -400.0)));
        let arena_mod = demo.add_modifier_name("modifier_mars_arena_of_blood_thinker");
        let mut arena_m = ModSpec::new(Handle::new(26, 1).raw(), 0, arena_mod);
        arena_m.ability_level = 3;
        arena_m.caster_handle = Some(Handle::new(11, 1).raw());
        arena_m.ability_handle = Some(arena_h);
        arena_m.duration = 5.5;
        demo.modifiers.push(arena_m);

        let out = convert_and_validate(demo.build());
        let zone = out.snapshots[0]
            .ground_zones
            .iter()
            .find(|z| z.inflictor == dotaoss_proto::Inflictor::Ability(AbilityId::ARENA_OF_BLOOD))
            .expect("sanity: Arena of Blood GroundZoneView must project");
        match zone.shape {
            dotaoss_proto::ZoneShape::Circle { radius } => radius,
            dotaoss_proto::ZoneShape::Ring { outer, .. } => outer,
            dotaoss_proto::ZoneShape::Wall { half_width, .. } => half_width,
        }
    };

    assert_eq!(
        run(0),
        610,
        "active inventory Shiva's Guard must widen Arena of Blood to 610"
    );
    assert_eq!(
        run(6),
        550,
        "backpack Shiva's Guard (slot 6) must not widen Arena of Blood past base radius 550"
    );
}

/// Casting a second ground zone of the same ability at the same spot while an older cast
/// is still expiring must not silently drop the fresher cast behind the older thinker.
/// `active_ground_zones` deduplicates by `(ability, team, quantized_pos)` without sorting
/// newest-first or distinguishing separate casts by `creation_time`.
#[test]
fn recast_ground_zone_at_same_spot_not_dropped_behind_older_thinker() {
    let mut demo = SyntheticDemo::new(HERO_SLARDAR, HERO_LINA);
    let crush_h = demo.give_rad_ability(40, "slardar_slithereen_crush", 4);
    let puddle_mod = demo.add_modifier_name("modifier_slardar_puddle_thinker");
    let rad_h = Handle::new(10, 1).raw();

    // Older thinker (entity 25, slot 0): expires in 1.0s (30 ticks left at t=100.0s).
    demo.npcs
        .push(NpcSpec::new(25, CLS_THINKER, TEAM_RADIANT, (400.0, 400.0)));
    let mut older = ModSpec::new(Handle::new(25, 1).raw(), 0, puddle_mod);
    older.ability_level = 4;
    older.creation_time = 94.0;
    older.duration = 7.0;
    older.caster_handle = Some(rad_h);
    older.ability_handle = Some(crush_h);
    demo.modifiers.push(older);

    // Newer recast thinker (entity 26, slot 1) at the exact same spot: 6.5s (195 ticks left at t=100.0s).
    demo.npcs
        .push(NpcSpec::new(26, CLS_THINKER, TEAM_RADIANT, (400.0, 400.0)));
    let mut newer = ModSpec::new(Handle::new(26, 1).raw(), 0, puddle_mod);
    newer.serial_num = 2;
    newer.ability_level = 4;
    newer.creation_time = 99.5;
    newer.duration = 7.0;
    newer.caster_handle = Some(rad_h);
    newer.ability_handle = Some(crush_h);
    demo.modifiers.push(newer);

    let out = convert_and_validate(demo.build());
    let puddles: Vec<_> = out.snapshots[0]
        .ground_zones
        .iter()
        .filter(|z| z.inflictor == dotaoss_proto::Inflictor::Ability(AbilityId::SLITHEREEN_CRUSH))
        .collect();
    assert!(
        !puddles.is_empty(),
        "sanity: at least one Slardar puddle GroundZoneView must project"
    );
    let max_left = puddles
        .iter()
        .map(|z| z.remaining.count())
        .max()
        .unwrap_or(0);
    assert!(
        max_left >= 180,
        "freshly recast puddle (195 ticks left) must not be dropped behind older 30-tick thinker; max remaining_ticks={max_left} across {puddles:?}"
    );
}

/// Linear spell projectiles outside the 19-entry `linear_projectile_ability` allowlist
/// (such as Lion's `EARTH_SPIKE`) lose their `inflictor` (`None`) on both `ProjectileView`
/// and `EventKind::ProjectileLaunched`.
#[test]
fn linear_projectile_preserves_inflictor_beyond_hardcoded_allowlist() {
    let mut demo = SyntheticDemo::new(HERO_LION, HERO_LINA);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (600.0, 0.0);
    demo.give_rad_ability(40, "lion_impale", 1);

    demo.extra_ticks.push(ExtraTick {
        server_tick: 3001,
        ops: vec![],
        msgs: vec![(
            DOTA_UM_SPECTATOR_UNIT_ORDERS,
            encode_order_cast_position(5, 10, 40, 600.0, 0.0),
        )],
    });
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![(
            DOTA_UM_CREATE_LINEAR_PROJECTILE,
            encode_create_linear_projectile(10, 77, (0.0, 0.0), (1600.0, 0.0), 1600.0, 850.0),
        )],
    });

    let out = convert_and_validate(demo.build());
    let lin_proj = out
        .snapshots
        .iter()
        .flat_map(|v| v.projectiles.iter())
        .find(|p| !p.homing)
        .expect("sanity: CreateLinearProjectile must produce a linear ProjectileView");
    let launched = out
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .find_map(|ev| match *ev {
            EventKind::ProjectileLaunched { inflictor, .. } => Some(inflictor),
            _ => None,
        })
        .expect("sanity: CreateLinearProjectile must emit EventKind::ProjectileLaunched");
    assert_eq!(
        (lin_proj.inflictor, launched),
        (
            Some(Inflictor::Ability(AbilityId::EARTH_SPIKE)),
            Some(Inflictor::Ability(AbilityId::EARTH_SPIKE)),
        ),
        "Lion Earth Spike linear projectile must preserve AbilityId::EARTH_SPIKE inflictor"
    );
}

/// Tracking spell missiles emitted via `TE_ProjectileLoc` (which carries no ability handle on the
/// wire) rely on `tracking_projectile_ability`, whose 12-entry allowlist omits spells like Sniper's
/// `ASSASSINATE`, dropping `ProjectileView::inflictor` to `None` and suppressing `EventKind::Landed`.
#[test]
fn tracking_projectile_loc_preserves_inflictor_and_emits_landed_beyond_allowlist() {
    let mut demo = SyntheticDemo::new(HERO_SNIPER, HERO_LINA);
    demo.rad_hero.level = 6;
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (1000.0, 0.0);
    demo.give_rad_ability(40, "sniper_assassinate", 1);

    let rad_h = Handle::new(10, 1).raw();
    let dire_h = Handle::new(11, 1).raw();
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3001,
        ops: vec![],
        msgs: vec![(
            DOTA_UM_SPECTATOR_UNIT_ORDERS,
            encode_order_cast_target(5, &[10], 40, 11),
        )],
    });
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![(
            DOTA_UM_TE_PROJECTILE_LOC,
            encode_tracking_projectile_loc(rad_h, dire_h, (0.0, 0.0), 2500, false, 88, 3002),
        )],
    });
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3008,
        ops: vec![],
        msgs: vec![(
            DOTA_UM_TE_DESTROY_PROJECTILE,
            encode_destroy_tracking_projectile(88),
        )],
    });

    let out = convert_and_validate(demo.build());
    let track_proj = out
        .snapshots
        .iter()
        .flat_map(|v| v.projectiles.iter())
        .find(|p| p.homing && p.model.is_none())
        .expect("sanity: TE_ProjectileLoc must produce a non-attack tracking ProjectileView");
    let landed_assassinate = out.events.iter().flat_map(|(_, evs)| evs.iter()).any(|ev| {
        matches!(
            ev,
            EventKind::Landed {
                inflictor: Inflictor::Ability(AbilityId::ASSASSINATE),
                ..
            }
        )
    });
    assert_eq!(
        track_proj.inflictor,
        Some(Inflictor::Ability(AbilityId::ASSASSINATE)),
        "Sniper Assassinate TE_ProjectileLoc must preserve AbilityId::ASSASSINATE inflictor"
    );
    assert!(
        landed_assassinate,
        "Sniper Assassinate TE_ProjectileLoc destruction on target must emit EventKind::Landed"
    );
}

/// When teleporting onto a moving allied unit (Boots of Travel / Boots of Travel 2), the hero
/// lands at the ally's live position (`TeleportView::building`), even if that ally moved more than
/// 800 units from the initial `v_start` coordinate. `diff_teleports` compares only against the
/// stale `prev.view.destination` within 800 units, misreporting a completed landing as `landed: false`.
#[test]
#[ignore = "pv3 RED: diff_teleports misreports Boots of Travel landing on a moving ally as landed=false"]
fn boots_of_travel_landing_on_moving_ally_emits_landed_true() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_LINA);
    demo.rad_hero.pos = (-4000.0, -4000.0);
    // Allied Radiant hero (entity 12) starts at (0, 0) and moves to (1500, 0) during the TP channel.
    let ally_cls = demo.register_hero_class(HERO_LION);
    let mut ally = HeroSpec::new(12, ally_cls, TEAM_RADIANT, 2);
    ally.pos = (0.0, 0.0);
    demo.extra_heroes.push(ally);

    let tp_mod = demo.add_modifier_name("modifier_teleporting");
    let rad_h = Handle::new(10, 1).raw();
    let ally_h = Handle::new(12, 1).raw();
    let mut tp = ModSpec::new(rad_h, 0, tp_mod);
    tp.creation_time = 100.0;
    tp.duration = 3.0;
    tp.caster_handle = Some(rad_h);
    tp.v_end = Some((0.0, 0.0, 128.0));
    tp.custom_entity = Some(ally_h);
    demo.modifiers.push(tp);

    // Tick 3088: ally has moved 1500 units east while TP is still channeling.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3088,
        ops: vec![DeltaEnt::Update(12, s2_move_fields(1500.0, 0.0))],
        msgs: vec![],
    });
    // Tick 3090: TP channel completes; Radiant hero lands right beside the ally at (1500, 50).
    let removed = encode_modifier_removed(rad_h, 0, 1);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3090,
        ops: vec![DeltaEnt::Update(10, s2_move_fields(1500.0, 50.0))],
        msgs: vec![(
            SVC_UPDATE_STRING_TABLE,
            update_string_table(ST_ACTIVE_MODIFIERS, &[(0, "0", Some(&removed))]),
        )],
    });

    let out = convert_and_validate(demo.build());
    let saw_tp_view = out
        .snapshots
        .iter()
        .any(|v| v.teleports.iter().any(|t| t.building.index() == 12));
    assert!(
        saw_tp_view,
        "sanity: active TeleportView targeting allied unit 12 must project during channel"
    );
    let landed = out
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .find_map(|ev| match *ev {
            EventKind::Teleported { landed, .. } => Some(landed),
            _ => None,
        })
        .expect("sanity: ending modifier_teleporting must emit EventKind::Teleported");
    assert!(
        landed,
        "Boots of Travel landing beside moving ally 12 at (1500, 50) must report landed=true"
    );
}
