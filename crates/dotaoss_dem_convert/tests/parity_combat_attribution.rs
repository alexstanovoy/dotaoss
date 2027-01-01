//! Combat log identity, event timing, and the final playable state of a match.

#![forbid(unsafe_code)]

mod parity_support;

use dotadem::Handle;
use dotadem::kinds::{chat_events, combat_log, dota_user_messages, overhead_alerts};
use dotaoss_proto::{
    EventKind, GoldWhy, Payment, ReplayRecord, ServerMsg, SlotId, Team, WorldView,
};
use parity_support::*;

fn events(replay: &DecodedReplay) -> impl Iterator<Item = &EventKind> {
    replay.events.iter().flat_map(|(_, events)| events)
}

fn attack_log(kind: i32, attacker: u32, target: u32, team: i32) -> Vec<Vec<u8>> {
    vec![
        pb_i32(1, kind),
        pb_varint(2, u64::from(target)),
        pb_varint(4, u64::from(attacker)),
        pb_i32(28, team),
        pb_i32(
            29,
            if team == TEAM_RADIANT {
                TEAM_DIRE
            } else {
                TEAM_RADIANT
            },
        ),
    ]
}

fn death_update(idx: u32, reincarnating: bool) -> DeltaEnt {
    DeltaEnt::Update(
        idx,
        vec![
            (HERO_LIFE_STATE, Val::I32(2)),
            (HERO_HP, Val::I32(0)),
            (HERO_RESPAWN_TIME, Val::F32(105.0)),
            (HERO_REINCARNATING, Val::Bool(reincarnating)),
        ],
    )
}

fn add_illusion(demo: &mut SyntheticMatch) {
    let hero = Handle::new(10, 1);
    let copy = Handle::new(20, 1);
    let mut illusion = HeroSpec::new(copy.index(), CLS_HERO_PL, TEAM_RADIANT, 0);
    illusion.replicating_handle = hero.raw();
    illusion.pos = (200.0, 0.0);
    demo.extra_heroes.push(illusion);
    let illusion_modifier = demo.add_modifier_name("modifier_illusion");
    demo.modifiers.push(ModSpec {
        parent_handle: copy.raw(),
        index: 0,
        serial_num: 1,
        modifier_class: illusion_modifier,
        ability_level: 1,
        creation_time: 99.0,
        duration: 20.0,
        caster_handle: Some(hero.raw()),
        ability_handle: None,
    });
}

#[test]
fn the_first_melee_attack_is_released_after_a_zero_last_attack_time() {
    let mut demo = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    demo.dire_hero.pos = (100.0, 0.0);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(
            10,
            vec![(HERO_LAST_ATTACK_TIME, Val::F32(100.05))],
        )],
        msgs: vec![],
    });
    let replay = convert_and_validate(demo.build());

    assert!(events(&replay).any(|event| matches!(event,
        EventKind::AttackLaunched { attacker, target: Some(target) }
        if attacker.index() == 10 && target.index() == 11
    )));
}

#[test]
fn a_ranged_release_in_a_skipped_tick_is_emitted_once() {
    let mut demo = SyntheticMatch::new(CLS_HERO_LINA, CLS_HERO_ANTIMAGE);
    demo.rad_hero.last_attack_time = 99.0;
    demo.dire_hero.pos = (500.0, 0.0);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(
            10,
            vec![(HERO_LAST_ATTACK_TIME, Val::F32(100.033))],
        )],
        msgs: vec![(
            DOTA_UM_TE_PROJECTILE,
            pb_msg(&[
                pb_varint(1, u64::from(Handle::new(10, 1).raw())),
                pb_varint(2, u64::from(Handle::new(11, 1).raw())),
                pb_i32(3, 900),
                pb_varint(7, 1),
                pb_i32(12, 3001),
            ]),
        )],
    });
    let replay = convert_and_validate(demo.build());

    let releases = |ev: &&EventKind| matches!(ev, EventKind::AttackLaunched { attacker, .. } if attacker.index() == 10);
    let skipped = replay.snapshots[1]
        .skipped_ticks
        .iter()
        .flat_map(|step| &step.events);
    assert_eq!(skipped.filter(releases).count(), 1);
    assert_eq!(events(&replay).filter(releases).count(), 0);
}

#[test]
fn entity_level_and_combat_log_levelup_produce_one_event() {
    let mut demo = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    let hero = demo.add_combat_log_name("npc_dota_hero_antimage");
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(10, vec![(&[14], Val::I32(11))])],
        msgs: vec![(
            DOTA_UM_COMBAT_LOG_DATA_HLTV,
            pb_msg(&[
                pb_i32(1, combat_log::HERO_LEVELUP),
                pb_varint(2, u64::from(hero)),
                pb_i32(13, 11),
            ]),
        )],
    });
    let replay = convert_and_validate(demo.build());

    assert_eq!(
        events(&replay)
            .filter(|event| matches!(event,
                EventKind::LevelUp { unit, level: 11 } if unit.index() == 10
            ))
            .count(),
        1
    );
}

#[test]
fn an_evade_report_and_its_overhead_alert_emit_one_miss() {
    let mut demo = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    let attacker = demo.add_combat_log_name("npc_dota_hero_antimage");
    let target = demo.add_combat_log_name("npc_dota_hero_lina");
    let log = attack_log(combat_log::ATTACK_EVADE, attacker, target, TEAM_RADIANT);
    let alert = pb_msg(&[pb_i32(1, overhead_alerts::EVADE), pb_i32(4, 11)]);
    demo.tick1_msgs.extend([
        (DOTA_UM_COMBAT_LOG_DATA_HLTV, pb_msg(&log)),
        (dota_user_messages::OVERHEAD_EVENT, alert),
    ]);
    let replay = convert_and_validate(demo.build());

    let mut misses = events(&replay).filter(|event| {
        matches!(event,
            EventKind::Missed { target, .. } if target.index() == 11
        )
    });
    assert!(
        matches!(misses.next(), Some(EventKind::Missed { source: Some(source), .. }) if source.index() == 10)
    );
    assert_eq!(misses.next(), None);
}

#[test]
fn a_living_units_network_leave_and_return_emit_no_death_or_spawn() {
    let mut demo = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    let creep = NpcSpec::new(25, CLS_CREEP_LANE, TEAM_DIRE, (400.0, 0.0));
    let fields = creep.fields();
    demo.npcs.push(creep);
    demo.extra_ticks.extend([
        ExtraTick {
            server_tick: 3002,
            ops: vec![DeltaEnt::Leave(25)],
            msgs: vec![],
        },
        ExtraTick {
            server_tick: 3004,
            ops: vec![DeltaEnt::Create(25, CLS_CREEP_LANE, fields)],
            msgs: vec![],
        },
    ]);
    let replay = convert_and_validate(demo.build());

    let id = replay.snapshots[0]
        .units
        .iter()
        .find(|unit| unit.id.index() == 25)
        .unwrap()
        .id;
    assert!(replay.snapshots[1].unit(id).is_none());
    assert!(replay.snapshots[2].unit(id).is_some());
    assert!(!events(&replay).any(|event| matches!(event,
        EventKind::UnitSpawned { unit, .. } | EventKind::Died { unit, pose: Some(_), .. } if *unit == id
    )));
}

#[cfg(feature = "viewer")]
#[test]
fn reincarnation_does_not_attach_a_death_recap() {
    let mut demo = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    let attacker = demo.add_combat_log_name("npc_dota_hero_lina");
    let target = demo.add_combat_log_name("npc_dota_hero_antimage");
    let mut log = attack_log(combat_log::DEATH, attacker, target, TEAM_DIRE);
    log.push(pb_varint(78, 1));
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![death_update(10, true)],
        msgs: vec![(DOTA_UM_COMBAT_LOG_DATA_HLTV, pb_msg(&log))],
    });
    let replay = convert_and_validate(demo.build());

    let kit = replay.snapshots[1]
        .player(SlotId::of::<0>())
        .unwrap()
        .kit()
        .unwrap();
    assert!(kit.reincarnating);
    assert!(kit.recap.is_none());
}

#[test]
fn missing_kill_evidence_does_not_invent_a_self_kill_recap() {
    let mut demo = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![death_update(10, false)],
        msgs: vec![],
    });
    let replay = convert_and_validate(demo.build());

    let kit = replay.snapshots[1]
        .player(SlotId::of::<0>())
        .unwrap()
        .kit()
        .unwrap();
    assert!(!kit.reincarnating);
    assert!(kit.recap.is_none());
}

#[cfg(feature = "viewer")]
#[test]
fn the_next_death_recap_retains_prior_life_damage_within_the_window() {
    let mut demo = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    let attacker = demo.add_combat_log_name("npc_dota_hero_lina");
    let target = demo.add_combat_log_name("npc_dota_hero_antimage");
    let death = pb_msg(&attack_log(combat_log::DEATH, attacker, target, TEAM_DIRE));
    let damage = |amount| {
        let mut log = attack_log(combat_log::DAMAGE, attacker, target, TEAM_DIRE);
        log.push(pb_i32(13, amount));
        (DOTA_UM_COMBAT_LOG_DATA_HLTV, pb_msg(&log))
    };
    demo.extra_ticks.extend([
        ExtraTick {
            server_tick: 3002,
            ops: vec![death_update(10, false)],
            msgs: vec![damage(40), (DOTA_UM_COMBAT_LOG_DATA_HLTV, death.clone())],
        },
        ExtraTick {
            server_tick: 3004,
            ops: vec![DeltaEnt::Update(
                10,
                vec![(HERO_LIFE_STATE, Val::I32(0)), (HERO_HP, Val::I32(1000))],
            )],
            msgs: vec![],
        },
        ExtraTick {
            server_tick: 3006,
            ops: vec![death_update(10, false)],
            msgs: vec![damage(70), (DOTA_UM_COMBAT_LOG_DATA_HLTV, death)],
        },
    ]);
    let replay = convert_and_validate(demo.build());

    let recap = replay.snapshots[3]
        .player(SlotId::of::<0>())
        .unwrap()
        .kit()
        .unwrap()
        .recap
        .as_ref()
        .unwrap();
    assert_eq!(recap.total, 110);
}

#[test]
fn combat_damage_keeps_a_known_illusion_as_its_physical_attacker() {
    let mut demo = SyntheticMatch::new(CLS_HERO_PL, CLS_HERO_LINA);
    add_illusion(&mut demo);
    let pl = demo.add_combat_log_name("npc_dota_hero_phantom_lancer");
    let lina = demo.add_combat_log_name("npc_dota_hero_lina");
    let mut log = attack_log(combat_log::DAMAGE, pl, lina, TEAM_RADIANT);
    log.extend([
        pb_varint(7, 1),
        pb_varint(8, 1),
        pb_varint(10, 1),
        pb_i32(13, 40),
    ]);
    demo.tick1_msgs
        .push((DOTA_UM_COMBAT_LOG_DATA_HLTV, pb_msg(&log)));
    let replay = convert_and_validate(demo.build());

    assert!(events(&replay).any(|event| matches!(event,
        EventKind::Damaged { source: Some(source), target, amount: 40, .. }
        if source.index() == 20 && target.index() == 11
    )));
}

#[test]
fn combat_damage_keeps_a_known_illusion_as_its_target() {
    let mut demo = SyntheticMatch::new(CLS_HERO_PL, CLS_HERO_LINA);
    add_illusion(&mut demo);
    let lina = demo.add_combat_log_name("npc_dota_hero_lina");
    let pl = demo.add_combat_log_name("npc_dota_hero_phantom_lancer");
    let mut log = attack_log(combat_log::DAMAGE, lina, pl, TEAM_DIRE);
    log.extend([
        pb_varint(8, 1),
        pb_varint(9, 1),
        pb_varint(10, 1),
        pb_i32(13, 40),
    ]);
    demo.tick1_msgs
        .push((DOTA_UM_COMBAT_LOG_DATA_HLTV, pb_msg(&log)));
    let replay = convert_and_validate(demo.build());

    assert!(events(&replay).any(|event| matches!(event,
        EventKind::Damaged { source: Some(source), target, amount: 40, .. }
        if source.index() == 11 && target.index() == 20
    )));
}

#[test]
fn a_hero_death_keeps_physical_illusion_killer_and_hero_credit_distinct() {
    let mut demo = SyntheticMatch::new(CLS_HERO_PL, CLS_HERO_LINA);
    add_illusion(&mut demo);
    let pl = demo.add_combat_log_name("npc_dota_hero_phantom_lancer");
    let lina = demo.add_combat_log_name("npc_dota_hero_lina");
    let mut log = attack_log(combat_log::DEATH, pl, lina, TEAM_RADIANT);
    log.extend([pb_varint(7, 1), pb_varint(8, 1), pb_varint(10, 1)]);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![death_update(11, false)],
        msgs: vec![(DOTA_UM_COMBAT_LOG_DATA_HLTV, pb_msg(&log))],
    });
    let replay = convert_and_validate(demo.build());

    assert!(events(&replay).any(|event| matches!(event,
        EventKind::Died { unit, killer: Some(killer), credited_hero: Some(credit), .. }
        if unit.index() == 11 && killer.index() == 20 && credit.index() == 10
    )));
}

#[test]
fn a_controlled_creeps_ability_event_names_the_creep_as_caster() {
    let mut demo = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    let npc = "npc_dota_neutral_satyr_soulstealer";
    let name = demo.add_unit_name(npc);
    let mut creep = NpcSpec::new(25, CLS_CREEP_NEUTRAL, TEAM_RADIANT, (125.0, 0.0));
    creep.unit_name_idx = Some(name);
    creep.owner_handle = Handle::new(10, 1).raw();
    demo.npcs.push(creep);
    let satyr = demo.add_combat_log_name(npc);
    let antimage = demo.add_combat_log_name("npc_dota_hero_antimage");
    let lina = demo.add_combat_log_name("npc_dota_hero_lina");
    let spell = demo.add_combat_log_name("satyr_soulstealer_mana_burn");
    let mut log = attack_log(combat_log::ABILITY, satyr, lina, TEAM_RADIANT);
    log.extend([
        pb_varint(5, u64::from(antimage)),
        pb_varint(6, u64::from(spell)),
        pb_i32(20, 1),
    ]);
    demo.tick1_msgs
        .push((DOTA_UM_COMBAT_LOG_DATA_HLTV, pb_msg(&log)));
    let replay = convert_and_validate(demo.build());

    assert!(events(&replay).any(|event| matches!(event,
        EventKind::AbilityCast { caster, target: Some(target), .. }
        if caster.index() == 25 && target.index() == 11
    )));
}

#[test]
fn the_first_postgame_packet_keeps_final_entity_changes_without_events() {
    let mut demo = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![
            DeltaEnt::Update(
                1,
                vec![(&[0, 0], Val::I32(6)), (&[0, 6], Val::I32(TEAM_RADIANT))],
            ),
            DeltaEnt::Update(10, vec![(HERO_HP, Val::I32(700))]),
        ],
        msgs: vec![],
    });
    let replay = convert_and_validate(demo.build());

    let final_view: &WorldView = replay.snapshots.last().unwrap();
    assert_eq!(replay.snapshots.len(), 2);
    assert_eq!(
        final_view
            .unit(final_view.player(SlotId::of::<0>()).unwrap().unit.unwrap())
            .unwrap()
            .hp,
        700
    );
    assert!(
        matches!(replay.records.last(), Some(ReplayRecord::Msg(ServerMsg::MatchOver { winner: Team::Radiant, stats })) if stats.duration.count() == final_view.tick.index())
    );
}

#[test]
fn a_creep_last_hit_credits_the_hero_announced_in_chat() {
    let mut demo = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    let creep = NpcSpec::new(25, CLS_CREEP_LANE, TEAM_DIRE, (100.0, 0.0));
    demo.npcs.push(creep);
    let antimage = demo.add_combat_log_name("npc_dota_hero_antimage");
    let lina = demo.add_combat_log_name("npc_dota_hero_lina");
    let melee = demo.add_combat_log_name("npc_dota_creep_badguys_melee");
    let death = pb_msg(&attack_log(combat_log::DEATH, melee, antimage, TEAM_DIRE));
    let bounty = pb_msg(&[
        pb_i32(1, combat_log::GOLD),
        pb_varint(2, u64::from(lina)),
        pb_varint(13, 160),
        pb_varint(23, 12),
    ]);
    let chat = pb_msg(&[
        pb_i32(1, chat_events::HERO_KILL),
        pb_sint32(3, 0),
        pb_sint32(4, 1),
    ]);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![death_update(10, false)],
        msgs: vec![
            (DOTA_UM_CHAT_EVENT, chat),
            (DOTA_UM_COMBAT_LOG_DATA_HLTV, death),
            (DOTA_UM_COMBAT_LOG_DATA_HLTV, bounty),
        ],
    });
    let replay = convert_and_validate(demo.build());

    assert!(events(&replay).any(|event| matches!(
        event,
        EventKind::Died {
            unit,
            killer: None,
            credited_hero: Some(credit),
            ..
        } if unit.index() == 10 && credit.index() == 11
    )));
    assert!(events(&replay).any(|event| matches!(
        event,
        EventKind::Paid {
            payment: Payment::Gold {
                amount: 160,
                why: GoldWhy::KillBounty,
                ..
            },
            ..
        }
    )));
}
