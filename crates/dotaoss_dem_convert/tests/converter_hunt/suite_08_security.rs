//! converter RED security, adversarial-input, and wire-invariant contracts.
//!
//! Every test feeds a crafted / hostile synthetic Source 2 `.dem` recording into
//! `dotaoss_dem_convert::convert_reader` and asserts that the converter either fails cleanly or
//! emits a bounded, Fog-of-War-safe `.drp` accepted by `dotaoss_client_sdk::ClientSession`.

use crate::support::{
    CLS_COURIER, CLS_CREEP_LANE, DOTA_UM_COMBAT_LOG_BULK_DATA, DOTA_UM_PARTICLE_MANAGER, DeltaEnt,
    ExtraTick, HERO_AXE, HERO_LINA, ModSpec, NpcSpec, SyntheticDemo, TEAM_DIRE, TEAM_RADIANT, Val,
    convert_and_validate, encode_combat_log_bulk, encode_combat_log_damage,
    encode_combat_log_death, encode_particle_create, encode_particle_update_transform,
    try_convert_and_validate_with_opts,
};
use dotadem::Handle;
use dotaoss_dem_convert::ConvertOptions;
use dotaoss_proto::{EffectId, HeroId, SlotId};

// ---------------------------------------------------------------------------
// DC-083: Pause toggles bypass options.max_ticks budget
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: emit_pause_changed/write_pause bypasses admit_tick and options.max_ticks"]
fn pause_toggles_respect_max_ticks_budget() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
    demo.base_server_tick = 3000;
    demo.game_start_time = 90.0;

    // Alternate m_bGamePaused true <-> false across 4 gameplay ticks with max_ticks = 4.
    let mut srv = 3002u32;
    for _ in 0..4 {
        demo.extra_ticks.push(ExtraTick {
            server_tick: srv,
            ops: vec![DeltaEnt::Update(1, vec![(&[0, 1], Val::Bool(true))])],
            msgs: vec![],
        });
        srv += 2;
        demo.extra_ticks.push(ExtraTick {
            server_tick: srv,
            ops: vec![DeltaEnt::Update(1, vec![(&[0, 1], Val::Bool(false))])],
            msgs: vec![],
        });
        srv += 2;
    }

    let opts = ConvertOptions {
        max_ticks: 4,
        trailer: false,
        ..ConvertOptions::default()
    };
    let (decoded, _stats, _) = try_convert_and_validate_with_opts(demo.build(), opts)
        .expect("pause-toggled demo must convert and validate");
    assert!(
        decoded.snapshots.len() <= 4,
        "emitted Spectate frames ({}) must respect ConvertOptions::max_ticks (4)",
        decoded.snapshots.len()
    );
}

// ---------------------------------------------------------------------------
// DC-084: Death recap i32 saturation causes ClientSession::ingest rejection
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: SeatDamageLedger::build_recap saturates total past i32::MAX, failing ClientSession validation"]
fn death_recap_overflow_preserves_client_session_validity() {
    // 250 physical + 250 magical hits of 10,000,000 (MOST) in the recap window followed by death:
    // recap.physical + recap.magical overflows i32 while recap.total saturates to i32::MAX,
    // which dotaoss_client_sdk::session::validate::death_recap rejects.
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
    demo.base_server_tick = 3000; // 100.0s
    demo.game_start_time = 90.0;
    demo.combat_log_names = vec!["npc_dota_hero_axe", "npc_dota_hero_lina"];

    let mut entries = Vec::with_capacity(501);
    for _ in 0..250 {
        entries.push(encode_combat_log_damage(0, 1, 10_000_000, 1, 100.5));
        entries.push(encode_combat_log_damage(0, 1, 10_000_000, 2, 100.5));
    }
    entries.push(encode_combat_log_death(0, 1, 101.0));
    let bulk = encode_combat_log_bulk(&entries);

    demo.extra_ticks.push(ExtraTick {
        server_tick: 3030, // 101.0s: Lina dies
        ops: vec![DeltaEnt::Update(
            demo.rad_hero.idx,
            vec![(&[5], Val::I32(2)), (&[6], Val::I32(0))],
        )],
        msgs: vec![(DOTA_UM_COMBAT_LOG_BULK_DATA, bulk)],
    });

    let opts = ConvertOptions {
        trailer: false,
        ..ConvertOptions::default()
    };
    let res = try_convert_and_validate_with_opts(demo.build(), opts);
    assert!(
        res.is_ok(),
        "extreme combat-log damage recap must still pass ClientSession validation, got: {:?}",
        res.err()
    );
}

// ---------------------------------------------------------------------------
// DC-085: Unclamped ParticleManager ground-zone radius bypasses Fog of War
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: GroundEffects::radius emits i32::MAX from crafted particle CP, bypassing SideProjector FoW"]
fn ground_zone_particle_radius_is_bounded_against_fow_bypass() {
    // Radiant stands in Radiant fountain (-6500, -6500); Dire stands in Dire fountain (6000, 6000)
    // deep in fog and emits a jakiro_macropyre particle with crafted radius CP4.x = 1e30.
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
    demo.rad_hero.pos = (-6500.0, -6500.0);
    demo.rad_hero.vision = Some((1800, 800));
    demo.dire_hero.pos = (6000.0, 6000.0);
    demo.dire_hero.vision = Some((1800, 800));
    demo.rad_hidden_indices = vec![demo.dire_hero.idx];

    let dire_h = Handle::new(demo.dire_hero.idx, 1).raw();
    let create = encode_particle_create(
        77,
        "particles/units/heroes/hero_jakiro/jakiro_macropyre.vpcf",
        dire_h,
    );
    let cp0_pos = encode_particle_update_transform(77, 0, 6000.0, 6000.0, 0.0);
    let cp1_end = encode_particle_update_transform(77, 1, 6200.0, 6000.0, 0.0);
    let cp2_dur = encode_particle_update_transform(77, 2, 10.0, 0.0, 0.0);
    let cp4_rad = encode_particle_update_transform(77, 4, 1.0e30, 0.0, 0.0);

    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![
            (DOTA_UM_PARTICLE_MANAGER, create),
            (DOTA_UM_PARTICLE_MANAGER, cp0_pos),
            (DOTA_UM_PARTICLE_MANAGER, cp1_end),
            (DOTA_UM_PARTICLE_MANAGER, cp2_dur),
            (DOTA_UM_PARTICLE_MANAGER, cp4_rad),
        ],
    });

    let decoded = convert_and_validate(demo.build());
    let rad_view = decoded.rad_views.last().expect("Radiant view");
    assert!(
        rad_view.ground_zones.is_empty(),
        "crafted huge particle radius must be bounded so a fogged Dire zone at (6000,6000) never leaks to Radiant at (-6500,-6500): {:?}",
        rad_view.ground_zones
    );
}

// ---------------------------------------------------------------------------
// DC-086: Negative reliable_gold is not clamped to non-negative
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: PlayerView::reliable_gold passes negative m_iReliableGold unclamped"]
fn negative_reliable_gold_is_clamped_to_non_negative() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
    demo.rad_reliable_gold = -5000;

    let decoded = convert_and_validate(demo.build());
    let view = decoded.snapshots.last().expect("snapshot");
    let rad_player = view
        .players
        .iter()
        .find(|p| p.slot == SlotId::of::<0>())
        .expect("Radiant player");
    assert!(
        rad_player.reliable_gold().unwrap_or(0) >= 0,
        "PlayerView::reliable_gold must be clamped to >= 0 like gold and net worth, got {:?}",
        rad_player.reliable_gold()
    );
}

// ---------------------------------------------------------------------------
// DC-087: NaN creation_time modifier admitted by LiveModifier::holds
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: LiveModifier::holds admits NaN creation_time modifiers as permanent active effects"]
fn nan_creation_time_modifier_is_not_admitted_as_permanent_effect() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
    let mod_cls = demo.add_modifier_name("modifier_stunned");
    let mut corrupt = ModSpec::new(Handle::new(demo.rad_hero.idx, 1).raw(), 0, mod_cls);
    corrupt.creation_time = f32::NAN;
    corrupt.duration = 5.0;
    demo.modifiers.push(corrupt);

    let decoded = convert_and_validate(demo.build());
    let view = decoded.snapshots.last().expect("snapshot");
    let lina = view
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::LINA))
        .expect("Lina");
    assert!(
        !lina.effects.iter().any(|e| e.id == EffectId::STUNNED),
        "modifier with NaN creation_time must not be projected as an eternal active effect: {:?}",
        lina.effects
    );
}

// ---------------------------------------------------------------------------
// DC-088: Two live couriers for one seat fail ClientSession validation
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: duplicate owned CDOTA_Unit_Courier entities emit AmbiguousOwnCourier rejected by ClientSession"]
fn duplicate_owned_couriers_preserve_client_session_validity() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
    let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
    for (idx, pos) in [(30, (100.0, 0.0)), (31, (150.0, 0.0))] {
        let mut c = NpcSpec::new(idx, CLS_COURIER, TEAM_RADIANT, pos);
        c.owner_handle = rad_h;
        c.player_id = 0;
        demo.npcs.push(c);
    }

    let opts = ConvertOptions {
        trailer: false,
        ..ConvertOptions::default()
    };
    let res = try_convert_and_validate_with_opts(demo.build(), opts);
    assert!(
        res.is_ok(),
        "duplicate owned couriers in a hostile demo must not emit AmbiguousOwnCourier: {:?}",
        res.err()
    );
}

// ---------------------------------------------------------------------------
// DC-089: Live + dead courier for same seat fails ClientSession validation
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: simultaneous live and dead courier for one seat sets courier_respawn_left while live courier stands"]
fn live_and_dead_courier_for_same_seat_preserves_client_session_validity() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
    let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
    let mut live = NpcSpec::new(30, CLS_COURIER, TEAM_RADIANT, (100.0, 0.0));
    live.owner_handle = rad_h;
    live.player_id = 0;
    let mut dead = NpcSpec::new(31, CLS_COURIER, TEAM_RADIANT, (150.0, 0.0));
    dead.owner_handle = rad_h;
    dead.player_id = 0;
    dead.life_state = 2;
    dead.hp = 0;
    dead.respawn_time = 150.0;
    demo.rad_courier_handle = Some(Handle::new(dead.idx, 1).raw());
    demo.npcs.push(live);
    demo.npcs.push(dead);

    let opts = ConvertOptions {
        trailer: false,
        ..ConvertOptions::default()
    };
    let res = try_convert_and_validate_with_opts(demo.build(), opts);
    assert!(
        res.is_ok(),
        "simultaneous live and dead courier entities for one seat must not fail ClientSession: {:?}",
        res.err()
    );
}

// ---------------------------------------------------------------------------
// DC-090: Primary hero entity team mismatch fails ClientSession validation
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: primary hero uses raw m_iTeamNum without matching roster seat team, failing ClientSession InvalidOwnHero"]
fn primary_hero_team_mismatch_preserves_client_session_validity() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
    // CDOTA_PlayerResource says player 0 is Radiant, while the hero entity's m_iTeamNum is Dire.
    demo.rad_hero.team = TEAM_DIRE;

    let opts = ConvertOptions {
        trailer: false,
        ..ConvertOptions::default()
    };
    let res = try_convert_and_validate_with_opts(demo.build(), opts);
    assert!(
        res.is_ok(),
        "corrupt primary hero m_iTeamNum disagreeing with roster team must not fail ClientSession: {:?}",
        res.err()
    );
}

// ---------------------------------------------------------------------------
// DC-091: m_hSelectedHero pointing to non-hero fails ClientSession validation
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: m_hSelectedHero referencing a non-hero entity emits non-Hero player.unit rejected by ClientSession"]
fn selected_hero_handle_to_non_hero_preserves_client_session_validity() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
    let creep = NpcSpec::new(35, CLS_CREEP_LANE, TEAM_RADIANT, (100.0, 0.0));
    demo.npcs.push(creep);
    demo.rad_selected_hero_override = Some(Handle::new(35, 1).raw());

    let opts = ConvertOptions {
        trailer: false,
        ..ConvertOptions::default()
    };
    let res = try_convert_and_validate_with_opts(demo.build(), opts);
    assert!(
        res.is_ok(),
        "corrupt m_hSelectedHero pointing to a lane creep must not emit InvalidOwnHero: {:?}",
        res.err()
    );
}
