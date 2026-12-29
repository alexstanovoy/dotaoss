//! converter RED parity tests (string-table snapshots, Roshan roar, aggro, meat hook, aim queue, highlights, pause swaps, neutral slots, lotus backpack, surge alt-cast, tree felling, attack damage).
//!
//! Every test builds a self-contained synthetic Source 2 `.dem` recording, converts it through
//! `dotaoss_dem_convert::convert_reader`, validates full and team-projected views through
//! `ClientSession`, and asserts a specific converter bug against live-server semantics.

use crate::support::{
    CLS_CREEP_LANE, CLS_ITEM, CLS_ROSHAN, CLS_TEMP_TREE, DEM_STRING_TABLES, DOTA_UM_CHAT_EVENT,
    DOTA_UM_COMBAT_LOG_BULK_DATA, DOTA_UM_SPECTATOR_UNIT_ORDERS, DOTA_UM_TE_PROJECTILE, DeltaEnt,
    ExtraTick, HERO_AXE, HERO_DARK_SEER, HERO_DRAGON_KNIGHT, HERO_LINA, HERO_PUDGE, HERO_SVEN,
    ItemSpec, ModSpec, NpcSpec, SyntheticDemo, TEAM_DIRE, TEAM_NEUTRAL, TEAM_RADIANT, Val,
    convert_and_validate, convert_and_validate_full, encode_chat_event, encode_combat_log_ability,
    encode_combat_log_bulk, encode_combat_log_death_ex, encode_combat_log_item,
    encode_order_attack_target, encode_order_cast_no_target, encode_order_cast_position_queued,
    encode_order_cast_toggle_alt, encode_order_move_item, encode_order_move_position,
    encode_order_patrol, encode_order_sell_item, encode_string_tables_snapshot,
    encode_tracking_projectile, s2_pos, try_convert_and_validate_with_opts,
};
use dotadem::Handle;
use dotaoss_dem_convert::{ConvertOptions, DotaHighlightReceipt};
use dotaoss_proto::{
    AbilityId, EffectId, EventKind, Fixed, HeroId, ItemSlot, ObjectiveKind, Order, RecordedOrder,
    SeenBy, Team, UnitKind, Vec2,
};
use dotaoss_replay::meta::MetaRecord;
use sha2::{Digest, Sha256};

// ---------------------------------------------------------------------------
// DC-138: Mid-match DEM_StringTables without ActiveModifiers preserves modifiers
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: convert.rs unconditionally clears conv.modifiers on every DEM_StringTables frame even when ActiveModifiers is absent from the snapshot"]
fn mid_match_string_tables_without_active_modifiers_preserves_live_effects() {
    let mut demo = SyntheticDemo::new(HERO_SVEN, HERO_AXE);
    let wc_ab = demo.give_rad_ability(30, "sven_warcry", 4);
    let wc_mod = demo.add_modifier_name("modifier_sven_warcry");
    let mut wc = ModSpec::new(Handle::new(10, 1).raw(), 0, wc_mod);
    wc.caster_handle = Some(Handle::new(10, 1).raw());
    wc.ability_handle = Some(wc_ab);
    wc.ability_level = 4;
    wc.duration = 20.0;
    demo.modifiers.push(wc);

    // Emit a mid-match DEM_StringTables snapshot that only touches CombatLogNames,
    // leaving ActiveModifiers untouched in Source 2's StringTables.
    let partial_st =
        encode_string_tables_snapshot(&[("CombatLogNames", &[("dota_unknown", None)])]);
    demo.mid_frames.push((0, DEM_STRING_TABLES, partial_st));
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: Vec::new(),
        msgs: Vec::new(),
    });
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3004,
        ops: Vec::new(),
        msgs: Vec::new(),
    });

    let decoded = convert_and_validate(demo.build());
    assert!(
        decoded.snapshots.len() >= 2,
        "sanity: expected at least 2 snapshots"
    );
    let has_warcry = |snap: &dotaoss_proto::WorldView| {
        snap.units
            .iter()
            .find(|u| u.hero == Some(HeroId::SVEN))
            .is_some_and(|u| u.effects.iter().any(|e| e.id == EffectId::WARCRY))
    };
    assert!(
        has_warcry(&decoded.snapshots[0]),
        "sanity: Sven must have WARCRY before the mid-match DEM_StringTables frame"
    );
    assert!(
        has_warcry(decoded.snapshots.last().expect("final snapshot")),
        "mid-match DEM_StringTables updating another table must not wipe live ActiveModifiers"
    );
}

// ---------------------------------------------------------------------------
// DC-139: Roshan Roar sets LairView::alive_known_by for both teams
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: BossRoared from CHAT_MESSAGE_ROSHAN_ROAR never updates roshan_alive_seen, leaving LairView::alive_known_by false for both teams after fogged respawn"]
fn roshan_roar_sets_lair_alive_known_by_for_both_teams() {
    let mut demo = SyntheticDemo::new(HERO_SVEN, HERO_AXE);
    demo.rad_hero.pos = (-4000.0, -4000.0);
    demo.dire_hero.pos = (4000.0, 4000.0);
    demo.combat_log_names = vec!["dota_unknown", "npc_dota_hero_sven", "npc_dota_roshan"];
    let mut rosh = NpcSpec::new(40, CLS_ROSHAN, TEAM_NEUTRAL, (0.0, 0.0));
    rosh.hp = 6000;
    rosh.max_hp = 6000;
    demo.npcs.push(rosh);
    // Keep Roshan fogged to both teams so respawn sight cannot come from unit vision.
    demo.rad_hidden_indices.push(40);
    demo.dire_hidden_indices.push(40);

    // Tick 1: Radiant kills Roshan (BossFell resets roshan_alive_seen to {false, false}).
    let rosh_kill_chat =
        encode_chat_event(dotadem::kinds::chat_events::ROSHAN_KILL, 0, TEAM_RADIANT);
    let rosh_death_cl = encode_combat_log_bulk(&[encode_combat_log_death_ex(
        1,
        2,
        None,
        true,
        false,
        TEAM_RADIANT as u32,
        TEAM_NEUTRAL as u32,
        100.07,
    )]);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(
            40,
            vec![(&[5], Val::I32(2)), (&[6], Val::I32(0))],
        )],
        msgs: vec![
            (DOTA_UM_CHAT_EVENT, rosh_kill_chat),
            (DOTA_UM_COMBAT_LOG_BULK_DATA, rosh_death_cl),
        ],
    });

    // Tick 2: Roshan respawns in fog and roars for Radiant (previous killer).
    let roar_chat = encode_chat_event(dotadem::kinds::chat_events::ROSHAN_ROAR, 0, TEAM_RADIANT);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3010,
        ops: vec![DeltaEnt::Update(
            40,
            vec![(&[5], Val::I32(0)), (&[6], Val::I32(6000))],
        )],
        msgs: vec![(DOTA_UM_CHAT_EVENT, roar_chat)],
    });

    let decoded = convert_and_validate(demo.build());
    let saw_roar = decoded.events.iter().any(|(_, evs)| {
        evs.iter().any(|ev| {
            matches!(
                ev,
                EventKind::BossRoared {
                    objective: ObjectiveKind::Roshan,
                    team: Team::Radiant,
                }
            )
        })
    });
    assert!(saw_roar, "sanity: BossRoared event must be emitted");

    let lair = decoded
        .snapshots
        .last()
        .expect("final snapshot")
        .lairs
        .first()
        .expect("Roshan lair");
    assert_eq!(
        lair.alive_known_by,
        SeenBy {
            radiant: true,
            dire: true,
        },
        "Roshan roar notifies both teams that Roshan is alive, matching dotaoss_world"
    );
}

// ---------------------------------------------------------------------------
// DC-140: Patrol order clears hero AggroView::target
// ---------------------------------------------------------------------------

#[test]
fn patrol_order_clears_hero_aggro_target() {
    let mut demo = SyntheticDemo::new(HERO_SVEN, HERO_AXE);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (400.0, 0.0);

    // Tick 1: Radiant Sven attack-targets Dire Axe -> sets aggro target.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: Vec::new(),
        msgs: vec![(
            DOTA_UM_SPECTATOR_UNIT_ORDERS,
            encode_order_attack_target(5, 10, 11),
        )],
    });
    // Tick 2: Radiant Sven issues Patrol toward (1000, 1000) -> must clear aggro target.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3004,
        ops: Vec::new(),
        msgs: vec![(
            DOTA_UM_SPECTATOR_UNIT_ORDERS,
            encode_order_patrol(5, 10, 1000.0, 1000.0),
        )],
    });

    let decoded = convert_and_validate(demo.build());
    let sven_id = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::SVEN))
        .expect("Sven")
        .id;
    let axe_id = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::AXE))
        .expect("Axe")
        .id;

    let had_aggro_before = decoded.snapshots.iter().any(|snap| {
        snap.aggro
            .iter()
            .any(|a| a.unit == sven_id && a.target == Some(axe_id))
    });
    assert!(
        had_aggro_before,
        "sanity: Attack order must establish hero AggroView toward Axe"
    );
    let saw_patrol = decoded.orders.iter().any(|o| {
        matches!(
            o.order,
            RecordedOrder::Unit {
                order: Order::Patrol { .. },
                ..
            }
        )
    });
    assert!(saw_patrol, "sanity: Patrol order must be emitted");

    let final_snap = decoded.snapshots.last().expect("final snapshot");
    let still_targeting_axe = final_snap
        .aggro
        .iter()
        .any(|a| a.unit == sven_id && a.target == Some(axe_id));
    assert!(
        !still_targeting_axe,
        "issuing Order::Patrol must clear the hero's prior AggroView target"
    );
}

// ---------------------------------------------------------------------------
// DC-141 (refuted by dotaoss_sim `lane_ai.rs:517-532`, `rouse.rs:150-166`, and live Dota):
// Attack-ordering an allied lane creep (`Call::Off`) does NOT break an active 2.3s
// (`ORDER_AGGRO_HOLD_TICKS`) enemy lane creep aggro hold.
// ---------------------------------------------------------------------------

#[test]
fn attack_order_on_ally_creep_preserves_active_enemy_creep_aggro_hold() {
    let mut demo = SyntheticDemo::new(HERO_SVEN, HERO_AXE);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (450.0, 0.0);

    // Enemy lane creep within HERO_AGGRO_RANGE (500) of Radiant Sven.
    let enemy_creep = NpcSpec::new(40, CLS_CREEP_LANE, TEAM_DIRE, (200.0, 0.0));
    // Allied lane creep near Radiant Sven for Call::Off de-aggro.
    let ally_creep = NpcSpec::new(41, CLS_CREEP_LANE, TEAM_RADIANT, (-150.0, 0.0));
    demo.npcs.push(enemy_creep);
    demo.npcs.push(ally_creep);

    // Tick 1: Sven attack-targets Dire Axe -> draws enemy lane creep aggro (held_for = Some),
    // and the enemy lane creep launches an attack at Sven so AggroView reports its fight + held_for.
    let creep_shot = encode_tracking_projectile(
        Handle::new(40, 1).raw(),
        Handle::new(10, 1).raw(),
        900,
        true,
        None,
        1,
        3002,
    );
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: Vec::new(),
        msgs: vec![
            (
                DOTA_UM_SPECTATOR_UNIT_ORDERS,
                encode_order_attack_target(5, 10, 11),
            ),
            (DOTA_UM_TE_PROJECTILE, creep_shot),
        ],
    });
    // Tick 2 (2 ticks later, still inside the 2.3s hold): Sven attack-targets allied lane creep (41).
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3004,
        ops: Vec::new(),
        msgs: vec![(
            DOTA_UM_SPECTATOR_UNIT_ORDERS,
            encode_order_attack_target(5, 10, 41),
        )],
    });

    let decoded = convert_and_validate(demo.build());
    let sven_id = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::SVEN))
        .expect("Sven")
        .id;
    let enemy_creep_id = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.kind == UnitKind::CreepMelee && u.team == Team::Dire)
        .expect("enemy lane creep")
        .id;

    let drawn_before = decoded.snapshots.iter().any(|snap| {
        snap.aggro.iter().any(|a| {
            a.unit == enemy_creep_id
                && a.target == Some(sven_id)
                && a.held_for.is_some_and(|t| t.count() > 0)
        })
    });
    assert!(
        drawn_before,
        "sanity: attacking Dire hero must draw nearby enemy lane creep with positive held_for"
    );

    let final_snap = decoded.snapshots.last().expect("final snapshot");
    let still_held = final_snap.aggro.iter().any(|a| {
        a.unit == enemy_creep_id
            && a.target == Some(sven_id)
            && a.held_for.is_some_and(|t| t.count() > 0)
    });
    assert!(
        still_held,
        "attack-ordering an allied lane creep must NOT break an active 2.3s enemy lane creep AggroView::held_for"
    );
}

// ---------------------------------------------------------------------------
// DC-142: Returning empty Meat Hook steers toward cast origin, not moved Pudge
// ---------------------------------------------------------------------------

#[test]
fn returning_empty_meat_hook_steers_toward_cast_origin_not_moved_pudge() {
    let mut demo = SyntheticDemo::new(HERO_PUDGE, HERO_AXE);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (-3000.0, -3000.0);
    demo.give_rad_ability(30, "pudge_meat_hook", 4);
    demo.combat_log_names = vec!["dota_unknown", "npc_dota_hero_pudge", "pudge_meat_hook"];

    // Tick 1 (server 3002): Pudge casts Meat Hook from (0, 0) east toward (1300, 0).
    let hook_order = encode_order_cast_position_queued(5, 10, 30, 1300.0, 0.0, false);
    let hook_cl = encode_combat_log_bulk(&[encode_combat_log_ability(
        1,
        2,
        TEAM_RADIANT as u32,
        4,
        100.07,
    )]);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: Vec::new(),
        msgs: vec![
            (DOTA_UM_SPECTATOR_UNIT_ORDERS, hook_order),
            (DOTA_UM_COMBAT_LOG_BULK_DATA, hook_cl),
        ],
    });

    // Tick 2 (server 3018, +16 ticks): hook advances partway east.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3018,
        ops: Vec::new(),
        msgs: Vec::new(),
    });

    // Tick 3 (server 3032, +14 ticks): hook reaches max range (origin_x + 1300, origin_y) and reverses.
    // Pudge blinks north to Source 2 (0, 1200) right as the empty hook begins returning.
    let (cx, cy, vx, vy) = s2_pos(0.0, 1200.0);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3032,
        ops: vec![DeltaEnt::Update(
            10,
            vec![
                (&[0, 0], Val::U32(cx)),
                (&[0, 1], Val::U32(cy)),
                (&[0, 2], Val::F32(vx)),
                (&[0, 3], Val::F32(vy)),
            ],
        )],
        msgs: Vec::new(),
    });

    // Tick 4 (server 3040, +8 ticks into return): empty hook must still lie on origin_y (9216).
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3040,
        ops: Vec::new(),
        msgs: Vec::new(),
    });

    let decoded = convert_and_validate(demo.build());
    let origin = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::PUDGE))
        .expect("Pudge")
        .pos;
    let snap = decoded
        .snapshots
        .iter()
        .rev()
        .find(|s| {
            s.tethers
                .iter()
                .any(|t| t.viewer == Team::Radiant && t.head.is_some_and(|h| h.returning))
        })
        .unwrap_or_else(|| {
            panic!(
                "sanity: expected a returning Meat Hook tether snapshot; snapshots={:?}",
                decoded
                    .snapshots
                    .iter()
                    .map(|s| (s.tick, s.tethers.clone()))
                    .collect::<Vec<_>>()
            )
        });
    let tether = snap
        .tethers
        .iter()
        .find(|t| t.viewer == Team::Radiant && t.head.is_some_and(|h| h.returning))
        .expect("returning Radiant tether");
    let head = tether
        .spans
        .first()
        .expect("sanity: visible Meat Hook tether must have a span")
        .end;
    assert!(
        head.x.raw < (origin.x + Fixed::from_int(1250)).raw,
        "sanity: Meat Hook must have moved back from max range (origin={origin:?}, head={head:?}, snap_tick={:?})",
        snap.tick
    );
    assert!(
        (head.y - origin.y).raw.abs() <= Fixed::from_int(5).raw,
        "returning empty Meat Hook must travel back to cast origin {origin:?} along y={}, got head={head:?}",
        origin.y
    );
}

// ---------------------------------------------------------------------------
// DC-143: Shift-queued CAST_POSITION does not overwrite live cast aim point
// ---------------------------------------------------------------------------

#[test]
fn shift_queued_cast_position_does_not_overwrite_live_ability_cast_point() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (1000.0, 0.0);
    demo.give_rad_ability(30, "lina_light_strike_array", 4);
    demo.combat_log_names = vec![
        "dota_unknown",
        "npc_dota_hero_lina",
        "lina_light_strike_array",
    ];

    // Tick 1: Immediate cast at (300, 0), followed by a shift-queued cast at (900, 900).
    let immediate = encode_order_cast_position_queued(5, 10, 30, 300.0, 0.0, false);
    let queued = encode_order_cast_position_queued(5, 10, 30, 900.0, 900.0, true);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: Vec::new(),
        msgs: vec![
            (DOTA_UM_SPECTATOR_UNIT_ORDERS, immediate),
            (DOTA_UM_SPECTATOR_UNIT_ORDERS, queued),
        ],
    });

    // Tick 2: First cast completes via combat log.
    let cast_cl = encode_combat_log_bulk(&[encode_combat_log_ability(
        1,
        2,
        TEAM_RADIANT as u32,
        4,
        100.13,
    )]);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3004,
        ops: Vec::new(),
        msgs: vec![(DOTA_UM_COMBAT_LOG_BULK_DATA, cast_cl)],
    });

    let decoded = convert_and_validate(demo.build());
    let point = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .find_map(|ev| match *ev {
            EventKind::AbilityCast {
                ability: AbilityId::LIGHT_STRIKE_ARRAY,
                point,
                ..
            } => Some(point),
            _ => None,
        })
        .expect("sanity: Light Strike Array AbilityCast must be emitted")
        .expect("sanity: AbilityCast must carry a resolved point");

    let lina_origin = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::LINA))
        .expect("Lina")
        .pos;
    let expected = Vec2 {
        x: lina_origin.x + Fixed::from_int(300),
        y: lina_origin.y,
    };
    assert_eq!(
        point, expected,
        "shift-queued CAST_POSITION must not overwrite the live cast's aim point {expected:?}"
    );
}

#[test]
fn shift_queued_second_cast_after_first_cast_uses_second_cast_point() {
    let run = |queue_before_first_cast: bool| -> Vec<Vec2> {
        let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
        demo.rad_hero.pos = (0.0, 0.0);
        demo.dire_hero.pos = (1000.0, 0.0);
        demo.give_rad_ability(30, "lina_light_strike_array", 4);
        demo.combat_log_names = vec![
            "dota_unknown",
            "npc_dota_hero_lina",
            "lina_light_strike_array",
        ];

        let order1 = encode_order_cast_position_queued(5, 10, 30, 300.0, 0.0, false);
        let order2 = encode_order_cast_position_queued(5, 10, 30, 900.0, 900.0, true);
        let cast1 = encode_combat_log_bulk(&[encode_combat_log_ability(
            1,
            2,
            TEAM_RADIANT as u32,
            4,
            100.13,
        )]);
        let cast2 = encode_combat_log_bulk(&[encode_combat_log_ability(
            1,
            2,
            TEAM_RADIANT as u32,
            4,
            100.27,
        )]);

        if queue_before_first_cast {
            demo.extra_ticks.push(ExtraTick {
                server_tick: 3002,
                ops: Vec::new(),
                msgs: vec![
                    (DOTA_UM_SPECTATOR_UNIT_ORDERS, order1),
                    (DOTA_UM_SPECTATOR_UNIT_ORDERS, order2),
                ],
            });
            demo.extra_ticks.push(ExtraTick {
                server_tick: 3004,
                ops: Vec::new(),
                msgs: vec![(DOTA_UM_COMBAT_LOG_BULK_DATA, cast1)],
            });
            demo.extra_ticks.push(ExtraTick {
                server_tick: 3008,
                ops: Vec::new(),
                msgs: vec![(DOTA_UM_COMBAT_LOG_BULK_DATA, cast2)],
            });
        } else {
            demo.extra_ticks.push(ExtraTick {
                server_tick: 3002,
                ops: Vec::new(),
                msgs: vec![(DOTA_UM_SPECTATOR_UNIT_ORDERS, order1)],
            });
            demo.extra_ticks.push(ExtraTick {
                server_tick: 3004,
                ops: Vec::new(),
                msgs: vec![(DOTA_UM_COMBAT_LOG_BULK_DATA, cast1)],
            });
            demo.extra_ticks.push(ExtraTick {
                server_tick: 3006,
                ops: Vec::new(),
                msgs: vec![(DOTA_UM_SPECTATOR_UNIT_ORDERS, order2)],
            });
            demo.extra_ticks.push(ExtraTick {
                server_tick: 3008,
                ops: Vec::new(),
                msgs: vec![(DOTA_UM_COMBAT_LOG_BULK_DATA, cast2)],
            });
        }

        let decoded = convert_and_validate(demo.build());
        let origin = decoded.snapshots[0]
            .units
            .iter()
            .find(|u| u.hero == Some(HeroId::LINA))
            .expect("Lina")
            .pos;
        let pts: Vec<Vec2> = decoded
            .events
            .iter()
            .flat_map(|(_, evs)| evs.iter())
            .filter_map(|ev| match *ev {
                EventKind::AbilityCast {
                    ability: AbilityId::LIGHT_STRIKE_ARRAY,
                    point: Some(pt),
                    ..
                } => Some(Vec2 {
                    x: pt.x - origin.x,
                    y: pt.y - origin.y,
                }),
                _ => None,
            })
            .collect();
        pts
    };

    let expected = vec![Vec2::from_ints(300, 0), Vec2::from_ints(900, 900)];
    assert_eq!(
        run(false),
        expected,
        "shift-queued second cast after first cast finished must use (900, 900)"
    );
    assert_eq!(
        run(true),
        expected,
        "shift-queued second cast queued during first cast windup must report (300, 0) then (900, 900)"
    );

    // Abandoned cast cleared by an unqueued move order (both unqueued-first and queued-first).
    for initial_queued in [false, true] {
        let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
        demo.rad_hero.pos = (0.0, 0.0);
        demo.dire_hero.pos = (1000.0, 0.0);
        demo.give_rad_ability(30, "lina_light_strike_array", 4);
        demo.combat_log_names = vec![
            "dota_unknown",
            "npc_dota_hero_lina",
            "lina_light_strike_array",
        ];
        let cast_a = encode_order_cast_position_queued(5, 10, 30, 300.0, 0.0, initial_queued);
        let walk_away = encode_order_move_position(5, &[10], -300.0, 0.0);
        let cast_b = encode_order_cast_position_queued(5, 10, 30, 900.0, 900.0, true);
        let cast_cl = encode_combat_log_bulk(&[encode_combat_log_ability(
            1,
            2,
            TEAM_RADIANT as u32,
            4,
            100.27,
        )]);
        demo.extra_ticks.extend([
            ExtraTick {
                server_tick: 3002,
                ops: Vec::new(),
                msgs: vec![(DOTA_UM_SPECTATOR_UNIT_ORDERS, cast_a)],
            },
            ExtraTick {
                server_tick: 3004,
                ops: Vec::new(),
                msgs: vec![(DOTA_UM_SPECTATOR_UNIT_ORDERS, walk_away)],
            },
            ExtraTick {
                server_tick: 3006,
                ops: Vec::new(),
                msgs: vec![(DOTA_UM_SPECTATOR_UNIT_ORDERS, cast_b)],
            },
            ExtraTick {
                server_tick: 3008,
                ops: Vec::new(),
                msgs: vec![(DOTA_UM_COMBAT_LOG_BULK_DATA, cast_cl)],
            },
        ]);
        let decoded = convert_and_validate(demo.build());
        let origin = decoded.snapshots[0]
            .units
            .iter()
            .find(|u| u.hero == Some(HeroId::LINA))
            .expect("Lina")
            .pos;
        let pts: Vec<Vec2> = decoded
            .events
            .iter()
            .flat_map(|(_, evs)| evs.iter())
            .filter_map(|ev| match *ev {
                EventKind::AbilityCast {
                    ability: AbilityId::LIGHT_STRIKE_ARRAY,
                    point: Some(pt),
                    ..
                } => Some(Vec2 {
                    x: pt.x - origin.x,
                    y: pt.y - origin.y,
                }),
                _ => None,
            })
            .collect();
        assert_eq!(
            pts,
            vec![Vec2::from_ints(900, 900)],
            "unqueued move order must drop abandoned cast A (initial_queued={initial_queued}) so later shift-queued B reports (900, 900)"
        );
    }

    // One order producing two cast lines (e.g. Ball Lightning / Bulwark) reuses last-used aim.
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (1000.0, 0.0);
    demo.give_rad_ability(30, "lina_light_strike_array", 4);
    demo.combat_log_names = vec![
        "dota_unknown",
        "npc_dota_hero_lina",
        "lina_light_strike_array",
    ];
    let order_a = encode_order_cast_position_queued(5, 10, 30, 300.0, 0.0, false);
    let cast1 = encode_combat_log_bulk(&[encode_combat_log_ability(
        1,
        2,
        TEAM_RADIANT as u32,
        4,
        100.13,
    )]);
    let cast2 = encode_combat_log_bulk(&[encode_combat_log_ability(
        1,
        2,
        TEAM_RADIANT as u32,
        4,
        100.20,
    )]);
    demo.extra_ticks.extend([
        ExtraTick {
            server_tick: 3002,
            ops: Vec::new(),
            msgs: vec![(DOTA_UM_SPECTATOR_UNIT_ORDERS, order_a)],
        },
        ExtraTick {
            server_tick: 3004,
            ops: Vec::new(),
            msgs: vec![(DOTA_UM_COMBAT_LOG_BULK_DATA, cast1)],
        },
        ExtraTick {
            server_tick: 3006,
            ops: Vec::new(),
            msgs: vec![(DOTA_UM_COMBAT_LOG_BULK_DATA, cast2)],
        },
    ]);
    let decoded = convert_and_validate(demo.build());
    let origin = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::LINA))
        .expect("Lina")
        .pos;
    let pts: Vec<Vec2> = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .filter_map(|ev| match *ev {
            EventKind::AbilityCast {
                ability: AbilityId::LIGHT_STRIKE_ARRAY,
                point: Some(pt),
                ..
            } => Some(Vec2 {
                x: pt.x - origin.x,
                y: pt.y - origin.y,
            }),
            _ => None,
        })
        .collect();
    assert_eq!(
        pts,
        vec![Vec2::from_ints(300, 0), Vec2::from_ints(300, 0)],
        "one order producing two cast lines must reuse last-used aim while fresh"
    );

    // Unqueued Move issued 6 ticks before a completing cast line preserves aim A.
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (1000.0, 0.0);
    demo.give_rad_ability(30, "lina_light_strike_array", 4);
    demo.combat_log_names = vec![
        "dota_unknown",
        "npc_dota_hero_lina",
        "lina_light_strike_array",
    ];
    let order_a = encode_order_cast_position_queued(5, 10, 30, 300.0, 0.0, false);
    let move_mid = encode_order_move_position(5, &[10], -300.0, 0.0);
    let cast_a = encode_combat_log_bulk(&[encode_combat_log_ability(
        1,
        2,
        TEAM_RADIANT as u32,
        4,
        100.33,
    )]);
    demo.extra_ticks.extend([
        ExtraTick {
            server_tick: 3002,
            ops: Vec::new(),
            msgs: vec![(DOTA_UM_SPECTATOR_UNIT_ORDERS, order_a)],
        },
        ExtraTick {
            server_tick: 3004,
            ops: Vec::new(),
            msgs: vec![(DOTA_UM_SPECTATOR_UNIT_ORDERS, move_mid)],
        },
        ExtraTick {
            server_tick: 3010,
            ops: Vec::new(),
            msgs: vec![(DOTA_UM_COMBAT_LOG_BULK_DATA, cast_a)],
        },
    ]);
    let decoded = convert_and_validate(demo.build());
    let origin = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::LINA))
        .expect("Lina")
        .pos;
    let pts: Vec<Vec2> = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .filter_map(|ev| match *ev {
            EventKind::AbilityCast {
                ability: AbilityId::LIGHT_STRIKE_ARRAY,
                point: Some(pt),
                ..
            } => Some(Vec2 {
                x: pt.x - origin.x,
                y: pt.y - origin.y,
            }),
            _ => None,
        })
        .collect();
    assert_eq!(
        pts,
        vec![Vec2::from_ints(300, 0)],
        "unqueued Move 6 ticks before completing cast line must preserve aim A"
    );

    // Cast A -> cast goes off -> Cast B -> unqueued Move 6 ticks before cast line -> reports A, B.
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (1000.0, 0.0);
    demo.give_rad_ability(30, "lina_light_strike_array", 4);
    demo.combat_log_names = vec![
        "dota_unknown",
        "npc_dota_hero_lina",
        "lina_light_strike_array",
    ];
    let order_a = encode_order_cast_position_queued(5, 10, 30, 300.0, 0.0, false);
    let cast1 = encode_combat_log_bulk(&[encode_combat_log_ability(
        1,
        2,
        TEAM_RADIANT as u32,
        4,
        100.13,
    )]);
    let order_b = encode_order_cast_position_queued(5, 10, 30, 900.0, 900.0, false);
    let move_mid = encode_order_move_position(5, &[10], -300.0, 0.0);
    let cast2 = encode_combat_log_bulk(&[encode_combat_log_ability(
        1,
        2,
        TEAM_RADIANT as u32,
        4,
        100.47,
    )]);
    demo.extra_ticks.extend([
        ExtraTick {
            server_tick: 3002,
            ops: Vec::new(),
            msgs: vec![(DOTA_UM_SPECTATOR_UNIT_ORDERS, order_a)],
        },
        ExtraTick {
            server_tick: 3004,
            ops: Vec::new(),
            msgs: vec![(DOTA_UM_COMBAT_LOG_BULK_DATA, cast1)],
        },
        ExtraTick {
            server_tick: 3006,
            ops: Vec::new(),
            msgs: vec![(DOTA_UM_SPECTATOR_UNIT_ORDERS, order_b)],
        },
        ExtraTick {
            server_tick: 3008,
            ops: Vec::new(),
            msgs: vec![(DOTA_UM_SPECTATOR_UNIT_ORDERS, move_mid)],
        },
        ExtraTick {
            server_tick: 3014,
            ops: Vec::new(),
            msgs: vec![(DOTA_UM_COMBAT_LOG_BULK_DATA, cast2)],
        },
    ]);
    let decoded = convert_and_validate(demo.build());
    let origin = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::LINA))
        .expect("Lina")
        .pos;
    let pts: Vec<Vec2> = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .filter_map(|ev| match *ev {
            EventKind::AbilityCast {
                ability: AbilityId::LIGHT_STRIKE_ARRAY,
                point: Some(pt),
                ..
            } => Some(Vec2 {
                x: pt.x - origin.x,
                y: pt.y - origin.y,
            }),
            _ => None,
        })
        .collect();
    assert_eq!(
        pts,
        vec![Vec2::from_ints(300, 0), Vec2::from_ints(900, 900)],
        "unqueued Move 6 ticks before second cast line must report superseded aim B, not prior last_used aim A"
    );
}

// ---------------------------------------------------------------------------
// DC-144: Trailing DotaHighlightReceipt demo_tick after last snapshot is preserved
// ---------------------------------------------------------------------------

#[test]
fn trailing_dota_highlight_after_last_snapshot_is_not_dropped() {
    let mut demo = SyntheticDemo::new(HERO_SVEN, HERO_AXE);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: Vec::new(),
        msgs: Vec::new(),
    });
    let dem_bytes = demo.build();
    let digest: String = Sha256::digest(&dem_bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();

    // SyntheticDemo emits demo_tick 1, 3, 5, and DEM_Stop at 7.
    // Tick 3 is an exact emitted snapshot; tick 6 sits between the final snapshot (5) and DEM_Stop (7).
    let receipt_path = std::env::temp_dir().join(format!(
        "dotaoss-highlight-receipt-{}.json",
        std::process::id()
    ));
    let json = format!(r#"{{"schema":1,"source_sha256":"{digest}","demo_ticks":[3,6]}}"#);
    std::fs::write(&receipt_path, json).expect("write temp receipt");
    let receipt = DotaHighlightReceipt::open(&receipt_path).expect("open receipt");
    std::fs::remove_file(&receipt_path).expect("remove temp receipt");

    let opts = ConvertOptions {
        trailer: true,
        dota_highlights: Some(receipt),
        ..ConvertOptions::default()
    };
    let (_, _, meta) = try_convert_and_validate_with_opts(dem_bytes, opts)
        .expect("conversion with highlight receipt must succeed");

    let recorded_demo_ticks: Vec<u32> = meta
        .iter()
        .filter_map(|rec| match *rec {
            MetaRecord::DotaHighlight { demo_tick, .. } => Some(demo_tick),
            _ => None,
        })
        .collect();

    assert!(
        recorded_demo_ticks.contains(&3),
        "sanity: in-bounds highlight at demo_tick 3 must be recorded, got {recorded_demo_ticks:?}"
    );
    assert!(
        recorded_demo_ticks.contains(&6),
        "trailing highlight at demo_tick 6 after the final emitted snapshot must map to the last snapshot instead of being dropped, got {recorded_demo_ticks:?}"
    );
}

// ---------------------------------------------------------------------------
// DC-145: Paused item swap followed by paused sell resolves post-swap slot
// ---------------------------------------------------------------------------

#[test]
fn paused_item_swap_then_sell_uses_post_swap_slot() {
    let mut demo = SyntheticDemo::new(HERO_SVEN, HERO_AXE);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.shops.push((50, (0.0, 0.0)));
    let branch_h = demo.give_rad_item(30, 0, "item_branches");
    let tango_h = demo.give_rad_item(31, 1, "item_tango");

    // Tick 1: Pause the game.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(
            1,
            vec![(&[0, 1], Val::Bool(true)), (&[0, 3], Val::I32(3002))],
        )],
        msgs: Vec::new(),
    });
    // Tick 2 (paused): Swap slot 0 (branches, ent 30) into slot 1 (tango, ent 31).
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3004,
        ops: vec![DeltaEnt::Update(
            10,
            vec![
                (&[29, 0], Val::U32(tango_h)),
                (&[29, 1], Val::U32(branch_h)),
            ],
        )],
        msgs: vec![(
            DOTA_UM_SPECTATOR_UNIT_ORDERS,
            encode_order_move_item(5, 10, 30, 1),
        )],
    });
    // Tick 3 (still paused): Sell item_branches (ent 30), now residing in slot 1.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3006,
        ops: Vec::new(),
        msgs: vec![(
            DOTA_UM_SPECTATOR_UNIT_ORDERS,
            encode_order_sell_item(5, &[10], 30),
        )],
    });
    // Tick 4: Unpause so buffered pause-legal orders flush.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3008,
        ops: vec![DeltaEnt::Update(
            1,
            vec![(&[0, 1], Val::Bool(false)), (&[0, 2], Val::I32(6))],
        )],
        msgs: Vec::new(),
    });

    let (decoded, stats, _) = convert_and_validate_full(demo.build());
    let saw_swap = decoded.orders.iter().any(|o| {
        matches!(
            o.order,
            RecordedOrder::Unit {
                order: Order::Swap { from, to },
                ..
            } if from == ItemSlot::of::<0>() && to == ItemSlot::of::<1>()
        )
    });
    assert!(
        saw_swap,
        "sanity: paused Swap(0 -> 1) must be emitted, got orders={:?}, snap_ticks={:?}, orders_emitted={}, stats={:?}",
        decoded.orders,
        decoded.snapshots.iter().map(|s| s.tick).collect::<Vec<_>>(),
        stats.orders_emitted,
        stats.orders
    );
    let sell_slot = decoded
        .orders
        .iter()
        .find_map(|o| match o.order {
            RecordedOrder::Unit {
                order: Order::Sell { slot },
                ..
            } => Some(slot),
            _ => None,
        })
        .expect("sanity: paused Sell order must be emitted");

    assert_eq!(
        sell_slot,
        ItemSlot::of::<1>(),
        "selling item_branches after a paused swap from slot 0 to slot 1 must emit Order::Sell {{ slot: 1 }}, not stale slot 0"
    );
}

#[test]
fn paused_move_then_buy_and_sell_does_not_double_apply_swap() {
    let mut demo = SyntheticDemo::new(HERO_SVEN, HERO_AXE);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.shops.push((50, (0.0, 0.0)));
    let branch_h = demo.give_rad_item(30, 0, "item_branches");
    let tango_name = demo.add_entity_name("item_tango");
    let tango_h = Handle::new(31, 1).raw();

    // Tick 1: Pause the game.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(
            1,
            vec![(&[0, 1], Val::Bool(true)), (&[0, 3], Val::I32(3002))],
        )],
        msgs: Vec::new(),
    });
    // Tick 2 (paused): Move item_branches (ent 30) from slot 0 into empty slot 1.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3004,
        ops: vec![DeltaEnt::Update(
            10,
            vec![
                (&[29, 0], Val::U32(0x00FF_FFFF)),
                (&[29, 1], Val::U32(branch_h)),
            ],
        )],
        msgs: vec![(
            DOTA_UM_SPECTATOR_UNIT_ORDERS,
            encode_order_move_item(5, 10, 30, 1),
        )],
    });
    // Tick 3 (paused): Purchase item_tango (ent 31), which lands in now-empty live slot 0.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3006,
        ops: vec![
            DeltaEnt::Create(31, CLS_ITEM, ItemSpec::new(31, tango_name, 0).fields()),
            DeltaEnt::Update(10, vec![(&[29, 0], Val::U32(tango_h))]),
        ],
        msgs: Vec::new(),
    });
    // Tick 4 (still paused): Sell item_tango (ent 31) from live slot 0.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3008,
        ops: Vec::new(),
        msgs: vec![(
            DOTA_UM_SPECTATOR_UNIT_ORDERS,
            encode_order_sell_item(5, &[10], 31),
        )],
    });
    // Tick 5: Unpause so buffered pause-legal orders flush.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3010,
        ops: vec![DeltaEnt::Update(
            1,
            vec![(&[0, 1], Val::Bool(false)), (&[0, 2], Val::I32(8))],
        )],
        msgs: Vec::new(),
    });

    let (decoded, _, _) = convert_and_validate_full(demo.build());
    let saw_swap = decoded.orders.iter().any(|o| {
        matches!(
            o.order,
            RecordedOrder::Unit {
                order: Order::Swap { from, to },
                ..
            } if from == ItemSlot::of::<0>() && to == ItemSlot::of::<1>()
        )
    });
    assert!(
        saw_swap,
        "sanity: paused Swap(0 -> 1) must be emitted, got orders={:?}",
        decoded.orders
    );
    let sell_slot = decoded
        .orders
        .iter()
        .find_map(|o| match o.order {
            RecordedOrder::Unit {
                order: Order::Sell { slot },
                ..
            } => Some(slot),
            _ => None,
        })
        .expect("sanity: paused Sell order for newly bought tango must be emitted");
    assert_eq!(
        sell_slot,
        ItemSlot::of::<0>(),
        "selling an item bought during pause into slot 0 must not double-apply the prior 0->1 swap"
    );
}

// ---------------------------------------------------------------------------
// DC-146: Same-tick active neutral artifact use resolves ItemSlot::NEUTRAL
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: item_slot_of_entity same-tick fallback caps hero m_hItems scan at 16 slots, dropping same-tick active neutral artifact uses in slot 16 (ItemSlot::NEUTRAL)"]
fn same_tick_active_neutral_artifact_use_resolves_neutral_slot() {
    let mut demo = SyntheticDemo::new(HERO_SVEN, HERO_AXE);
    let cup_name = demo.add_entity_name("item_kobold_cup");
    let cup_spec = ItemSpec::new(35, cup_name, 0);
    let cup_h = Handle::new(35, 1).raw();

    // Tick 1: Kobold Cup is created in slot 16 (ItemSlot::NEUTRAL) and activated on the same tick.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![
            DeltaEnt::Create(35, CLS_ITEM, cup_spec.fields()),
            DeltaEnt::Update(10, vec![(&[29, 16], Val::U32(cup_h))]),
        ],
        msgs: vec![(
            DOTA_UM_SPECTATOR_UNIT_ORDERS,
            encode_order_cast_no_target(5, 10, 35),
        )],
    });

    let decoded = convert_and_validate(demo.build());
    let has_neutral_in_snap = decoded
        .snapshots
        .last()
        .expect("final snapshot")
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::SVEN))
        .is_some_and(|u| u.neutral.is_some());
    assert!(
        has_neutral_in_snap,
        "sanity: Sven must carry the neutral artifact in slot 16 on the tick snapshot"
    );

    let used_neutral = decoded.orders.iter().any(|o| {
        matches!(
            o.order,
            RecordedOrder::Unit {
                order: Order::Use {
                    slot: ItemSlot::NEUTRAL,
                    ..
                },
                ..
            }
        )
    });
    assert!(
        used_neutral,
        "using a neutral artifact placed in slot 16 on the same tick must emit Order::Use {{ slot: ItemSlot::NEUTRAL }}, got {:?}",
        decoded.orders
    );
}

// ---------------------------------------------------------------------------
// DC-147: Planted CDOTA_TempTree disappearance emits EventKind::TreeFelled
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: prune_planted_tree_ids removes deleted CDOTA_TempTree handles without emitting EventKind::TreeFelled, diverging from dotaoss_world"]
fn planted_temp_tree_disappearance_emits_tree_felled() {
    let mut demo = SyntheticDemo::new(HERO_SVEN, HERO_AXE);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (400.0, 0.0);

    let (cx, cy, vx, vy) = s2_pos(150.0, 0.0);
    let tree_fields = vec![
        (&[0][..], Val::Bool(true)),
        (&[0, 0][..], Val::U32(cx)),
        (&[0, 1][..], Val::U32(cy)),
        (&[0, 2][..], Val::F32(vx)),
        (&[0, 3][..], Val::F32(vy)),
    ];

    // Tick 1: Plant an Ironwood / Sprout CDOTA_TempTree at Source 2 (150, 0).
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Create(60, CLS_TEMP_TREE, tree_fields)],
        msgs: Vec::new(),
    });
    // Tick 2: The planted tree is cut / expires and Source 2 deletes entity 60.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3004,
        ops: vec![DeltaEnt::Delete(60)],
        msgs: Vec::new(),
    });

    let decoded = convert_and_validate(demo.build());
    let planted_pos = decoded
        .snapshots
        .iter()
        .find_map(|s| s.planted_trees.first().copied())
        .expect("sanity: CDOTA_TempTree must be projected in WorldView::planted_trees");
    assert!(
        decoded
            .snapshots
            .last()
            .expect("final snapshot")
            .planted_trees
            .is_empty(),
        "sanity: deleted CDOTA_TempTree must be absent from final snapshot"
    );

    let saw_felled = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .any(|ev| matches!(ev, EventKind::TreeFelled { at, .. } if *at == planted_pos.pos));
    assert!(
        saw_felled,
        "disappearing CDOTA_TempTree at {planted_pos:?} must emit EventKind::TreeFelled"
    );
}

// ---------------------------------------------------------------------------
// DC-148: Dark Seer Surge alt-cast toggle without Aghanim's Shard is ignored
// ---------------------------------------------------------------------------

#[test]
fn dark_seer_surge_alt_cast_toggle_without_shard_is_ignored() {
    let mut demo = SyntheticDemo::new(HERO_DARK_SEER, HERO_AXE);
    demo.give_rad_ability(30, "dark_seer_surge", 4);

    // Dark Seer has NO Aghanim's Shard modifier; right-clicking / alt-casting Surge is illegal in dotaoss_world.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: Vec::new(),
        msgs: vec![(
            DOTA_UM_SPECTATOR_UNIT_ORDERS,
            encode_order_cast_toggle_alt(5, 10, 30),
        )],
    });

    let decoded = convert_and_validate(demo.build());
    let has_surge = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::DARK_SEER))
        .is_some_and(|u| u.abilities.iter().any(|a| a.id == AbilityId::SURGE));
    assert!(has_surge, "sanity: Dark Seer must carry Surge ability");

    let emitted_toggle = decoded.orders.iter().any(|o| {
        matches!(
            o.order,
            RecordedOrder::Unit {
                order: Order::ToggleAuto { .. },
                ..
            }
        )
    });
    assert!(
        !emitted_toggle,
        "CAST_TOGGLE_ALT on Dark Seer Surge without Aghanim's Shard must not emit Order::ToggleAuto, got {:?}",
        decoded.orders
    );
}

// ---------------------------------------------------------------------------
// DC-149: Non-tree-cutting item use does not claim TreeFelled attribution
// ---------------------------------------------------------------------------

#[test]
fn non_tree_cutting_item_use_does_not_claim_tree_felled_attribution() {
    // All 2405 world trees standing initially (TRM bits 0..2405).
    let mut full_forest = [0u64; 40];
    for word in &mut full_forest[..37] {
        *word = !0u64;
    }
    full_forest[37] = (1u64 << (2405 - 37 * 64)) - 1;

    // Step 1: Learn tree 0's exact map coordinates by felling bit 0 with no item use.
    let tree0_pos = {
        let mut probe = SyntheticDemo::new(HERO_SVEN, HERO_AXE);
        probe.world_trees = Some(full_forest);
        probe.extra_ticks.push(ExtraTick {
            server_tick: 3002,
            ops: vec![DeltaEnt::Update(3, vec![(&[3, 0], Val::U64(!1u64))])],
            msgs: Vec::new(),
        });
        let probe_dec = convert_and_validate(probe.build());
        probe_dec
            .events
            .iter()
            .flat_map(|(_, evs)| evs.iter())
            .find_map(|ev| match *ev {
                EventKind::TreeFelled { at, .. } => Some(at),
                _ => None,
            })
            .expect("sanity: clearing m_bWorldTreeState bit 0 must emit TreeFelled")
    };

    // Step 2: Same tree falls on tick 3002 while Sven blinks to that exact spot with Blink Dagger.
    // Convert DotaOSS world coordinates back to Source 2 centered coordinates (offset -9216).
    let mut demo = SyntheticDemo::new(HERO_SVEN, HERO_AXE);
    demo.world_trees = Some(full_forest);
    let tx = (tree0_pos.x.raw as f32) / (Fixed::ONE.raw as f32) - 9216.0;
    let ty = (tree0_pos.y.raw as f32) / (Fixed::ONE.raw as f32) - 9216.0;
    demo.rad_hero.pos = (tx - 200.0, ty);
    demo.give_rad_item(30, 0, "item_blink");
    demo.combat_log_names = vec!["dota_unknown", "npc_dota_hero_sven", "item_blink"];

    let blink_order = encode_order_cast_position_queued(5, 10, 30, tx, ty, false);
    let blink_cl =
        encode_combat_log_bulk(&[encode_combat_log_item(1, 2, TEAM_RADIANT as u32, 100.07)]);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(3, vec![(&[3, 0], Val::U64(!1u64))])],
        msgs: vec![
            (DOTA_UM_SPECTATOR_UNIT_ORDERS, blink_order),
            (DOTA_UM_COMBAT_LOG_BULK_DATA, blink_cl),
        ],
    });

    let decoded = convert_and_validate(demo.build());
    let saw_blink = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .any(|ev| {
            matches!(
                ev,
                EventKind::ItemUsed {
                    item: dotaoss_proto::ItemId::BLINK_DAGGER,
                    at: Some(_),
                    ..
                }
            )
        });
    assert!(
        saw_blink,
        "sanity: Blink Dagger ItemUsed with ground point must be emitted"
    );

    let felled_by = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .find_map(|ev| match *ev {
            EventKind::TreeFelled { at, by } if at == tree0_pos => Some(by),
            _ => None,
        })
        .expect("sanity: TreeFelled event at tree0_pos must be emitted");

    assert_eq!(
        felled_by, None,
        "Blink Dagger cannot cut trees and must not be attributed as TreeFelled::by"
    );
}

// ---------------------------------------------------------------------------
// DC-150: Breathe Fire outgoing damage cut scales hero bonus damage on hits
// ---------------------------------------------------------------------------

#[test]
fn breathe_fire_outgoing_damage_reduction_scales_hero_bonus_damage_hits() {
    let mut demo = SyntheticDemo::new(HERO_SVEN, HERO_DRAGON_KNIGHT);
    // Base damage 100..100 + Divine Rapier (+350) under level-4 Breathe Fire (-32% outgoing):
    // Source 2 reports m_iDamageBonus = 350 - 32 = 318 (shown = 418), while actual hit is
    // (100 + 350) * (100 - 32) / 100 = 306 per dotaoss_world.
    demo.rad_hero.damage = (100, 100, 318);
    demo.give_rad_item(30, 0, "item_rapier");
    let bf_ab = demo.give_dire_ability(31, "dragon_knight_breathe_fire", 4);

    let bf_mod = demo.add_modifier_name("modifier_dragonknight_breathefire_reduction");
    let mut bf = ModSpec::new(Handle::new(10, 1).raw(), 0, bf_mod);
    bf.caster_handle = Some(Handle::new(11, 1).raw());
    bf.ability_handle = Some(bf_ab);
    bf.ability_level = 4;
    demo.modifiers.push(bf);

    let decoded = convert_and_validate(demo.build());
    let snap = decoded.snapshots.last().expect("snapshot");
    let sven = snap
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::SVEN))
        .expect("Sven unit");

    assert!(
        sven.effects
            .iter()
            .any(|e| e.id == EffectId::BREATHE_FIRE_REDUCTION),
        "sanity: Sven must wear BREATHE_FIRE_REDUCTION"
    );
    assert_eq!(
        sven.attack_damage, 418,
        "sanity: HUD shown damage reflects base reduction + bonus (100 + 318 = 418)"
    );
    assert_eq!(
        (sven.attack_damage_min, sven.attack_damage_max),
        (306, 306),
        "outgoing attack damage reduction (-32%) must scale both base and Rapier bonus damage on hit rolls"
    );
}
