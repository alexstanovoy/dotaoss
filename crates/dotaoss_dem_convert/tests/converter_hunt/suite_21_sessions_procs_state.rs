//! synthetic failing contracts (`DC-223`..`DC-231`): stateful ClientSession
//! integrity on deleted/aliased primary heroes, combat-log and Crystalys item procs,
//! spawn-locked Bounty Rune gold, Scan charge accounting, teleport event deduplication,
//! item autocast/alt-cast order filtering, and dead-hero kit mana cost settlement.

use std::io::{Cursor, Read};

use crate::support::*;
use dotadem::Handle;
use dotaoss_client_sdk::{ClientSession, MatchStatic, SessionOptions};
use dotaoss_core::projection::SideProjector;
use dotaoss_dem_convert::{ConvertOptions, convert_reader_buffered};
#[cfg(feature = "viewer")]
use dotaoss_proto::Inflictor;
use dotaoss_proto::{
    AbilityId, Aim, EffectId, EventKind, FrameReader, ItemId, ItemSlot, Order, RecordedOrder,
    ReplayRecord, RuneKind, ServerMsg, SlotId, Target, Team,
};
use dotaoss_replay::reader::UnpackedReplay;

fn ingest_both_seats(drp: Vec<u8>) -> Result<usize, String> {
    let mut unpacked = UnpackedReplay::new(Cursor::new(drp));
    let mut reader = FrameReader::new();
    let mut chunk = vec![0u8; 64 * 1024];
    let mut rad_proj = SideProjector::for_replay(Team::Radiant);
    let mut dire_proj = SideProjector::for_replay(Team::Dire);
    let mut sessions: Option<[ClientSession; 2]> = None;
    let mut snapshots = 0usize;

    loop {
        let rec = match reader.next_message::<ReplayRecord>() {
            Ok(Some(rec)) => rec,
            Ok(None) => {
                let limit = chunk.len().min(reader.remaining_room());
                let n = unpacked
                    .read(&mut chunk[..limit])
                    .map_err(|e| format!("unpacked read: {e}"))?;
                if n == 0 {
                    break;
                }
                reader
                    .push(&chunk[..n])
                    .map_err(|e| format!("frame push: {e}"))?;
                continue;
            }
            Err(e) => return Err(format!("frame decode: {e}")),
        };
        if let Some(msg) = rad_proj.project_record(&rec)
            && let Some(s) = sessions.as_mut()
        {
            s[0].ingest(msg, &mut ())
                .map_err(|e| format!("radiant seat ingest: {e:?}"))?;
        }
        if let Some(msg) = dire_proj.project_record(&rec)
            && let Some(s) = sessions.as_mut()
        {
            s[1].ingest(msg, &mut ())
                .map_err(|e| format!("dire seat ingest: {e:?}"))?;
        }
        if let ReplayRecord::Msg(ref msg) = rec {
            match msg {
                ServerMsg::MatchStart { info } => {
                    let st = MatchStatic::new(info).map_err(|e| format!("MatchStatic: {e:?}"))?;
                    let rad_slot = st
                        .roster()
                        .iter()
                        .find(|p| p.team == Team::Radiant)
                        .expect("radiant seat")
                        .slot;
                    let dire_slot = st
                        .roster()
                        .iter()
                        .find(|p| p.team == Team::Dire)
                        .expect("dire seat")
                        .slot;
                    sessions = Some([
                        ClientSession::seat(st.clone(), rad_slot, None, SessionOptions::default())
                            .map_err(|e| format!("radiant seat init: {e:?}"))?,
                        ClientSession::seat(st, dire_slot, None, SessionOptions::default())
                            .map_err(|e| format!("dire seat init: {e:?}"))?,
                    ]);
                }
                ServerMsg::Spectate(_) => snapshots += 1,
                _ => {}
            }
        }
    }
    Ok(snapshots)
}

// ---------------------------------------------------------------------------
// DC-223: Mid-match deletion of living primary hero preserves ClientSession
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: deleting a living primary hero leaves PlayerView::unit set with respawn_left=0 and fails ClientSession::seat with MissingOwnHero"]
fn deleted_alive_primary_hero_preserves_client_session_validity() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Delete(10)],
        msgs: vec![],
    });
    let bytes = demo.build();
    let opts = ConvertOptions {
        trailer: false,
        ..ConvertOptions::default()
    };
    if let Ok((_, drp)) = convert_reader_buffered(Cursor::new(bytes), &opts) {
        let res = ingest_both_seats(drp);
        assert!(
            res.is_ok(),
            "replay emitted with Ok after primary hero deletion must pass ClientSession::seat ingest, got {res:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// DC-224: Aliased m_hSelectedHero handle across seats preserves ClientSession
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: primary_hero_by_handle overwrites Radiant seat when Dire m_hSelectedHero aliases Radiant hero handle, failing ClientSession::seat with InvalidOwnHero"]
fn aliased_selected_hero_handle_preserves_client_session_validity() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
    let rad_h = Handle::new(10, 1).raw();
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(2, vec![(&[1, 1, 1], Val::U32(rad_h))])],
        msgs: vec![],
    });
    let bytes = demo.build();
    let opts = ConvertOptions {
        trailer: false,
        ..ConvertOptions::default()
    };
    if let Ok((_, drp)) = convert_reader_buffered(Cursor::new(bytes), &opts) {
        let res = ingest_both_seats(drp);
        assert!(
            res.is_ok(),
            "replay emitted with Ok when PlayerResource aliases m_hSelectedHero across seats must pass ClientSession::seat ingest, got {res:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// DC-225: Combat-log-signaled passive item procs emit EventKind::ItemProc
// ---------------------------------------------------------------------------

#[test]
#[cfg(feature = "viewer")]
fn combat_log_signaled_passive_item_procs_emit_item_proc_events() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
    let mjollnir_h = demo.give_rad_item(60, 0, "item_mjollnir");
    let _catalyst_h = demo.give_rad_item(61, 16, "item_conjurers_catalyst");

    let rad_h = Handle::new(10, 1).raw();
    let static_mod = demo.add_modifier_name("modifier_item_mjollnir_static");
    let mut m_static = ModSpec::new(rad_h, 0, static_mod);
    m_static.creation_time = 99.0;
    m_static.duration = 15.0;
    m_static.caster_handle = Some(rad_h);
    m_static.ability_handle = Some(mjollnir_h);
    demo.modifiers.push(m_static);

    demo.combat_log_names = vec![
        "",
        "npc_dota_hero_lina",
        "npc_dota_hero_antimage",
        "item_conjurers_catalyst",
        "item_mjollnir",
    ];
    let cat_dmg = encode_combat_log_damage_ex(
        1,
        2,
        Some(3),
        180,
        2,
        true,
        true,
        false,
        TEAM_RADIANT as u32,
        TEAM_DIRE as u32,
        100.066_67,
    );
    let am_hit_lina = encode_combat_log_damage_ex(
        2,
        1,
        None,
        65,
        1,
        true,
        true,
        false,
        TEAM_DIRE as u32,
        TEAM_RADIANT as u32,
        100.066_67,
    );
    let mjol_dmg = encode_combat_log_damage_ex(
        1,
        2,
        Some(4),
        225,
        2,
        true,
        true,
        false,
        TEAM_RADIANT as u32,
        TEAM_DIRE as u32,
        100.066_67,
    );
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![
            (DOTA_UM_COMBAT_LOG_DATA_HLTV, cat_dmg),
            (DOTA_UM_COMBAT_LOG_DATA_HLTV, am_hit_lina),
            (DOTA_UM_COMBAT_LOG_DATA_HLTV, mjol_dmg),
        ],
    });

    let out = convert_and_validate(demo.build());
    let lina_id = out.snapshots[0]
        .player(SlotId::of::<0>())
        .expect("radiant player")
        .unit
        .expect("lina entity");
    let am_id = out.snapshots[0]
        .player(SlotId::of::<5>())
        .expect("dire player")
        .unit
        .expect("am entity");
    let catalyst_id = dotaoss_core::item_by_key("item_conjurers_catalyst").expect("catalyst id");

    let all_events: Vec<EventKind> = out
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter().cloned())
        .collect();
    assert!(
        all_events.iter().any(|e| matches!(
            e,
            EventKind::Damaged {
                source: Some(s),
                target,
                inflictor: Some(Inflictor::Item(item)),
                ..
            } if *s == lina_id && *target == am_id && *item == catalyst_id
        )),
        "sanity: Conjurer's Catalyst combat-log damage must project; events={all_events:?}"
    );
    assert!(
        all_events.iter().any(|e| matches!(
            e,
            EventKind::Damaged {
                source: Some(s),
                target,
                inflictor: Some(Inflictor::Item(ItemId::MJOLLNIR)),
                ..
            } if *s == lina_id && *target == am_id
        )),
        "sanity: Mjollnir Static Charge combat-log damage must project; events={all_events:?}"
    );

    let procs: Vec<EventKind> = all_events
        .into_iter()
        .filter(|e| matches!(e, EventKind::Proc { .. }))
        .collect();
    assert!(
        procs.contains(&EventKind::Proc {
            inflictor: dotaoss_proto::Inflictor::Item(catalyst_id),
            carrier: Some(lina_id),
            target: Some(am_id),
        }),
        "Conjurer's Catalyst passive blast must emit EventKind::Proc; got {procs:?}"
    );
    assert!(
        procs.contains(&EventKind::Proc {
            inflictor: dotaoss_proto::Inflictor::Item(ItemId::MJOLLNIR),
            carrier: Some(lina_id),
            target: Some(am_id),
        }),
        "Mjollnir Static Charge zap must emit EventKind::Proc; got {procs:?}"
    );
}

#[test]
#[cfg(feature = "viewer")]
fn mjollnir_chain_lightning_bounce_does_not_emit_static_charge_while_real_static_charge_does() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (150.0, 0.0);

    let rad_mjol = demo.give_rad_item(60, 0, "item_mjollnir");
    let dire_mjol = demo.give_dire_item(61, 0, "item_mjollnir");

    let rad_h = Handle::new(10, 1);
    let dire_h = Handle::new(11, 1);
    let static_mod = demo.add_modifier_name("modifier_item_mjollnir_static");

    // Both Lina and Anti-Mage wear Static Charge during the fight.
    let mut rad_static = ModSpec::new(rad_h.raw(), 0, static_mod);
    rad_static.creation_time = 99.0;
    rad_static.duration = 15.0;
    rad_static.caster_handle = Some(rad_h.raw());
    rad_static.ability_handle = Some(rad_mjol);
    demo.modifiers.push(rad_static);

    let mut dire_static = ModSpec::new(dire_h.raw(), 1, static_mod);
    dire_static.creation_time = 99.0;
    dire_static.duration = 15.0;
    dire_static.caster_handle = Some(dire_h.raw());
    dire_static.ability_handle = Some(dire_mjol);
    demo.modifiers.push(dire_static);

    demo.combat_log_names = vec![
        "",
        "npc_dota_hero_lina",
        "npc_dota_hero_antimage",
        "item_mjollnir",
    ];

    // Tick 3002: Lina triggers Mjollnir Chain Lightning against Anti-Mage.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![
            (
                DOTA_UM_PARTICLE_MANAGER,
                encode_particle_create_for_modifiers(
                    80,
                    "particles/items_fx/chain_lightning.vpcf",
                    rad_h.raw(),
                ),
            ),
            (
                DOTA_UM_PARTICLE_MANAGER,
                encode_particle_update_transform(80, 0, 0.0, 0.0, 128.0),
            ),
            (
                DOTA_UM_PARTICLE_MANAGER,
                encode_particle_update_ent(80, 1, dire_h.raw()),
            ),
        ],
    });

    // Tick 3010 (~0.25s later):
    // 1) Lina's Chain Lightning bounces onto Anti-Mage (180 dmg): must NOT emit a Static Charge proc.
    // 2) Lina attacks Anti-Mage (60 physical dmg) and Anti-Mage's real Static Charge zaps Lina (225 dmg): MUST emit a Static Charge proc.
    let lina_chain_bounce = encode_combat_log_damage_ex(
        1,
        2,
        Some(3),
        180,
        2,
        true,
        true,
        false,
        TEAM_RADIANT as u32,
        TEAM_DIRE as u32,
        100.333_33,
    );
    let lina_hit_am = encode_combat_log_damage_ex(
        1,
        2,
        None,
        60,
        1,
        true,
        true,
        false,
        TEAM_RADIANT as u32,
        TEAM_DIRE as u32,
        100.333_33,
    );
    let am_static_zap = encode_combat_log_damage_ex(
        2,
        1,
        Some(3),
        225,
        2,
        true,
        true,
        false,
        TEAM_DIRE as u32,
        TEAM_RADIANT as u32,
        100.333_33,
    );
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3010,
        ops: vec![],
        msgs: vec![
            (DOTA_UM_COMBAT_LOG_DATA_HLTV, lina_chain_bounce),
            (DOTA_UM_COMBAT_LOG_DATA_HLTV, lina_hit_am),
            (DOTA_UM_COMBAT_LOG_DATA_HLTV, am_static_zap),
        ],
    });

    let out = convert_and_validate(demo.build());
    let lina_id = out.snapshots[0]
        .player(SlotId::of::<0>())
        .expect("radiant player")
        .unit
        .expect("lina entity");
    let am_id = out.snapshots[0]
        .player(SlotId::of::<5>())
        .expect("dire player")
        .unit
        .expect("am entity");

    let mjollnir_procs: Vec<(
        u32,
        Option<dotaoss_proto::EntityId>,
        Option<dotaoss_proto::EntityId>,
    )> = out
        .events
        .iter()
        .flat_map(|(tick, evs)| {
            evs.iter().filter_map(move |e| match *e {
                EventKind::Proc {
                    inflictor: Inflictor::Item(ItemId::MJOLLNIR),
                    carrier,
                    target,
                } => Some((*tick, carrier, target)),
                _ => None,
            })
        })
        .collect();

    let lina_procs: Vec<_> = mjollnir_procs
        .iter()
        .filter(|&&(_, carrier, _)| carrier == Some(lina_id))
        .copied()
        .collect();
    assert_eq!(
        lina_procs.len(),
        1,
        "Lina must emit exactly 1 Mjollnir Proc (initial Chain Lightning) and zero false Static Charge procs on the 0.25s bounce; all procs={mjollnir_procs:?}"
    );
    assert!(
        mjollnir_procs
            .iter()
            .any(|&(_, carrier, target)| carrier == Some(am_id) && target == Some(lina_id)),
        "Anti-Mage's real Static Charge reaction after Lina's hit must emit EventKind::Proc; all procs={mjollnir_procs:?}"
    );
}

#[test]
#[cfg(feature = "viewer")]
fn mjollnir_static_charge_pre_mitigation_distinguishes_chain_bounces_allied_creep_and_prefers_attacker()
 {
    // Case A: Lina launches Chain Lightning at tick 3002 (window active for ~93 ticks), then at
    // tick 3010:
    //  - Lina's Chain Lightning bounce deals 135 post-25%-MR damage (180 pre-MR) to Anti-Mage
    //    even after Anti-Mage hits Lina -> must NOT emit a false Static Charge proc.
    //  - At tick 3020 (still within Lina's 93-tick Chain Lightning window!), Static Charge on Lina
    //    zaps a Dire creep first and Anti-Mage second (both 169 post-25%-MR = 225 pre-MR), where
    //    Anti-Mage hit Lina -> MUST emit Static Charge AND prefer Anti-Mage as target!
    {
        let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
        demo.rad_hero.pos = (0.0, 0.0);
        demo.dire_hero.pos = (200.0, 0.0);
        demo.rad_hero.intelligence = 0.0;
        demo.dire_hero.intelligence = 0.0;
        let rad_h = Handle::new(demo.rad_hero.idx, 1);
        let dire_h = Handle::new(demo.dire_hero.idx, 1);
        let mj_h = demo.give_rad_item(40, 0, "item_mjollnir");

        // Dire lane creep beside Anti-Mage with 0% MR (225 pre-MR = 225 post-MR).
        let mut dire_creep = NpcSpec::new(25, CLS_CREEP_LANE, TEAM_DIRE, (180.0, 50.0));
        dire_creep.unit_name_idx = Some(demo.add_unit_name("npc_dota_creep_badguys_melee"));
        dire_creep.entity_name_idx = Some(demo.add_entity_name("npc_dota_creep_badguys_melee"));
        demo.npcs.push(dire_creep);

        let static_mod = demo.add_modifier_name("modifier_item_mjollnir_static");
        let mut m = ModSpec::new(rad_h.raw(), 0, static_mod);
        m.caster_handle = Some(rad_h.raw());
        m.ability_handle = Some(mj_h);
        m.duration = 15.0;
        m.creation_time = 99.0;
        demo.modifiers.push(m);

        demo.combat_log_names = vec![
            "",
            "npc_dota_hero_lina",
            "npc_dota_hero_antimage",
            "item_mjollnir",
            "npc_dota_creep_badguys_melee",
        ];

        // Tick 3002: Lina triggers Chain Lightning on Anti-Mage.
        demo.extra_ticks.push(ExtraTick {
            server_tick: 3002,
            ops: vec![],
            msgs: vec![
                (
                    DOTA_UM_PARTICLE_MANAGER,
                    encode_particle_create(
                        80,
                        "particles/items_fx/chain_lightning.vpcf",
                        rad_h.raw(),
                    ),
                ),
                (
                    DOTA_UM_PARTICLE_MANAGER,
                    encode_particle_update_transform(80, 0, 0.0, 0.0, 0.0),
                ),
                (
                    DOTA_UM_PARTICLE_MANAGER,
                    encode_particle_update_ent(80, 1, dire_h.raw()),
                ),
            ],
        });

        // Tick 3010: Anti-Mage hits Lina, and Lina's Chain Lightning bounces (135 post-25%-MR = 180 pre-MR).
        // Must NOT emit a false Static Charge proc even though Anti-Mage just hit Lina.
        let am_hit_lina = encode_combat_log_damage_ex(
            2,
            1,
            None,
            60,
            1,
            true,
            true,
            false,
            TEAM_DIRE as u32,
            TEAM_RADIANT as u32,
            100.333_33,
        );
        let chain_bounce = encode_combat_log_damage_ex(
            1,
            2,
            Some(3),
            135,
            2,
            true,
            true,
            false,
            TEAM_RADIANT as u32,
            TEAM_DIRE as u32,
            100.333_33,
        );
        demo.extra_ticks.push(ExtraTick {
            server_tick: 3010,
            ops: vec![],
            msgs: vec![
                (DOTA_UM_COMBAT_LOG_DATA_HLTV, am_hit_lina),
                (DOTA_UM_COMBAT_LOG_DATA_HLTV, chain_bounce),
            ],
        });

        // Tick 3020 (still within Lina's 93-tick Chain Lightning window): Anti-Mage hits Lina,
        // and Lina's Static Charge zaps Dire creep first (225 raw / 0% MR) and Anti-Mage second
        // (169 post-25%-MR = 225 pre-MR). Must emit Static Charge preferring Anti-Mage as target!
        let am_hit_lina_2 = encode_combat_log_damage_ex(
            2,
            1,
            None,
            60,
            1,
            true,
            true,
            false,
            TEAM_DIRE as u32,
            TEAM_RADIANT as u32,
            100.666_67,
        );
        let zap_creep = encode_combat_log_damage_ex(
            1,
            4,
            Some(3),
            225,
            2,
            true,
            false,
            false,
            TEAM_RADIANT as u32,
            TEAM_DIRE as u32,
            100.666_67,
        );
        let zap_am = encode_combat_log_damage_ex(
            1,
            2,
            Some(3),
            169,
            2,
            true,
            true,
            false,
            TEAM_RADIANT as u32,
            TEAM_DIRE as u32,
            100.666_67,
        );
        demo.extra_ticks.push(ExtraTick {
            server_tick: 3020,
            ops: vec![],
            msgs: vec![
                (DOTA_UM_COMBAT_LOG_DATA_HLTV, am_hit_lina_2),
                (DOTA_UM_COMBAT_LOG_DATA_HLTV, zap_creep),
                (DOTA_UM_COMBAT_LOG_DATA_HLTV, zap_am),
            ],
        });

        let out = convert_and_validate(demo.build());
        let lina_id = out.snapshots[0]
            .player(SlotId::of::<0>())
            .expect("radiant player")
            .unit
            .expect("lina");
        let am_id = out.snapshots[0]
            .player(SlotId::of::<5>())
            .expect("dire player")
            .unit
            .expect("am");
        let procs: Vec<(
            u32,
            Option<dotaoss_proto::EntityId>,
            Option<dotaoss_proto::EntityId>,
        )> = out
            .events
            .iter()
            .flat_map(|(tick, evs)| {
                evs.iter().filter_map(move |e| match *e {
                    EventKind::Proc {
                        inflictor: Inflictor::Item(ItemId::MJOLLNIR),
                        carrier,
                        target,
                    } => Some((*tick, carrier, target)),
                    _ => None,
                })
            })
            .collect();

        assert!(
            !procs.iter().any(|&(t, _, _)| t == 3010),
            "180-damage Chain Lightning bounce at tick 3010 must not emit a Static Charge proc; procs={procs:?}"
        );
        assert_eq!(
            procs
                .iter()
                .filter(|&&(t, c, _)| t == 3020 && c == Some(lina_id))
                .copied()
                .collect::<Vec<_>>(),
            vec![(3020, Some(lina_id), Some(am_id))],
            "Static Charge during active Chain Lightning window must emit and prefer the attacker (Anti-Mage) over an earlier zapped creep; procs={procs:?}"
        );
    }

    // Case B: Static Charge placed on an allied lane creep with NO combat-log hit recorded on
    // the creep must still emit from its 225 pre-mitigation damage (169 post-25%-MR on AM).
    {
        let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
        demo.rad_hero.pos = (0.0, 0.0);
        demo.dire_hero.pos = (200.0, 0.0);
        demo.dire_hero.intelligence = 0.0;
        let rad_h = Handle::new(demo.rad_hero.idx, 1);
        let mj_h = demo.give_rad_item(40, 0, "item_mjollnir");

        let mut rad_creep = NpcSpec::new(26, CLS_CREEP_LANE, TEAM_RADIANT, (150.0, 0.0));
        rad_creep.unit_name_idx = Some(demo.add_unit_name("npc_dota_creep_goodguys_melee"));
        rad_creep.entity_name_idx = Some(demo.add_entity_name("npc_dota_creep_goodguys_melee"));
        demo.npcs.push(rad_creep);
        let creep_h = Handle::new(26, 1);

        let static_mod = demo.add_modifier_name("modifier_item_mjollnir_static");
        let mut m = ModSpec::new(creep_h.raw(), 0, static_mod);
        m.caster_handle = Some(rad_h.raw());
        m.ability_handle = Some(mj_h);
        m.duration = 15.0;
        m.creation_time = 99.0;
        demo.modifiers.push(m);

        demo.combat_log_names = vec![
            "",
            "npc_dota_hero_lina",
            "npc_dota_hero_antimage",
            "item_mjollnir",
        ];
        // No hit on rad_creep precedes this 225 pre-MR (169 post-25%-MR) zap from Lina's Static Charge.
        let zap_am = encode_combat_log_damage_ex(
            1,
            2,
            Some(3),
            169,
            2,
            true,
            true,
            false,
            TEAM_RADIANT as u32,
            TEAM_DIRE as u32,
            100.1,
        );
        demo.extra_ticks.push(ExtraTick {
            server_tick: 3003,
            ops: vec![],
            msgs: vec![(DOTA_UM_COMBAT_LOG_DATA_HLTV, zap_am)],
        });

        let out = convert_and_validate(demo.build());
        let am_id = out.snapshots[0]
            .player(SlotId::of::<5>())
            .expect("dire player")
            .unit
            .expect("am");
        let creep_id = out.snapshots[0]
            .units
            .iter()
            .find(|u| u.id.index() == 26)
            .expect("radiant creep")
            .id;
        let procs: Vec<_> = out
            .events
            .iter()
            .flat_map(|(_, evs)| evs.iter())
            .filter_map(|e| match *e {
                EventKind::Proc {
                    inflictor: Inflictor::Item(ItemId::MJOLLNIR),
                    carrier,
                    target,
                } => Some((carrier, target)),
                _ => None,
            })
            .collect();
        assert_eq!(
            procs,
            vec![(Some(creep_id), Some(am_id))],
            "Static Charge on allied creep with no recorded hit must still emit from 225 pre-MR damage; procs={procs:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// DC-226: Bounty Rune gold stays locked at the rune's spawn tick
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: tick_passes computes RuneView::gold from current dotaoss_tick instead of spawn tick, mutating untouched Bounty Rune gold across 4-minute intervals"]
fn bounty_rune_gold_stays_locked_at_spawn_tick() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
    // Align server_tick 3000 (100.0s) with the exact 0:00 horn (dotaoss_tick 2700).
    demo.base_server_tick = 3000;
    demo.game_start_time = 100.0;
    demo.rad_hero.pos = (0.0, 0.0);
    // Spawn a Bounty Rune (type 5) at horn 0:00 (gold = 40).
    demo.runes.push((40, (50.0, 0.0), 5));
    // Advance past the 4:00 interval (241 seconds = 7230 ticks) while the same rune sits untouched.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3000 + 241 * 30,
        ops: vec![],
        msgs: vec![],
    });

    let out = convert_and_validate(demo.build());
    assert!(
        out.snapshots.len() >= 2,
        "sanity: expected at least 2 snapshots"
    );
    let snap0 = &out.snapshots[0];
    let snap_late = out.snapshots.last().expect("late snapshot");
    let rune0 = snap0
        .runes
        .iter()
        .find(|r| r.id.index() == 40)
        .expect("sanity: Bounty Rune must project at horn");
    assert_eq!(rune0.kind, RuneKind::Bounty);
    assert_eq!(
        rune0.gold,
        Some(40),
        "sanity: 0:00 Bounty Rune starts at 40 gold (tick={})",
        snap0.tick.index()
    );
    assert!(
        snap_late.tick.index() >= 2700 + 240 * 30,
        "sanity: late snapshot must be past 4:00 (tick={})",
        snap_late.tick.index()
    );
    let rune_late = snap_late
        .runes
        .iter()
        .find(|r| r.id == rune0.id)
        .expect("sanity: same Bounty Rune must still stand at 4:01");
    assert_eq!(
        rune_late.gold,
        Some(40),
        "untouched 0:00 Bounty Rune gold must stay locked at 40 past 4:00 (matching dotaoss_world), got {:?}",
        rune_late.gold
    );
}

// ---------------------------------------------------------------------------
// DC-227: Duplicate Scan orders in one tick cannot exceed available charges
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: step_scans reuses charge_available across every RADAR order in drain_scans(), spawning multiple active radars from a single Scan charge"]
fn duplicate_scan_orders_in_one_tick_respect_charge_count() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
    // Radiant starts with exactly 1 Scan charge (`m_iGoodRadarCharges` = field [0, 11]).
    demo.extra_gr_fields.push((vec![0, 11], Val::I32(1)));
    // On tick 3002, Radiant spends its sole charge (1 -> 0) while two RADAR orders arrive.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(1, vec![(&[0, 11], Val::I32(0))])],
        msgs: vec![
            (
                DOTA_UM_SPECTATOR_UNIT_ORDERS,
                encode_order_radar(5, 500.0, 500.0),
            ),
            (
                DOTA_UM_SPECTATOR_UNIT_ORDERS,
                encode_order_radar(5, -500.0, -500.0),
            ),
        ],
    });

    let out = convert_and_validate(demo.build());
    let scan0 = out.snapshots[0]
        .scans
        .iter()
        .find(|s| s.team == Team::Radiant)
        .expect("sanity: Radiant ScanView on tick 0");
    assert_eq!(scan0.charges, 1, "sanity: Radiant starts with 1 charge");
    assert!(scan0.radars.is_empty(), "sanity: no active radar on tick 0");

    let scan1 = out.snapshots[1]
        .scans
        .iter()
        .find(|s| s.team == Team::Radiant)
        .expect("sanity: Radiant ScanView on tick 1");
    assert_eq!(
        scan1.charges, 0,
        "sanity: Radiant charge dropped to 0 on tick 1"
    );
    assert!(
        !scan1.radars.is_empty(),
        "sanity: spending 1 Scan charge must create an active radar"
    );
    assert_eq!(
        scan1.radars.len(),
        1,
        "spending a single Scan charge must not spawn {} radars from duplicate RADAR orders",
        scan1.radars.len()
    );
}

// ---------------------------------------------------------------------------
// DC-228: Completed teleport with UNIT_TELEPORTED combat log does not double-emit
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: diff_teleports and combat_log::UNIT_TELEPORTED both push EventKind::Teleported without deduplication, double-emitting one teleport"]
fn completed_teleport_with_combat_log_emits_single_teleported_event() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
    demo.rad_hero.pos = (-3000.0, -3000.0);
    let tower_name = demo.add_unit_name("npc_dota_goodguys_tower1_mid");
    let mut tower = NpcSpec::new(20, CLS_TOWER, TEAM_RADIANT, (0.0, 0.0));
    tower.unit_name_idx = Some(tower_name);
    demo.npcs.push(tower);

    let tp_mod = demo.add_modifier_name("modifier_teleporting");
    let rad_h = Handle::new(10, 1).raw();
    let tower_h = Handle::new(20, 1).raw();
    let mut tp = ModSpec::new(rad_h, 0, tp_mod);
    tp.creation_time = 98.0;
    tp.duration = 3.0;
    tp.caster_handle = Some(rad_h);
    tp.v_end = Some((0.0, 0.0, 128.0));
    tp.custom_entity = Some(tower_h);
    demo.modifiers.push(tp);

    demo.combat_log_names = vec!["", "npc_dota_hero_lina"];
    let removed = encode_modifier_removed(rad_h, 0, 1);
    let cl_teleported = pb_msg(&[
        pb_varint(1, 41), // DOTA_COMBATLOG_UNIT_TELEPORTED
        pb_varint(2, 1),  // target_name = npc_dota_hero_lina
        pb_varint(4, 1),  // attacker_name = npc_dota_hero_lina
        pb_f32(15, 100.066_67),
        pb_f32(24, 100.066_67),
    ]);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(10, {
            let (cx, cy, vx, vy) = s2_pos(50.0, 0.0);
            vec![
                (&[0, 0], Val::U32(cx)),
                (&[0, 1], Val::U32(cy)),
                (&[0, 2], Val::F32(vx)),
                (&[0, 3], Val::F32(vy)),
            ]
        })],
        msgs: vec![
            (
                SVC_UPDATE_STRING_TABLE,
                update_string_table(ST_ACTIVE_MODIFIERS, &[(0, "0", Some(&removed))]),
            ),
            (DOTA_UM_COMBAT_LOG_DATA_HLTV, cl_teleported),
        ],
    });

    let out = convert_and_validate(demo.build());
    assert!(
        out.snapshots[0]
            .teleports
            .iter()
            .any(|t| t.slot == SlotId::of::<0>()),
        "sanity: active TeleportView must project on tick 0"
    );
    assert!(
        out.snapshots[1].teleports.is_empty(),
        "sanity: TeleportView must clear on tick 1 after landing"
    );
    let tp_events: Vec<&EventKind> = out
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .filter(|ev| {
            matches!(
                ev,
                EventKind::Teleported {
                    slot,
                    landed: true
                } if *slot == SlotId::of::<0>()
            )
        })
        .collect();
    assert!(
        !tp_events.is_empty(),
        "sanity: completed teleport must emit EventKind::Teleported"
    );
    assert_eq!(
        tp_events.len(),
        1,
        "one completed teleport must emit exactly one EventKind::Teleported, got {tp_events:?}"
    );
}

// ---------------------------------------------------------------------------
// DC-229: CAST_TOGGLE_AUTO / CAST_TOGGLE_ALT on passive or targeted items is ignored
// ---------------------------------------------------------------------------

#[test]
fn cast_toggle_auto_on_passive_or_targeted_item_is_ignored() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
    demo.give_rad_item(60, 0, "item_greater_crit");
    demo.give_rad_item(61, 1, "item_blink");

    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![
            (
                DOTA_UM_SPECTATOR_UNIT_ORDERS,
                encode_order_cast_toggle_auto(5, 10, 60),
            ),
            (
                DOTA_UM_SPECTATOR_UNIT_ORDERS,
                encode_order_cast_toggle_alt(5, 10, 61),
            ),
        ],
    });

    let out = convert_and_validate(demo.build());
    let lina = out.snapshots[0]
        .units
        .iter()
        .find(|u| u.owner == Some(SlotId::of::<0>()) && u.hero.is_some())
        .expect("sanity: Lina present");
    let slot0 = lina.items[0].expect("sanity: Daedalus in slot 0");
    let slot1 = lina.items[1].expect("sanity: Blink in slot 1");
    assert_eq!(slot0.id, ItemId::DAEDALUS);
    assert_eq!(slot0.aim, None, "sanity: Daedalus is passive (aim=None)");
    let blink_id = dotaoss_core::item_by_key("item_blink").expect("blink id");
    assert_eq!(slot1.id, blink_id);
    assert_eq!(
        slot1.aim,
        Some(Aim::Point),
        "sanity: Blink requires Aim::Point"
    );

    let illegal_uses: Vec<_> = out
        .orders
        .iter()
        .filter(|so| {
            so.slot == SlotId::of::<0>()
                && matches!(
                    so.order,
                    RecordedOrder::Unit {
                        order: Order::Use {
                            slot,
                            target: Target::None,
                        },
                        ..
                    } if slot == ItemSlot::of::<0>() || slot == ItemSlot::of::<1>()
                )
        })
        .collect();
    assert!(
        illegal_uses.is_empty(),
        "CAST_TOGGLE_AUTO/ALT on passive or point-targeted items must be ignored, not emitted as Order::Use(Target::None): {illegal_uses:?}"
    );
}

// ---------------------------------------------------------------------------
// DC-230: Dead hero Kit does not keep stale pre-death Arcane Rune mana rate
// ---------------------------------------------------------------------------

#[test]
fn dead_hero_kit_does_not_keep_stale_pre_death_arcane_rune_mana_rate() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
    demo.give_rad_ability(50, "lina_dragon_slave", 1);
    let rad_h = Handle::new(10, 1).raw();
    let arcane_mod = demo.add_modifier_name("modifier_rune_arcane");
    let mut m_arcane = ModSpec::new(rad_h, 0, arcane_mod);
    m_arcane.creation_time = 99.0;
    m_arcane.duration = 50.0;
    m_arcane.caster_handle = Some(rad_h);
    demo.modifiers.push(m_arcane);

    let removed = encode_modifier_removed(rad_h, 0, 1);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![
            // Radiant Lina dies and Arcane Rune is dispelled on death.
            DeltaEnt::Update(
                10,
                vec![
                    (&[5], Val::I32(2)),      // m_lifeState = dead
                    (&[6], Val::I32(0)),      // m_iHealth = 0
                    (&[20], Val::F32(130.0)), // m_flRespawnTime
                ],
            ),
            DeltaEnt::Update(2, vec![(&[1, 0, 4], Val::I32(30))]), // m_iRespawnSeconds = 30
        ],
        msgs: vec![(
            SVC_UPDATE_STRING_TABLE,
            update_string_table(ST_ACTIVE_MODIFIERS, &[(0, "0", Some(&removed))]),
        )],
    });

    let out = convert_and_validate(demo.build());
    let lina0 = out.snapshots[0]
        .units
        .iter()
        .find(|u| u.owner == Some(SlotId::of::<0>()) && u.hero.is_some())
        .expect("sanity: Lina alive on tick 0");
    assert!(
        lina0.effects.iter().any(|e| e.id == EffectId::RUNE_ARCANE),
        "sanity: Arcane Rune active on tick 0"
    );
    let ds0 = lina0
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::DRAGON_SLAVE)
        .expect("sanity: Dragon Slave present on tick 0");
    let base_cost = dotaoss_core::ability_mana_cost(AbilityId::DRAGON_SLAVE, 1);
    assert!(
        base_cost > 0,
        "sanity: Dragon Slave L1 has positive mana cost"
    );
    let discounted_cost = dotaoss_core::cost_after(base_cost, 7000);
    assert_eq!(
        ds0.mana_cost(),
        Some(discounted_cost),
        "sanity: alive Dragon Slave with Arcane Rune costs {discounted_cost} (30% off {base_cost})"
    );

    let player1 = out.snapshots[1]
        .player(SlotId::of::<0>())
        .expect("sanity: Radiant player on tick 1");
    assert!(
        player1.respawn_left.count() > 0,
        "sanity: Lina must be dead on tick 1"
    );
    let kit1 = player1
        .kit()
        .expect("sanity: dead hero must project PlayerView::kit");
    let ds1 = kit1
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::DRAGON_SLAVE)
        .expect("sanity: Dragon Slave present in dead hero kit");
    assert_eq!(
        ds1.mana_cost(),
        Some(base_cost),
        "dead hero Kit must reflect nominal {base_cost} mana cost after Arcane Rune dispels on death, got {:?}",
        ds1.mana_cost()
    );
}

// ---------------------------------------------------------------------------
// DC-231: Unambiguous Crystalys critical hit emits EventKind::ItemProc
// ---------------------------------------------------------------------------

#[test]
#[cfg(feature = "viewer")]
fn crystalys_unambiguous_critical_hit_emits_item_proc() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
    demo.give_rad_item(60, 0, "item_lesser_crit");
    demo.combat_log_names = vec!["", "npc_dota_hero_lina", "npc_dota_hero_antimage"];

    let crit_marker = pb_msg(&[
        pb_varint(1, 39), // DOTA_COMBATLOG_CRITICAL_DAMAGE
        pb_varint(2, 2),  // target_name = antimage
        pb_varint(4, 1),  // attacker_name = lina
        pb_varint(8, 1),  // is_attacker_hero
        pb_varint(10, 1), // is_target_hero
        pb_varint(13, 260),
        pb_i32(14, 1000), // pre-hit health
        pb_f32(15, 100.066_67),
        pb_f32(24, 100.066_67),
        pb_i32(28, TEAM_RADIANT),
        pb_i32(29, TEAM_DIRE),
        pb_i32(51, 1), // attack damage_category
    ]);
    let dmg = pb_msg(&[
        pb_varint(1, 0),  // DOTA_COMBATLOG_DAMAGE
        pb_varint(2, 2),  // target_name = antimage
        pb_varint(4, 1),  // attacker_name = lina
        pb_varint(8, 1),  // is_attacker_hero
        pb_varint(10, 1), // is_target_hero
        pb_varint(13, 200),
        pb_i32(14, 800), // post-hit health (800 + 200 = 1000)
        pb_f32(15, 100.066_67),
        pb_f32(24, 100.066_67),
        pb_i32(28, TEAM_RADIANT),
        pb_i32(29, TEAM_DIRE),
        pb_i32(49, 1), // Physical
        pb_i32(51, 1), // attack damage_category
    ]);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![
            (DOTA_UM_COMBAT_LOG_DATA_HLTV, crit_marker),
            (DOTA_UM_COMBAT_LOG_DATA_HLTV, dmg),
        ],
    });

    let out = convert_and_validate(demo.build());
    let lina = out.snapshots[0]
        .units
        .iter()
        .find(|u| u.owner == Some(SlotId::of::<0>()) && u.hero.is_some())
        .expect("sanity: Lina present");
    assert_eq!(
        lina.items[0].map(|i| i.id),
        Some(ItemId::CRYSTALYS),
        "sanity: Lina holds Crystalys in slot 0"
    );
    let am_id = out.snapshots[0]
        .player(SlotId::of::<5>())
        .expect("sanity: Dire player")
        .unit
        .expect("sanity: Anti-Mage entity");

    let all_events: Vec<EventKind> = out
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter().cloned())
        .collect();
    assert!(
        all_events.iter().any(|e| matches!(
            e,
            EventKind::Damaged {
                source: Some(s),
                target,
                critical: true,
                ..
            } if *s == lina.id && *target == am_id
        )),
        "sanity: Crystalys attack must project as Damaged(critical=true); events={all_events:?}"
    );
    let procs: Vec<EventKind> = all_events
        .into_iter()
        .filter(|e| matches!(e, EventKind::Proc { .. }))
        .collect();
    assert!(
        procs.contains(&EventKind::Proc {
            inflictor: dotaoss_proto::Inflictor::Item(ItemId::CRYSTALYS),
            carrier: Some(lina.id),
            target: Some(am_id),
        }),
        "unambiguous Crystalys critical hit by hero with no crit abilities must emit EventKind::Proc; got {procs:?}"
    );
}
