//! Synthetic converter RED contracts (DC-240..DC-247).
//!
//! Each test constructs a minimal self-contained Source 2 `.dem` recording, runs
//! `convert_reader`, validates the resulting `.drp` through both full-spectator and
//! side-projected `ClientSession` validators, and asserts a confirmed parity bug against
//! `dotaoss_world` / `dotaoss_core` rules:
//! - DC-240: `Draft::observe` latches `over = state > STRATEGY_TIME`, aborting draft capture when
//!   pre-selection states (`WAIT_FOR_MAP_TO_LOAD` / `PLAYER_DRAFT`) precede `HERO_SELECTION`.
//! - DC-241: `flush_match_start` computes anonymized Dire seat names via `slot.saturating_sub(4)`,
//!   emitting duplicate `"Dire 0"` names in short-roster (1v1/2v2/3v3/4v4) matches.
//! - DC-242: `effect_terms::untold_cause` omits consumed `BLOOD_GRENADE` and `ROYALE_WITH_CHEESE`
//!   modifiers, dropping `EffectView::inflictor` to `None`.
//! - DC-243: `reset_pregame_state` on pregame hero swap omits `self.recaps` and
//!   `self.lifecycle_jumps`, leaking pre-swap damage into post-swap death recaps and fabricating
//!   a `PositionDiscontinuity` on the first post-swap snapshot.
//! - DC-244: `CombatUnits::clear()` omits resetting `self.latest = 0`, breaking post-swap
//!   `Clue::Standing` unit resolution when the restarted timeline's tick is `<=` pre-swap `latest`.
//! - DC-245: `derive_unit_activity` queries `unit_definition` without template, returning
//!   `base_move_speed = 0` and locking Spirit Bear / summon `activity.rate_bp` at `10_000`.
//! - DC-246: `tick_passes` sets `hasted = move_speed >= MAX_MOVE_SPEED`, falsely applying
//!   `ActivityFlags::HASTE` to non-hasted 550 MS heroes without a haste KV modifier.
//! - DC-247: `tick_passes` omits `unit_body.def.flies` when computing `activity.modifiers`,
//!   dropping `ActivityFlags::FLYING` on naturally flying summons and Stone Remnants.

use crate::support::*;
use dotadem::Handle;
use dotaoss_dem_convert::ConvertOptions;
use dotaoss_proto::{
    AbilityId, ActivityFlags, EffectId, EntityId, EventKind, Fixed, HeroId, Inflictor, ItemId,
    SlotId, StatusFlags, UnitKind,
};
use dotaoss_replay::meta::MetaRecord;

const CAPTAINS_MODE: i32 = 2;

// ---------------------------------------------------------------------------
// DC-240: Draft::observe latches `over = state > STRATEGY_TIME` on pre-selection states
// ---------------------------------------------------------------------------

#[test]
fn draft_observation_survives_pre_selection_map_load_and_player_draft_states() {
    let mut demo = SyntheticDemo::new(HERO_SNIPER, HERO_PUDGE);
    demo.game_mode = CAPTAINS_MODE;
    // State 10 (WAIT_FOR_MAP_TO_LOAD) arrives before HERO_SELECTION (2).
    demo.initial_game_state = 10;
    demo.base_server_tick = 1000;
    demo.game_start_time = 90.0;

    // Tick 1100: transition into HERO_SELECTION (2) with Captains Mode bans and picks.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 1100,
        ops: vec![DeltaEnt::Update(
            1,
            vec![
                (&[0, 0], Val::I32(2)), // DOTA_GAMERULES_STATE_HERO_SELECTION
                (&[0, 15, 0], Val::I32(HERO_AXE.valve_id)),
                (&[0, 15, 7], Val::I32(HERO_LINA.valve_id)),
                (&[0, 16, 0], Val::I32(HERO_SNIPER.valve_id)),
                (&[0, 16, 5], Val::I32(HERO_PUDGE.valve_id)),
            ],
        )],
        msgs: vec![],
    });
    // Tick 3000: transition into GAME_IN_PROGRESS (5).
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3000,
        ops: vec![DeltaEnt::Update(1, vec![(&[0, 0], Val::I32(5))])],
        msgs: vec![],
    });

    let (_decoded, _stats, meta) = convert_and_validate_full(demo.build());
    assert!(
        meta.iter()
            .any(|r| matches!(r, MetaRecord::DraftOpened { mode: 2, .. })),
        "sanity: Captains Mode game mode must be recorded in replay metadata; meta={meta:?}"
    );
    let bans: Vec<_> = meta
        .iter()
        .filter_map(|r| match *r {
            MetaRecord::DraftStep {
                kind: dotaoss_replay::meta::DraftStepKind::Ban,
                team,
                hero: Some(hero),
                ..
            } => Some((team, hero)),
            _ => None,
        })
        .collect();
    assert_eq!(
        bans,
        vec![(Some(0), HeroId::AXE.0), (Some(1), HeroId::LINA.0)],
        "Draft::observe must not latch over on WAIT_FOR_MAP_TO_LOAD (10) before HERO_SELECTION (2); meta={meta:?}"
    );
}

// ---------------------------------------------------------------------------
// DC-241: Anonymized Dire seat names number from 0 in short rosters
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: flush_match_start uses slot.saturating_sub(4) for anonymized Dire seat names in short rosters"]
fn anonymized_dire_seat_names_number_from_one_in_short_rosters() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
    let sniper_cls = demo.register_hero_class(HERO_SNIPER);
    let pudge_cls = demo.register_hero_class(HERO_PUDGE);

    // 2v2 roster: Radiant players 0 & 2 (slots 0, 1), Dire players 1 & 3 (slots 2, 3).
    let mut rad2 = HeroSpec::new(12, sniper_cls, TEAM_RADIANT, 2);
    rad2.pos = (-200.0, 0.0);
    let rad2_h = Handle::new(rad2.idx, 1).raw();
    demo.extra_heroes.push(rad2);

    let mut dire2 = HeroSpec::new(13, pudge_cls, TEAM_DIRE, 3);
    dire2.pos = (400.0, 0.0);
    let dire2_h = Handle::new(dire2.idx, 1).raw();
    demo.extra_heroes.push(dire2);

    // 2v2 roster without distinct team_slot fields (triggers read_roster's compact slot
    // allocation: Radiant slots 0, 1; Dire slots 2, 3).
    demo.extra_pr_fields.extend([
        (vec![0, 2, 0], Val::I32(TEAM_RADIANT)),
        (vec![0, 2, 1], Val::I32(2)),
        (vec![1, 2, 0], Val::I32(HERO_SNIPER.valve_id)),
        (vec![1, 2, 1], Val::U32(rad2_h)),
        (vec![1, 2, 2], Val::I32(0)),
        (vec![1, 2, 3], Val::I32(1)),
        (vec![1, 2, 4], Val::I32(0)),
        (vec![0, 3, 0], Val::I32(TEAM_DIRE)),
        (vec![0, 3, 1], Val::I32(2)),
        (vec![1, 3, 0], Val::I32(HERO_PUDGE.valve_id)),
        (vec![1, 3, 1], Val::U32(dire2_h)),
        (vec![1, 3, 2], Val::I32(0)),
        (vec![1, 3, 3], Val::I32(1)),
        (vec![1, 3, 4], Val::I32(0)),
    ]);

    let (decoded, _, _) = try_convert_and_validate_with_opts(
        demo.build(),
        ConvertOptions {
            anonymize_names: true,
            trailer: false,
            ..ConvertOptions::default()
        },
    )
    .expect("2v2 demo must convert cleanly");

    let names: Vec<(u8, String)> = decoded
        .seat_names
        .iter()
        .map(|(slot, name)| (slot.index(), name.clone()))
        .collect();
    assert_eq!(
        &names[..2],
        &[(0, "Radiant 1".to_owned()), (1, "Radiant 2".to_owned())],
        "sanity: Radiant slots must be anonymized as Radiant 1 and Radiant 2; names={names:?}"
    );
    assert_eq!(
        &names[2..],
        &[(2, "Dire 1".to_owned()), (3, "Dire 2".to_owned())],
        "anonymized Dire seat names in a 2v2 roster must be Dire 1 and Dire 2, not duplicate Dire 0; names={names:?}"
    );
}

// ---------------------------------------------------------------------------
// DC-242: Consumed Blood Grenade and Royale with Cheese omit EffectView::inflictor
// ---------------------------------------------------------------------------

#[test]
fn consumed_blood_grenade_and_royale_with_cheese_preserve_effect_inflictor() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
    let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
    let dire_h = Handle::new(demo.dire_hero.idx, 1).raw();

    let grenade_mod = demo.add_modifier_name("modifier_item_blood_grenade_debuff");
    let cheese_mod = demo.add_modifier_name("modifier_item_royale_with_cheese");

    // Consumed Blood Grenade debuff on Dire Axe: item entity already destroyed (`ability_handle = None`).
    let mut grenade = ModSpec::new(dire_h, 0, grenade_mod);
    grenade.caster_handle = Some(rad_h);
    grenade.creation_time = 99.0;
    grenade.duration = 5.0;
    demo.modifiers.push(grenade);

    // Consumed Royale with Cheese shield on Radiant Lina: item entity destroyed (`ability_handle = None`).
    let mut cheese = ModSpec::new(rad_h, 0, cheese_mod);
    cheese.caster_handle = Some(rad_h);
    cheese.creation_time = 95.0;
    cheese.duration = -1.0;
    cheese.armor = Some(0);
    demo.modifiers.push(cheese);

    let decoded = convert_and_validate(demo.build());
    let snap = decoded.snapshots.last().expect("final snapshot");

    let axe = snap
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::AXE))
        .expect("Dire Axe");
    let lina = snap
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::LINA))
        .expect("Radiant Lina");

    let grenade_effect = axe
        .effects
        .iter()
        .find(|e| e.id == EffectId::BLOOD_GRENADE)
        .expect("sanity: BLOOD_GRENADE effect must be projected on Axe");
    let cheese_effect = lina
        .effects
        .iter()
        .find(|e| e.id == EffectId::ROYALE_WITH_CHEESE_SHIELD)
        .expect("sanity: ROYALE_WITH_CHEESE_SHIELD effect must be projected on Lina");
    assert!(
        lina.barriers
            .iter()
            .any(|b| b.inflictor == Some(Inflictor::Item(ItemId::ROYALE_WITH_CHEESE))),
        "sanity: Royale with Cheese BarrierView must already identify ItemId::ROYALE_WITH_CHEESE; barriers={:?}",
        lina.barriers
    );

    assert_eq!(
        grenade_effect.inflictor,
        Some(Inflictor::Item(ItemId::BLOOD_GRENADE)),
        "consumed Blood Grenade EffectView must preserve ItemId::BLOOD_GRENADE inflictor"
    );
    assert_eq!(
        cheese_effect.inflictor,
        Some(Inflictor::Item(ItemId::ROYALE_WITH_CHEESE)),
        "consumed Royale with Cheese EffectView must preserve ItemId::ROYALE_WITH_CHEESE inflictor"
    );
}

// ---------------------------------------------------------------------------
// DC-243: reset_pregame_state omits viewer RecapTracker and LifecycleAndJumpTracker
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: reset_pregame_state omits self.recaps and self.lifecycle_jumps on pregame hero swap"]
fn pregame_hero_swap_clears_viewer_recap_and_lifecycle_trackers() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
    demo.initial_game_state = 4; // PRE_GAME
    demo.base_server_tick = 2580; // 86.0s (4s before 90.0s horn)
    demo.game_start_time = 90.0;
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (200.0, 0.0);

    demo.combat_log_names = vec![
        "npc_dota_hero_lina",
        "npc_dota_hero_axe",
        "npc_dota_hero_sniper",
    ];
    let cl_lina = 0u32;
    let cl_axe = 1u32;
    let cl_sniper = 2u32;

    let sniper_cls = demo.register_hero_class(HERO_SNIPER);
    let mut swapped = HeroSpec::new(12, sniper_cls, TEAM_RADIANT, 0);
    swapped.pos = (-6800.0, -6400.0);
    let swapped_fields = swapped.fields();
    let swapped_h = Handle::new(swapped.idx, 1).raw();

    // Tick 2600 (PRE_GAME, 86.67s, before swap): Dire Axe deals 300 damage to slot 0's Lina.
    let pre_swap_dmg = encode_combat_log_damage_ex(
        cl_axe,
        cl_lina,
        None,
        300,
        1, // physical
        true,
        true,
        false,
        TEAM_DIRE as u32,
        TEAM_RADIANT as u32,
        2600.0 / 30.0,
    );
    let pre_bulk = encode_combat_log_bulk(&[pre_swap_dmg]);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 2600,
        ops: vec![],
        msgs: vec![(DOTA_UM_COMBAT_LOG_BULK_DATA, pre_bulk)],
    });

    // Tick 2640 (PRE_GAME, 88.0s): Radiant swaps Lina -> Sniper; Dire Axe moves to (6500, 6200).
    let (ax, ay, avx, avy) = s2_pos(6500.0, 6200.0);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 2640,
        ops: vec![
            DeltaEnt::Create(swapped.idx, sniper_cls, swapped_fields),
            DeltaEnt::Update(
                demo.dire_hero.idx,
                vec![
                    (&[0, 0], Val::U32(ax)),
                    (&[0, 1], Val::U32(ay)),
                    (&[0, 2], Val::F32(avx)),
                    (&[0, 3], Val::F32(avy)),
                ],
            ),
            DeltaEnt::Update(
                2,
                vec![
                    (&[1, 0, 0], Val::I32(HERO_SNIPER.valve_id)),
                    (&[1, 0, 1], Val::U32(swapped_h)),
                ],
            ),
        ],
        msgs: vec![],
    });

    // Tick 2730 (GAME_IN_PROGRESS, 91.0s — 4.3s after pre-swap blow, well inside recap window):
    // Dire Axe hits Sniper for 100 and kills Sniper.
    let post_swap_dmg = encode_combat_log_damage_ex(
        cl_axe,
        cl_sniper,
        None,
        100,
        1,
        true,
        true,
        false,
        TEAM_DIRE as u32,
        TEAM_RADIANT as u32,
        91.0,
    );
    let post_swap_death = encode_combat_log_death_ex(
        cl_axe,
        cl_sniper,
        None,
        true,
        true,
        TEAM_DIRE as u32,
        TEAM_RADIANT as u32,
        91.0,
    );
    let post_bulk = encode_combat_log_bulk(&[post_swap_dmg, post_swap_death]);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 2730,
        ops: vec![
            DeltaEnt::Update(1, vec![(&[0, 0], Val::I32(5))]),
            DeltaEnt::Update(
                swapped.idx,
                vec![
                    (&[5], Val::I32(2)),      // dead
                    (&[6], Val::I32(0)),      // 0 hp
                    (&[20], Val::F32(130.0)), // respawn time
                ],
            ),
            DeltaEnt::Update(2, vec![(&[1, 0, 4], Val::I32(30))]),
        ],
        msgs: vec![(DOTA_UM_COMBAT_LOG_BULK_DATA, post_bulk)],
    });

    let (decoded, stats, _) = convert_and_validate_full(demo.build());
    assert_eq!(
        stats.pregame_swaps_discarded, 1,
        "sanity: pregame hero swap must trigger reset_pregame_state"
    );

    let first_events = &decoded.events.first().expect("first post-swap tick").1;
    let has_spurious_jump = first_events
        .iter()
        .any(|e| matches!(e, EventKind::PositionDiscontinuity { .. }));
    let snap = decoded.snapshots.last().expect("final snapshot");
    let recap = snap
        .players
        .iter()
        .find(|p| p.slot == SlotId::of::<0>())
        .and_then(|p| p.kit())
        .and_then(|k| k.recap.as_ref())
        .expect("sanity: post-swap Sniper death must emit Kit::recap");

    assert!(
        !has_spurious_jump && recap.total == 100,
        "reset_pregame_state must clear lifecycle_jumps and recaps on pregame hero swap \
         (has_spurious_jump={has_spurious_jump}, recap_total={}, expected=100; first_events={first_events:?})",
        recap.total
    );
}

// ---------------------------------------------------------------------------
// DC-244: CombatUnits::clear() omits resetting self.latest = 0
// ---------------------------------------------------------------------------

#[test]
fn combat_units_clear_resets_latest_tick_for_post_swap_standing_resolution() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
    demo.initial_game_state = 4; // PRE_GAME
    demo.base_server_tick = 1800; // 60.0s
    // Tick 0: game_start_time = 90.0 -> dotaoss_tick = 1800, so combat_units.latest = 1800.
    demo.game_start_time = 90.0;
    demo.rad_hero.pos = (-2000.0, -2000.0);
    demo.dire_hero.pos = (300.0, 0.0);

    let sniper_cls = demo.register_hero_class(HERO_SNIPER);
    let mut swapped = HeroSpec::new(12, sniper_cls, TEAM_RADIANT, 0);
    swapped.pos = (-2000.0, -2000.0);
    let swapped_fields = swapped.fields();
    let swapped_h = Handle::new(swapped.idx, 1).raw();

    let wolf_unit_name = demo.add_unit_name("npc_dota_lycan_wolf1");
    demo.combat_log_names = vec!["npc_dota_lycan_wolf1", "npc_dota_hero_axe"];
    let cl_wolf = 0u32;
    let cl_axe = 1u32;

    let mut wolf_a = NpcSpec::new(25, CLS_SUMMON, TEAM_RADIANT, (0.0, 0.0));
    wolf_a.unit_name_idx = Some(wolf_unit_name);
    wolf_a.player_id = 0;
    let wolf_a_fields = wolf_a.fields();

    let mut wolf_b = NpcSpec::new(26, CLS_SUMMON, TEAM_RADIANT, (150.0, 0.0));
    wolf_b.unit_name_idx = Some(wolf_unit_name);
    wolf_b.player_id = 0;
    let wolf_b_fields = wolf_b.fields();

    // Tick 1830 (PRE_GAME, 61.0s): horn shifts forward to 130.0s so post-swap dotaoss_tick = 630
    // (< old latest 1800). Hero swap fires reset_pregame_state() -> CombatUnits::clear(), and both
    // wolves spawn at tick 630.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 1830,
        ops: vec![
            DeltaEnt::Update(1, vec![(&[0, 4], Val::F32(130.0))]),
            DeltaEnt::Create(swapped.idx, sniper_cls, swapped_fields),
            DeltaEnt::Update(
                2,
                vec![
                    (&[1, 0, 0], Val::I32(HERO_SNIPER.valve_id)),
                    (&[1, 0, 1], Val::U32(swapped_h)),
                ],
            ),
            DeltaEnt::Create(wolf_a.idx, CLS_SUMMON, wolf_a_fields),
            DeltaEnt::Create(wolf_b.idx, CLS_SUMMON, wolf_b_fields),
        ],
        msgs: vec![],
    });

    // Tick 1860 (PRE_GAME, 62.0s -> dotaoss_tick = 660 < 1800): wolf A is gone, wolf B stands
    // alone and deals 40 attack damage to Dire Axe.
    let wolf_hit = encode_combat_log_damage_ex(
        cl_wolf,
        cl_axe,
        None,
        40,
        1, // physical
        false,
        true,
        false,
        TEAM_RADIANT as u32,
        TEAM_DIRE as u32,
        62.0,
    );
    let wolf_bulk = encode_combat_log_bulk(&[wolf_hit]);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 1860,
        ops: vec![DeltaEnt::Delete(wolf_a.idx)],
        msgs: vec![(DOTA_UM_COMBAT_LOG_BULK_DATA, wolf_bulk)],
    });

    // Tick 3900 (GAME_IN_PROGRESS, 130.0s): horn flushes the post-swap pregame buffer.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3900,
        ops: vec![DeltaEnt::Update(
            1,
            vec![(&[0, 0], Val::I32(5)), (&[0, 4], Val::F32(130.0))],
        )],
        msgs: vec![],
    });

    let dire_idx = demo.dire_hero.idx;
    let (decoded, stats, _) = convert_and_validate_full(demo.build());
    assert_eq!(
        stats.pregame_swaps_discarded, 1,
        "sanity: pregame hero swap must run reset_pregame_state"
    );

    let axe_eid = EntityId::new(dire_idx, 1);
    let wolf_b_eid = EntityId::new(wolf_b.idx, 1);
    let hit_event = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs)
        .find_map(|ev| match *ev {
            EventKind::Damaged {
                source,
                target,
                amount,
                ..
            } if target == axe_eid && amount == 40 => Some(source),
            _ => None,
        })
        .expect("sanity: wolf attack Damaged event must be emitted");

    assert_eq!(
        hit_event,
        Some(wolf_b_eid),
        "CombatUnits::clear must reset latest = 0 so the sole standing post-swap wolf resolves via Clue::Standing"
    );
}

// ---------------------------------------------------------------------------
// DC-245: derive_unit_activity returns base_move_speed = 0 for Spirit Bear and summons
// ---------------------------------------------------------------------------

#[test]
fn spirit_bear_and_summon_activity_rate_scales_with_move_speed() {
    let mut demo = SyntheticDemo::new(HERO_LONE_DRUID, HERO_AXE);
    let bear_name = demo.add_unit_name("npc_dota_lone_druid_bear1");
    let boots_name = demo.add_entity_name("item_boots");

    demo.items.push(ItemSpec::new(40, boots_name, 0));
    let boots_h = Handle::new(40, 1).raw();

    let mut bear = NpcSpec::new(25, CLS_SPIRIT_BEAR, TEAM_RADIANT, (150.0, 0.0));
    bear.unit_name_idx = Some(bear_name);
    bear.player_id = 0;
    bear.level = Some(1);
    bear.items.push((0, boots_h));
    demo.npcs.push(bear);

    let decoded = convert_and_validate(demo.build());
    let snap = decoded.snapshots.last().expect("final snapshot");
    let bear_view = snap
        .units
        .iter()
        .find(|u| u.kind == UnitKind::CreepHero)
        .expect("Spirit Bear");

    let base_ms = dotaoss_core::heroes::lone_druid::SPIRIT_BEAR_UNIT.move_speed;
    assert_eq!(
        bear_view.move_speed,
        Fixed::from_int(370),
        "sanity: Spirit Bear with Boots of Speed must have 370 move speed (325 s2 base + 45 boots)"
    );
    assert!(
        bear_view.action.is_none(),
        "sanity: idle Spirit Bear must use idle/move activity rate"
    );
    let expected_rate = (i64::from(bear_view.move_speed.raw) * 10_000
        / i64::from(Fixed::from_int(base_ms).raw)) as u32;
    assert_eq!(
        bear_view.activity.rate_bp, expected_rate,
        "Spirit Bear activity.rate_bp must scale by move_speed / base_move_speed ({expected_rate} bp), not stay locked at 10000"
    );
}

// ---------------------------------------------------------------------------
// DC-246: Non-hasted hero reaching 550 MS falsely sets ActivityFlags::HASTE
// ---------------------------------------------------------------------------

#[test]
fn non_hasted_hero_at_max_move_speed_does_not_set_activity_haste_flag() {
    // Dawnbreaker's KV move speed modifiers are [("walk", 0), ("run", 350), ("run_fast", 440)]
    // with no "haste" modifier; reaching 550 MS via ordinary speed must yield RUN_FAST, not HASTE.
    let mut demo = SyntheticDemo::new(HERO_DAWNBREAKER, HERO_AXE);
    demo.rad_hero.move_speed = 550;

    let decoded = convert_and_validate(demo.build());
    let snap = decoded.snapshots.last().expect("final snapshot");
    let dawn = snap
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::DAWNBREAKER))
        .expect("Dawnbreaker");

    assert_eq!(
        dawn.move_speed,
        Fixed::from_int(550),
        "sanity: Dawnbreaker must have 550 move speed"
    );
    assert!(
        dawn.effects.is_empty(),
        "sanity: Dawnbreaker must carry no haste effects"
    );
    assert_eq!(
        dawn.activity.modifiers.bits & ActivityFlags::HASTE,
        0,
        "non-hasted Dawnbreaker at 550 MS must not set ActivityFlags::HASTE; bits={:#x}",
        dawn.activity.modifiers.bits
    );
    assert_ne!(
        dawn.activity.modifiers.bits & ActivityFlags::RUN_FAST,
        0,
        "non-hasted Dawnbreaker at 550 MS must set ActivityFlags::RUN_FAST; bits={:#x}",
        dawn.activity.modifiers.bits
    );
}

// ---------------------------------------------------------------------------
// DC-247: Naturally flying units omit ActivityFlags::FLYING when state64 lacks FLYING bit
// ---------------------------------------------------------------------------

#[test]
fn naturally_flying_summons_and_stones_set_activity_flying_flag() {
    let mut demo = SyntheticDemo::new(HERO_VISAGE, HERO_AXE);
    let stone_cls = demo.register_npc_class("CDOTA_Unit_Earth_Spirit_Stone");
    let familiar_cls = demo.register_npc_class("CDOTA_Unit_VisageFamiliar");

    let stone_name = demo.add_unit_name("npc_dota_earth_spirit_stone");
    let familiar_name = demo.add_unit_name("npc_dota_visage_familiar1");

    let mut stone = NpcSpec::new(25, stone_cls, TEAM_RADIANT, (150.0, 0.0));
    stone.unit_name_idx = Some(stone_name);
    stone.player_id = 0;
    stone.state64 = 0;
    demo.npcs.push(stone);

    let mut familiar = NpcSpec::new(26, familiar_cls, TEAM_RADIANT, (250.0, 0.0));
    familiar.unit_name_idx = Some(familiar_name);
    familiar.player_id = 0;
    familiar.state64 = 0;
    demo.npcs.push(familiar);

    let decoded = convert_and_validate(demo.build());
    let snap = decoded.snapshots.last().expect("final snapshot");

    let stone_view = snap
        .units
        .iter()
        .find(|u| u.id == EntityId::new(25, 1))
        .expect("Earth Spirit Stone");
    let familiar_view = snap
        .units
        .iter()
        .find(|u| u.id == EntityId::new(26, 1))
        .expect("Visage Familiar");

    assert_ne!(
        stone_view.statuses.bits & StatusFlags::FLYING_MOVEMENT,
        0,
        "sanity: unit_bodies::settle must recognize Earth Spirit Stone as naturally flying"
    );
    assert_eq!(
        familiar_view.summoned_by,
        Some(Inflictor::Ability(AbilityId::SUMMON_FAMILIARS)),
        "sanity: Visage Familiar must resolve its UnitDef body"
    );

    assert_ne!(
        stone_view.activity.modifiers.bits & ActivityFlags::FLYING,
        0,
        "Earth Spirit Stone (UnitDef::flies == true) must set ActivityFlags::FLYING; bits={:#x}",
        stone_view.activity.modifiers.bits
    );
    assert_ne!(
        familiar_view.activity.modifiers.bits & ActivityFlags::FLYING,
        0,
        "Visage Familiar (UnitDef::flies == true) must set ActivityFlags::FLYING; bits={:#x}",
        familiar_view.activity.modifiers.bits
    );
}

#[test]
fn visage_familiar_in_stone_form_clears_activity_flying_flag() {
    let mut demo = SyntheticDemo::new(HERO_VISAGE, HERO_AXE);
    let familiar_cls = demo.register_npc_class("CDOTA_Unit_VisageFamiliar");
    let familiar_name = demo.add_unit_name("npc_dota_visage_familiar1");
    let stone_form_mod = demo.add_modifier_name("modifier_visage_summon_familiars_stone_form_buff");
    let silent_mod = demo.add_modifier_name("modifier_visage_silent_as_the_grave");

    let mut airborne = NpcSpec::new(25, familiar_cls, TEAM_RADIANT, (150.0, 0.0));
    airborne.unit_name_idx = Some(familiar_name);
    airborne.player_id = 0;
    airborne.state64 = 0;
    demo.npcs.push(airborne);

    let mut grounded = NpcSpec::new(26, familiar_cls, TEAM_RADIANT, (250.0, 0.0));
    grounded.unit_name_idx = Some(familiar_name);
    grounded.player_id = 0;
    grounded.state64 = 0;
    demo.npcs.push(grounded);

    // Stone Form Familiar ALSO carrying Silent as the Grave (`State::FLYING_MOVEMENT`).
    let mut grounded_silent = NpcSpec::new(27, familiar_cls, TEAM_RADIANT, (350.0, 0.0));
    grounded_silent.unit_name_idx = Some(familiar_name);
    grounded_silent.player_id = 0;
    grounded_silent.state64 = 0;
    demo.npcs.push(grounded_silent);

    let grounded_h = Handle::new(26, 1).raw();
    let mut m = ModSpec::new(grounded_h, 0, stone_form_mod);
    m.caster_handle = Some(grounded_h);
    m.duration = 6.0;
    m.creation_time = 99.0;
    demo.modifiers.push(m);

    let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
    let grounded_silent_h = Handle::new(27, 1).raw();
    let mut m_sf = ModSpec::new(grounded_silent_h, 0, stone_form_mod);
    m_sf.caster_handle = Some(grounded_silent_h);
    m_sf.duration = 6.0;
    m_sf.creation_time = 99.0;
    demo.modifiers.push(m_sf);
    let mut m_sag = ModSpec::new(grounded_silent_h, 1, silent_mod);
    m_sag.caster_handle = Some(rad_h);
    m_sag.duration = 35.0;
    m_sag.creation_time = 98.0;
    demo.modifiers.push(m_sag);

    let decoded = convert_and_validate(demo.build());
    let snap = decoded.snapshots.last().expect("final snapshot");
    let airborne_view = snap
        .units
        .iter()
        .find(|u| u.id == EntityId::new(25, 1))
        .expect("airborne Visage Familiar");
    let grounded_view = snap
        .units
        .iter()
        .find(|u| u.id == EntityId::new(26, 1))
        .expect("grounded Visage Familiar");
    let grounded_silent_view = snap
        .units
        .iter()
        .find(|u| u.id == EntityId::new(27, 1))
        .expect("grounded Silent as the Grave Visage Familiar");

    let flying_status = StatusFlags::FLYING_MOVEMENT | StatusFlags::FLYING_VISION;
    assert_ne!(
        airborne_view.activity.modifiers.bits & ActivityFlags::FLYING,
        0,
        "airborne Visage Familiar must keep ActivityFlags::FLYING"
    );
    assert_eq!(
        grounded_view.activity.modifiers.bits & ActivityFlags::FLYING,
        0,
        "Visage Familiar in Stone Form must not set ActivityFlags::FLYING; bits={:#x}",
        grounded_view.activity.modifiers.bits
    );
    assert!(
        grounded_silent_view
            .effects
            .iter()
            .any(|e| e.id == EffectId::SILENT_AS_THE_GRAVE),
        "sanity: grounded Familiar must wear SILENT_AS_THE_GRAVE"
    );
    assert_eq!(
        grounded_silent_view.statuses.bits & flying_status,
        0,
        "Visage Familiar in Stone Form under Silent as the Grave must not set flying statuses; bits={:#x}",
        grounded_silent_view.statuses.bits
    );
    assert_eq!(
        grounded_silent_view.activity.modifiers.bits & ActivityFlags::FLYING,
        0,
        "Visage Familiar in Stone Form under Silent as the Grave must not set ActivityFlags::FLYING; bits={:#x}",
        grounded_silent_view.activity.modifiers.bits
    );
}

#[test]
fn primal_beast_trample_exorcism_and_boots_of_bearing_gate_activity_haste_accurately() {
    // Primal Beast Trample has no active unslowable talent and must not set ActivityFlags::HASTE.
    {
        let mut demo = SyntheticDemo::new(HERO_PRIMAL_BEAST, HERO_AXE);
        let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
        let trample_ab = demo.give_rad_ability(30, "primal_beast_trample", 4);
        let trample_mod = demo.add_modifier_name("modifier_primal_beast_trample");
        let mut m = ModSpec::new(rad_h, 0, trample_mod);
        m.caster_handle = Some(rad_h);
        m.ability_handle = Some(trample_ab);
        m.ability_level = 4;
        m.duration = 5.5;
        m.creation_time = 99.0;
        demo.modifiers.push(m);

        let decoded = convert_and_validate(demo.build());
        let snap = decoded.snapshots.last().expect("final snapshot");
        let pb = snap
            .units
            .iter()
            .find(|u| u.hero == Some(HeroId::PRIMAL_BEAST))
            .expect("Primal Beast");
        assert_eq!(
            pb.activity.modifiers.bits & ActivityFlags::HASTE,
            0,
            "Primal Beast Trample must not set ActivityFlags::HASTE"
        );
    }

    // Death Prophet Exorcism sets ActivityFlags::HASTE only when her unslowable talent is learned.
    let run_exorcism = |with_talent: bool| -> bool {
        let mut demo = SyntheticDemo::new(HERO_DEATH_PROPHET, HERO_AXE);
        let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
        let exo_ab = demo.give_rad_ability(30, "death_prophet_exorcism", 3);
        if with_talent {
            demo.give_rad_ability(31, "special_bonus_unique_death_prophet_4", 1);
        }
        let exo_mod = demo.add_modifier_name("modifier_death_prophet_exorcism");
        let mut m = ModSpec::new(rad_h, 0, exo_mod);
        m.caster_handle = Some(rad_h);
        m.ability_handle = Some(exo_ab);
        m.ability_level = 3;
        m.duration = 35.0;
        m.creation_time = 99.0;
        demo.modifiers.push(m);

        let decoded = convert_and_validate(demo.build());
        let snap = decoded.snapshots.last().expect("final snapshot");
        let dp = snap
            .units
            .iter()
            .find(|u| u.hero == Some(HeroId::DEATH_PROPHET))
            .expect("Death Prophet");
        dp.activity.modifiers.bits & ActivityFlags::HASTE != 0
    };

    assert!(
        !run_exorcism(false),
        "Death Prophet Exorcism without unslowable talent must not set ActivityFlags::HASTE"
    );
    assert!(
        run_exorcism(true),
        "Death Prophet Exorcism with special_bonus_unique_death_prophet_4 must set ActivityFlags::HASTE"
    );

    let run_boots_of_bearing = |creation_time: f32| -> bool {
        let mut demo = SyntheticDemo::new(HERO_DAWNBREAKER, HERO_AXE);
        let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
        let bob_item = demo.give_rad_item(40, 0, "item_boots_of_bearing");
        let bob_mod = demo.add_modifier_name("modifier_item_boots_of_bearing_active");
        let mut m = ModSpec::new(rad_h, 0, bob_mod);
        m.caster_handle = Some(rad_h);
        m.ability_handle = Some(bob_item);
        m.duration = 6.0;
        m.creation_time = creation_time;
        demo.modifiers.push(m);

        let decoded = convert_and_validate(demo.build());
        let snap = decoded.snapshots.last().expect("final snapshot");
        let dawn = snap
            .units
            .iter()
            .find(|u| u.hero == Some(HeroId::DAWNBREAKER))
            .expect("Dawnbreaker");
        dawn.activity.modifiers.bits & ActivityFlags::HASTE != 0
    };

    // Snapshot time is 100.0s: 0.5s elapsed (< 1.5s unslowable window) vs 2.0s elapsed (>= 1.5s).
    assert!(
        run_boots_of_bearing(99.5),
        "Boots of Bearing active within its 1.5s unslowable window must set ActivityFlags::HASTE"
    );
    assert!(
        !run_boots_of_bearing(98.0),
        "Boots of Bearing active after its 1.5s unslowable window must not set ActivityFlags::HASTE"
    );
}
