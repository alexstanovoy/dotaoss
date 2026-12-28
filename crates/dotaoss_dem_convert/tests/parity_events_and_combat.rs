//! Deterministic synthetic `.dem` -> `.drp` combat, lifecycle, forced-movement,
//! aggro, projectile, and death-recap parity tests verified through `dotaoss_client_sdk`
//! and `dotaoss_replay`.

#![forbid(unsafe_code)]

mod parity_support;

use dotadem::Handle;
use dotaoss_proto::{
    AbilityId, EventKind, Fixed, FlightEnd, ForcedPhase, GoldWhy, ItemSlot, Order, Payment,
    RecordedOrder, SlotId, Team, UnitTemplateId, Vec2,
};
#[cfg(feature = "viewer")]
use dotaoss_proto::{HeroId, Inflictor, ItemId, RecapAttacker, RelocationCause, UnitKind};
use parity_support::*;

#[test]
fn tower_and_hero_aggro_populate_world_view_aggro() {
    let mut m = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    let tower_name = m.add_entity_name("npc_dota_goodguys_tower1_mid");
    m.rad_hero.pos = (100.0, 0.0);
    m.rad_hero.network_activity = 1503;
    m.dire_hero.pos = (200.0, 0.0);

    let mut tower = NpcSpec::new(20, CLS_TOWER, TEAM_RADIANT, (0.0, 0.0));
    tower.name_idx = Some(tower_name);
    tower.tower_target = Handle::new(11, 1).raw();
    m.npcs.push(tower);

    // Radiant hero issues attack order on Dire hero (idx 11).
    let attack_ord = pb_msg(&[
        pb_i32(1, 5),  // entindex = controller 0
        pb_i32(2, 4),  // DOTA_UNIT_ORDER_ATTACK_TARGET = 4
        pb_i32(3, 10), // units = [10]
        pb_i32(4, 11), // target_index = 11
    ]);
    m.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: Vec::new(),
        msgs: vec![(DOTA_UM_SPECTATOR_UNIT_ORDERS, attack_ord)],
    });

    let replay = convert_and_validate(m.build());
    let snap = replay.snapshots.last().expect("snapshot");
    let tower_aggro = snap
        .aggro
        .iter()
        .find(|a| a.unit.index() == 20)
        .expect("tower must emit AggroView from m_hTowerAttackTarget");
    assert_eq!(tower_aggro.target.map(|id| id.index()), Some(11));
    assert!(tower_aggro.engaged);

    let hero_aggro = snap
        .aggro
        .iter()
        .find(|a| a.unit.index() == 10)
        .expect("hero must emit AggroView after attack order");
    assert_eq!(hero_aggro.target.map(|id| id.index()), Some(11));
    assert!(hero_aggro.swing.is_some());
}

#[test]
fn melee_attack_emits_attack_launched_from_last_attack_time() {
    let mut m = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    m.rad_hero.pos = (0.0, 0.0);
    m.rad_hero.last_attack_time = 98.0;
    m.dire_hero.pos = (100.0, 0.0);

    m.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(
            10,
            vec![
                (HERO_NETWORK_ACTIVITY, Val::I32(1503)),
                (HERO_LAST_ATTACK_TIME, Val::F32(100.05)),
            ],
        )],
        msgs: Vec::new(),
    });

    let replay = convert_and_validate(m.build());
    let launched = replay
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .any(|ev| {
            matches!(
                ev,
                EventKind::AttackLaunched { attacker, target }
                    if attacker.index() == 10 && target.map(|t| t.index()) == Some(11)
            )
        });
    assert!(
        launched,
        "melee m_flLastAttackTime increase must emit EventKind::AttackLaunched"
    );
}

#[cfg(feature = "viewer")]
#[test]
fn instant_position_jump_emits_position_discontinuity() {
    let mut m = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    let am_cl = m.add_combat_log_name("npc_dota_hero_antimage");
    let blink_cl = m.add_combat_log_name("item_blink");
    m.rad_hero.pos = (0.0, 0.0);
    m.dire_hero.pos = (3000.0, 3000.0);

    let cl_blink = pb_msg(&[
        pb_varint(1, 6), // DOTA_COMBATLOG_ITEM
        pb_varint(4, u64::from(am_cl)),
        pb_varint(6, u64::from(blink_cl)),
        pb_varint(8, 1),
        pb_f32(15, 100.06),
        pb_varint(28, TEAM_RADIANT as u64),
    ]);
    m.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(10, pos_updates(1100.0, 0.0))],
        msgs: vec![(DOTA_UM_COMBAT_LOG_DATA_HLTV, cl_blink)],
    });

    let replay = convert_and_validate(m.build());
    let jump = replay
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .find_map(|ev| match *ev {
            EventKind::PositionDiscontinuity {
                entity,
                from,
                to,
                cause,
                inflictor,
            } if entity.index() == 10 => Some((from, to, cause, inflictor)),
            _ => None,
        })
        .expect("Blink jump must emit EventKind::PositionDiscontinuity");
    assert!(jump.0.is_some() && jump.1.is_some());
    assert_eq!(jump.2, RelocationCause::Blink);
    assert_eq!(jump.3, Some(Inflictor::Item(ItemId::BLINK_DAGGER)));
}

#[test]
fn tracking_and_linear_projectiles_emit_launched_and_ended_events() {
    let mut m = SyntheticMatch::new(CLS_HERO_LINA, CLS_HERO_ANTIMAGE);
    m.rad_hero.pos = (0.0, 0.0);
    m.dire_hero.pos = (300.0, 0.0);

    // Tracking projectile (is_attack = true) + Linear projectile creation then destruction.
    let te_proj = pb_msg(&[
        pb_varint(1, u64::from(Handle::new(10, 1).raw())), // source
        pb_varint(2, u64::from(Handle::new(11, 1).raw())), // target
        pb_i32(3, 1000),                                   // move_speed
        pb_varint(7, 1),                                   // is_attack = true
        pb_i32(13, 701),                                   // handle
    ]);
    let lin_origin = pb_msg(&[pb_f32(1, 0.0), pb_f32(2, 0.0), pb_f32(3, 128.0)]);
    let lin_vel = pb_msg(&[pb_f32(1, 1200.0), pb_f32(2, 0.0)]);
    let create_lin = pb_msg(&[
        pb_bytes(1, &lin_origin),
        pb_bytes(2, &lin_vel),
        pb_i32(4, 10),     // entindex
        pb_i32(6, 801),    // handle
        pb_f32(8, 1200.0), // max speed
        pb_f32(11, 900.0), // distance
    ]);
    let destroy_lin = pb_msg(&[pb_i32(1, 801)]);

    m.tick1_msgs.push((DOTA_UM_TE_PROJECTILE, te_proj));
    m.tick1_msgs
        .push((DOTA_UM_CREATE_LINEAR_PROJECTILE, create_lin));
    m.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: Vec::new(),
        msgs: vec![(DOTA_UM_DESTROY_LINEAR_PROJECTILE, destroy_lin)],
    });

    let replay = convert_and_validate(m.build());
    let launched: Vec<_> = replay
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .filter_map(|event| match *event {
            EventKind::ProjectileLaunched {
                missile,
                audience: Some(_),
                ..
            } => Some(missile),
            _ => None,
        })
        .collect();
    assert_eq!(launched.len(), 2);
    let ended: Vec<_> = replay
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .filter_map(|event| match *event {
            EventKind::ProjectileEnded {
                missile,
                reason: FlightEnd::Impact,
                audience: Some(_),
                ..
            } => Some(missile),
            _ => None,
        })
        .collect();
    assert_eq!(ended, launched[1..]);
}

/// Bedlam's wisp shoots, and nobody is told of it as of a unit.
#[test]
fn a_shot_leaves_the_place_of_a_shooter_that_is_no_unit() {
    let mut m = SyntheticMatch::new(CLS_HERO_LINA, CLS_HERO_ANTIMAGE);
    m.rad_hero.pos = (0.0, 0.0);
    m.dire_hero.pos = (300.0, 0.0);
    m.npcs
        .push(NpcSpec::new(25, CLS_POOGIE, TEAM_RADIANT, (150.0, 64.0)));
    let shot = pb_msg(&[
        pb_varint(1, u64::from(Handle::new(25, 1).raw())), // source
        pb_varint(2, u64::from(Handle::new(11, 1).raw())), // target
        pb_i32(3, 1400),                                   // move_speed
        pb_i32(13, 702),                                   // handle
    ]);
    m.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: Vec::new(),
        msgs: vec![(DOTA_UM_TE_PROJECTILE, shot)],
    });

    let replay = convert_and_validate(m.build());
    let shots: Vec<_> = replay
        .events
        .iter()
        .flat_map(|(_, events)| events)
        .filter_map(|event| match event {
            EventKind::ProjectileLaunched {
                team, source, from, ..
            } => Some((*team, source.as_deref().copied(), *from)),
            _ => None,
        })
        .collect();
    let radiant_hero = replay.snapshots[0]
        .units
        .iter()
        .find(|unit| unit.id.index() == 10)
        .expect("the hero at the middle of the map");
    let wisp_at = Vec2 {
        x: radiant_hero.pos.x + Fixed::from_int(150),
        y: radiant_hero.pos.y + Fixed::from_int(64),
    };
    assert_eq!(shots, [(Team::Radiant, None, wisp_at)]);
}

#[cfg(feature = "viewer")]
#[test]
fn unit_lifecycle_emits_spawned_death_pose_and_respawned_events() {
    let mut m = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    let ward_name = m.add_entity_name("npc_dota_venomancer_plague_ward_1");
    let mut ward = NpcSpec::new(25, CLS_PLAGUE_WARD, TEAM_RADIANT, (150.0, 0.0));
    ward.name_idx = Some(ward_name);
    ward.owner_handle = Handle::new(10, 1).raw();

    // Tick 2: spawn Plague Ward (25) and kill Dire hero (11).
    m.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![
            DeltaEnt::Create(25, CLS_PLAGUE_WARD, ward.fields()),
            DeltaEnt::Update(
                11,
                vec![
                    (HERO_LIFE_STATE, Val::I32(2)), // life_state = DEAD
                    (HERO_HP, Val::I32(0)),
                    (HERO_RESPAWN_TIME, Val::F32(115.0)),
                ],
            ),
            DeltaEnt::Update(2, vec![(&[1, 1, 4], Val::I32(15))]),
        ],
        msgs: Vec::new(),
    });
    // Tick 3: respawn Dire hero (11).
    m.extra_ticks.push(ExtraTick {
        server_tick: 3004,
        ops: vec![
            DeltaEnt::Update(
                11,
                vec![
                    (HERO_LIFE_STATE, Val::I32(0)), // life_state = ALIVE
                    (HERO_HP, Val::I32(1000)),
                    (HERO_RESPAWN_TIME, Val::F32(0.0)),
                ],
            ),
            DeltaEnt::Update(2, vec![(&[1, 1, 4], Val::I32(0))]),
        ],
        msgs: Vec::new(),
    });

    let replay = convert_and_validate(m.build());
    let all: Vec<&EventKind> = replay
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .collect();
    assert!(
        all.iter().any(|ev| matches!(
            ev,
            EventKind::UnitSpawned {
                unit,
                kind: UnitKind::WardCombat,
                audience: Some(_),
                ..
            } if unit.index() == 25
        )),
        "new summon must emit UnitSpawned"
    );
    assert!(
        all.iter().any(|ev| matches!(
            ev,
            EventKind::Died {
                unit,
                pose: Some(_),
                audience: Some(_),
                ..
            } if unit.index() == 11
        )),
        "dying hero must emit Died with pose and audience"
    );
    assert!(
        all.iter().any(|ev| matches!(
            ev,
            EventKind::UnitRespawned {
                unit,
                audience: Some(_),
                ..
            } if unit.index() == 11
        )),
        "respawning hero must emit UnitRespawned"
    );
}

#[test]
fn cyclone_and_force_staff_populate_unit_forced_view() {
    let mut m = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    let cyc_mod = m.add_modifier_name("modifier_eul_cyclone");
    let force_mod = m.add_modifier_name("modifier_item_forcestaff_active");

    m.modifiers.push(ModSpec {
        parent_handle: Handle::new(10, 1).raw(),
        index: 0,
        serial_num: 1,
        modifier_class: cyc_mod,
        ability_level: 1,
        creation_time: 99.0,
        duration: 2.5,
        caster_handle: Some(Handle::new(11, 1).raw()),
        ability_handle: None,
    });
    m.modifiers.push(ModSpec {
        parent_handle: Handle::new(11, 1).raw(),
        index: 1,
        serial_num: 2,
        modifier_class: force_mod,
        ability_level: 1,
        creation_time: 99.9,
        duration: 0.5,
        caster_handle: Some(Handle::new(11, 1).raw()),
        ability_handle: None,
    });

    let replay = convert_and_validate(m.build());
    let view = &replay.snapshots[0];
    let am = view.units.iter().find(|u| u.id.index() == 10).expect("AM");
    let lina = view
        .units
        .iter()
        .find(|u| u.id.index() == 11)
        .expect("Lina");

    let am_forced = am.forced.expect("Cyclone must populate UnitView::forced");
    assert_eq!(am_forced.phase, ForcedPhase::Airborne);
    assert!(am_forced.height > Fixed::ZERO && am_forced.height <= Fixed::from_int(250));

    let lina_forced = lina
        .forced
        .expect("Force Staff push must populate UnitView::forced");
    assert_eq!(lina_forced.phase, ForcedPhase::Pushed);
    assert_eq!(lina_forced.height, Fixed::ZERO);
}

#[cfg(feature = "viewer")]
#[test]
fn dead_hero_kit_populates_validated_death_recap() {
    let mut m = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    let am_cl = m.add_combat_log_name("npc_dota_hero_antimage");
    let lina_cl = m.add_combat_log_name("npc_dota_hero_lina");
    let laguna_cl = m.add_combat_log_name("lina_laguna_blade");

    // Tick 1: Lina deals 150 physical attack + 450 magical Laguna Blade to AM.
    let dmg_atk = pb_msg(&[
        pb_varint(1, 0), // DAMAGE
        pb_varint(2, u64::from(am_cl)),
        pb_varint(4, u64::from(lina_cl)),
        pb_varint(8, 1),
        pb_varint(10, 1),
        pb_varint(13, 150),
        pb_f32(15, 100.0),
        pb_varint(28, TEAM_DIRE as u64),
        pb_varint(29, TEAM_RADIANT as u64),
        pb_varint(49, 1), // PHYSICAL
    ]);
    let dmg_spell = pb_msg(&[
        pb_varint(1, 0), // DAMAGE
        pb_varint(2, u64::from(am_cl)),
        pb_varint(4, u64::from(lina_cl)),
        pb_varint(6, u64::from(laguna_cl)),
        pb_varint(8, 1),
        pb_varint(10, 1),
        pb_varint(13, 450),
        pb_f32(15, 100.0),
        pb_varint(28, TEAM_DIRE as u64),
        pb_varint(29, TEAM_RADIANT as u64),
        pb_varint(49, 2), // MAGICAL
    ]);
    m.tick1_msgs.push((DOTA_UM_COMBAT_LOG_DATA_HLTV, dmg_atk));
    m.tick1_msgs.push((DOTA_UM_COMBAT_LOG_DATA_HLTV, dmg_spell));

    // Tick 2: AM dies to Lina's Laguna Blade.
    let cl_death = pb_msg(&[
        pb_varint(1, 4), // DEATH
        pb_varint(2, u64::from(am_cl)),
        pb_varint(4, u64::from(lina_cl)),
        pb_varint(6, u64::from(laguna_cl)),
        pb_varint(8, 1),
        pb_varint(10, 1),
        pb_f32(15, 100.06),
        pb_varint(28, TEAM_DIRE as u64),
        pb_varint(29, TEAM_RADIANT as u64),
    ]);
    m.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![
            DeltaEnt::Update(
                10,
                vec![
                    (HERO_LIFE_STATE, Val::I32(2)),
                    (HERO_HP, Val::I32(0)),
                    (HERO_RESPAWN_TIME, Val::F32(120.0)),
                ],
            ),
            DeltaEnt::Update(2, vec![(&[1, 0, 4], Val::I32(20))]),
        ],
        msgs: vec![(DOTA_UM_COMBAT_LOG_DATA_HLTV, cl_death)],
    });

    let replay = convert_and_validate(m.build());
    let dead_snap = replay
        .snapshots
        .iter()
        .find(|v| {
            v.player(SlotId::of::<0>())
                .is_some_and(|p| p.respawn_left.count() > 0)
        })
        .expect("dead snapshot");
    let recap = dead_snap
        .player(SlotId::of::<0>())
        .and_then(|p| p.kit())
        .and_then(|k| k.recap.as_ref())
        .expect("dead hero Kit::recap must be populated");

    assert_eq!(recap.total, 600);
    assert_eq!(recap.physical, 150);
    assert_eq!(recap.magical, 450);
    assert_eq!(recap.pure, 0);
    assert_eq!(recap.killer.attacker, RecapAttacker::Hero(HeroId::LINA));
    assert_eq!(recap.rows.len(), 1);
    assert_eq!(recap.rows[0].attack, 150);
    assert_eq!(
        recap.rows[0].entries[0].source,
        Inflictor::Ability(AbilityId::LAGUNA_BLADE)
    );
    assert_eq!(recap.rows[0].entries[0].damage, 450);
}

#[test]
fn priority_event_clamp_preserves_deaths_over_damage_flood() {
    let mut m = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    let am_cl = m.add_combat_log_name("npc_dota_hero_antimage");
    let lina_cl = m.add_combat_log_name("npc_dota_hero_lina");

    // Flood 280 low-priority DAMAGE entries BEFORE a priority-0 DEATH entry on the same tick.
    for _ in 0..280 {
        let dmg = pb_msg(&[
            pb_varint(1, 0),
            pb_varint(2, u64::from(am_cl)),
            pb_varint(4, u64::from(lina_cl)),
            pb_varint(8, 1),
            pb_varint(10, 1),
            pb_varint(13, 5),
            pb_f32(15, 100.0),
            pb_varint(28, TEAM_DIRE as u64),
            pb_varint(29, TEAM_RADIANT as u64),
            pb_varint(49, 1),
        ]);
        m.tick1_msgs.push((DOTA_UM_COMBAT_LOG_DATA_HLTV, dmg));
    }
    // Post-combat-log ChatEvent ROSHAN_KILL + ROSHAN_ROAR (priority 1, emitted after 280 Damaged events).
    let kill = pb_msg(&[
        pb_varint(1, 9), // CHAT_MESSAGE_ROSHAN_KILL
        pb_varint(3, (TEAM_RADIANT << 1) as u64),
    ]);
    let roar = pb_msg(&[
        pb_varint(1, 123), // CHAT_MESSAGE_ROSHAN_ROAR
        pb_varint(3, (TEAM_RADIANT << 1) as u64),
    ]);
    m.tick1_msgs.push((466, kill));
    m.tick1_msgs.push((466, roar));

    let replay = convert_and_validate(m.build());
    let has_roar = replay
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .any(|ev| matches!(ev, EventKind::BossRoared { .. }));
    assert!(
        has_roar,
        "priority clamping must preserve post-combat-log high-priority events over >256 Damaged events"
    );
}

#[test]
fn ability_cast_point_from_order_infest_control_host_and_summon_template() {
    let mut m = SyntheticMatch::new(CLS_HERO_LIFESTEALER, CLS_HERO_LINA);
    let lsa_ent = m.add_entity_name("lina_light_strike_array");
    let ward_ent = m.add_entity_name("npc_dota_venomancer_plague_ward_3");
    let creep_ent = m.add_entity_name("npc_dota_creep_goodguys_melee");
    let infest_mod = m.add_modifier_name("modifier_life_stealer_infest_effect");
    let lina_cl = m.add_combat_log_name("npc_dota_hero_lina");
    let lsa_cl = m.add_combat_log_name("lina_light_strike_array");

    // Dire Lina has Light Strike Array (entity 50).
    m.abilities.push(AbilitySpec::new(50, lsa_ent, 2));
    m.dire_hero.abilities = vec![Handle::new(50, 1).raw()];

    // Radiant creep (idx 20) hosted by Lifestealer (idx 10), plus versioned Plague Ward (idx 21).
    let mut creep = NpcSpec::new(20, CLS_CREEP_LANE, TEAM_RADIANT, (100.0, 0.0));
    creep.name_idx = Some(creep_ent);
    let mut ward = NpcSpec::new(21, CLS_PLAGUE_WARD, TEAM_RADIANT, (200.0, 0.0));
    ward.name_idx = Some(ward_ent);
    m.npcs = vec![creep, ward];
    m.modifiers.push(ModSpec {
        parent_handle: Handle::new(20, 1).raw(),
        index: 0,
        serial_num: 1,
        modifier_class: infest_mod,
        ability_level: 1,
        creation_time: 99.0,
        duration: -1.0,
        caster_handle: Some(Handle::new(10, 1).raw()),
        ability_handle: None,
    });

    // Tick 2: Dire Lina issues CAST_POSITION (opcode 5) at (600, 400), followed by CombatLog ABILITY with no location_x/y.
    let pos_msg = pb_msg(&[pb_f32(1, 600.0), pb_f32(2, 400.0), pb_f32(3, 128.0)]);
    let cast_ord = pb_msg(&[
        pb_i32(1, 6),  // entindex = controller 1 (Dire)
        pb_i32(2, 5),  // DOTA_UNIT_ORDER_CAST_POSITION = 5
        pb_i32(3, 11), // units = [11]
        pb_i32(5, 50), // ability_id = entity 50
        pb_bytes(6, &pos_msg),
    ]);
    let cl_lsa = pb_msg(&[
        pb_varint(1, 5), // ABILITY
        pb_varint(4, u64::from(lina_cl)),
        pb_varint(6, u64::from(lsa_cl)),
        pb_varint(8, 1),
        pb_f32(15, 100.06),
        pb_varint(20, 2),
        pb_varint(28, TEAM_DIRE as u64),
    ]);
    m.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: Vec::new(),
        msgs: vec![
            (DOTA_UM_SPECTATOR_UNIT_ORDERS, cast_ord),
            (DOTA_UM_COMBAT_LOG_DATA_HLTV, cl_lsa),
        ],
    });

    let replay = convert_and_validate(m.build());
    let snap0 = &replay.snapshots[0];
    let naix = snap0
        .units
        .iter()
        .find(|u| u.id.index() == 10)
        .expect("Naix");
    assert_eq!(
        naix.host.map(|id| id.index()),
        Some(20),
        "Infest must populate Lifestealer's UnitView::host"
    );
    let ward_u = snap0
        .units
        .iter()
        .find(|u| u.id.index() == 21)
        .expect("ward");
    assert_eq!(
        ward_u.template,
        UnitTemplateId::of_key("npc_dota_venomancer_plague_ward_1")
            .or_else(|| UnitTemplateId::of_key("npc_dota_venomancer_plague_ward")),
        "versioned summon NPC name must resolve to UnitTemplateId"
    );

    let lsa_point = replay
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
        .expect("AbilityCast for Light Strike Array");
    assert!(
        lsa_point.is_some_and(|p: Vec2| p != Vec2::ZERO),
        "AbilityCast must inherit cast point from preceding Cast order when CombatLog omits coordinates"
    );
}

#[test]
fn pause_freeze_boundary_hero_death_recovers_died_and_kill_gold() {
    let mut m = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    m.dire_ally = Some(HeroSpec::new(12, CLS_HERO_SVEN, TEAM_DIRE, 2));
    let am_cl = m.add_combat_log_name("npc_dota_hero_antimage");
    let lina_cl = m.add_combat_log_name("npc_dota_hero_lina");
    let sven_cl = m.add_combat_log_name("npc_dota_hero_sven");

    // Tick 3002: game pauses on the exact tick Lina kills Anti-Mage with Sven assisting.
    // Combat log carries DEATH plus GOLD(12) kill bounty (350) and assist gold (120).
    let death = pb_msg(&[
        pb_varint(1, 4), // DOTA_COMBATLOG_DEATH
        pb_varint(2, u64::from(am_cl)),
        pb_varint(4, u64::from(lina_cl)),
        pb_varint(8, 1),  // is_attacker_hero
        pb_varint(10, 1), // is_target_hero
        pb_f32(15, 100.067),
        pb_f32(24, 100.067), // timestamp_raw -> tick 3002 (in freeze window)
        pb_varint(28, TEAM_DIRE as u64),
        pb_varint(29, TEAM_RADIANT as u64),
        pb_bytes(40, &[2]), // assist_players = [player_id 2 (Sven)]
    ]);
    let gold = |recipient_cl: u32, amount: u64| {
        pb_msg(&[
            pb_varint(1, 8), // DOTA_COMBATLOG_GOLD
            pb_varint(2, u64::from(recipient_cl)),
            pb_varint(10, 1),
            pb_varint(13, amount),
            pb_f32(15, 100.067),
            pb_varint(23, 12), // DOTA_ModifyGold_HeroKill
            pb_f32(24, 100.067),
        ])
    };
    m.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![
            DeltaEnt::Update(
                1,
                vec![
                    (&[0, 1], Val::Bool(true)), // m_bGamePaused
                    (&[0, 3], Val::I32(3002)),  // m_nPauseStartTick
                ],
            ),
            DeltaEnt::Update(
                10,
                vec![
                    (HERO_LIFE_STATE, Val::I32(2)),
                    (HERO_HP, Val::I32(0)),
                    (HERO_RESPAWN_TIME, Val::F32(130.0)),
                ],
            ),
            DeltaEnt::Update(2, vec![(&[1, 0, 4], Val::I32(30))]),
        ],
        msgs: vec![
            (DOTA_UM_COMBAT_LOG_DATA_HLTV, death),
            (DOTA_UM_COMBAT_LOG_DATA_HLTV, gold(lina_cl, 350)),
            (DOTA_UM_COMBAT_LOG_DATA_HLTV, gold(sven_cl, 120)),
        ],
    });

    // Tick 3004: game unpauses so staged freeze-boundary events flush.
    m.extra_ticks.push(ExtraTick {
        server_tick: 3004,
        ops: vec![DeltaEnt::Update(
            1,
            vec![
                (&[0, 1], Val::Bool(false)),
                (&[0, 2], Val::I32(2)),
                (&[0, 3], Val::I32(0)),
            ],
        )],
        msgs: vec![],
    });

    let replay = convert_and_validate(m.build());
    let deaths: Vec<_> = replay
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .filter_map(|ev| match *ev {
            EventKind::Died {
                unit,
                killer,
                assists,
                ..
            } if unit.index() == 10 => Some((killer.map(|id| id.index()), assists)),
            _ => None,
        })
        .collect();
    assert_eq!(
        deaths,
        vec![(Some(11), 1u16 << 6)],
        "freeze-boundary hero death must be recovered once with killer and assist bitmask"
    );

    let mut paid: Vec<_> = replay
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .filter_map(|ev| match *ev {
            EventKind::Paid {
                to,
                team,
                payment: Payment::Gold { amount, gross, why },
                from,
            } => Some((to, team, amount, gross, why, from.map(|id| id.index()))),
            _ => None,
        })
        .collect();
    paid.sort_by_key(|&(to, ..)| to);
    assert_eq!(
        paid,
        vec![
            (
                SlotId::of::<5>(),
                Team::Dire,
                350,
                350,
                GoldWhy::KillBounty,
                Some(10),
            ),
            (
                SlotId::of::<6>(),
                Team::Dire,
                120,
                120,
                GoldWhy::Assist,
                Some(10),
            ),
        ],
        "freeze-boundary hero death must recover both KillBounty and Assist Paid events"
    );
}

#[test]
fn sale_mark_in_death_packet_emits_no_sell_order() {
    let run = |dies_in_packet: bool| {
        let mut m = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
        // Mid river (0, 0) is far from every shop so SET_ITEM_MARK_FOR_SELL toggles sale marks.
        let branch = m.add_entity_name("item_branches");
        let mut item = ItemSpec::new(60, branch, 0);
        item.purchased_price = 50;
        item.purchase_time = 95.0;
        m.items.push(item);
        m.rad_hero.items.push((0, Handle::new(60, 1).raw()));

        let mark_for_sell = pb_msg(&[
            pb_i32(1, 5), // Radiant seat 0 controller
            pb_i32(2, dotadem::kinds::unit_orders::SET_ITEM_MARK_FOR_SELL),
            pb_i32(3, 10), // carrier = Anti-Mage
            pb_i32(4, 1),  // mark = true
            pb_i32(5, 60), // item = entity 60 (bag slot 0)
        ]);
        let ops = if dies_in_packet {
            vec![
                DeltaEnt::Update(
                    10,
                    vec![
                        (HERO_LIFE_STATE, Val::I32(2)),
                        (HERO_HP, Val::I32(0)),
                        (HERO_RESPAWN_TIME, Val::F32(130.0)),
                    ],
                ),
                DeltaEnt::Update(2, vec![(&[1, 0, 4], Val::I32(30))]),
            ]
        } else {
            vec![]
        };
        m.extra_ticks.push(ExtraTick {
            server_tick: 3002,
            ops,
            msgs: vec![(DOTA_UM_SPECTATOR_UNIT_ORDERS, mark_for_sell)],
        });

        let replay = convert_and_validate(m.build());
        replay.order_verdicts[0]
            .iter()
            .filter_map(|(order, _)| match order.order {
                RecordedOrder::Unit {
                    order: Order::Sell { slot },
                    ..
                } => Some(slot),
                _ => None,
            })
            .collect::<Vec<_>>()
    };

    assert_eq!(
        run(false),
        vec![ItemSlot::of::<0>()],
        "sanity: living carrier marking a bag item away from shops must emit Order::Sell"
    );
    assert_eq!(
        run(true),
        vec![],
        "SET_ITEM_MARK_FOR_SELL in the same packet as the carrier's death must emit no Order::Sell"
    );
}
