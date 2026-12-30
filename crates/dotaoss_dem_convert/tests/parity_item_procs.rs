//! Passive item triggers disclosed by Source replay messages.

#![expect(clippy::unwrap_used, reason = "integration test helpers")]

mod parity_support;

use dotadem::Handle;
use dotadem::kinds::{base_game_events, dota_user_messages, particle_messages};
use dotadem::name_hash::{resource_id, soundevent_hash};
use dotaoss_proto::{EffectId, EntityId, EventKind, ItemId, SlotId};
use parity_support::*;

const SPHERE_BLOCK_PARTICLE: &str = "particles/items_fx/immunity_sphere.vpcf";
const IMPACT_GAME_TIME: f32 = 100.066_666;

fn particle_message(kind: i32, index: i32, field: u32, body: &[u8]) -> (u32, Vec<u8>) {
    (
        dota_user_messages::PARTICLE_MANAGER,
        pb_msg(&[pb_i32(1, kind), pb_i32(2, index), pb_bytes(field, body)]),
    )
}

fn create_particle(index: i32, path: &str, attached: Handle) -> (u32, Vec<u8>) {
    let body = pb_msg(&[
        pb_fixed64(1, resource_id(path)),
        pb_i32(2, 2),
        pb_varint(3, u64::from(attached.raw())),
    ]);
    particle_message(particle_messages::CREATE, index, 4, &body)
}

fn sphere_block_sound() -> (u32, Vec<u8>) {
    (
        base_game_events::SOS_START_SOUND_EVENT,
        pb_msg(&[
            pb_i32(1, 91),
            pb_fixed32(2, soundevent_hash("DOTA_Item.LinkensSphere.Activate")),
            pb_i32(3, 10),
        ]),
    )
}

fn sphere_block(carries_sphere: bool) -> DecodedReplay {
    let mut demo = SyntheticMatch::new(CLS_HERO_LINA, CLS_HERO_ANTIMAGE);
    let mut ops = Vec::new();
    if carries_sphere {
        let name = demo.add_entity_name("item_sphere");
        demo.items.push(ItemSpec::new(20, name, 0));
        demo.rad_hero.items.push((0, Handle::new(20, 1).raw()));
        ops.push(DeltaEnt::Update(20, vec![(&[2], Val::F32(14.0))]));
    }
    let block = create_particle(80, SPHERE_BLOCK_PARTICLE, Handle::new(10, 1));
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops,
        msgs: vec![block],
    });
    convert_and_validate(demo.build())
}

fn sphere_procs(replay: &DecodedReplay) -> Vec<(Option<EntityId>, Option<EntityId>)> {
    replay
        .events
        .iter()
        .flat_map(|(_, events)| events)
        .filter_map(|event| match *event {
            EventKind::Proc {
                inflictor: dotaoss_proto::Inflictor::Item(ItemId::LINKENS_SPHERE),
                carrier,
                target,
            } => Some((carrier, target)),
            _ => None,
        })
        .collect()
}

#[test]
fn passive_linkens_block_emits_one_item_proc_for_its_carrier() {
    let replay = sphere_block(true);
    let owner = replay.snapshots[0]
        .player(SlotId::of::<0>())
        .unwrap()
        .unit
        .unwrap();
    let item = |index: usize| {
        replay.snapshots[index].unit(owner).unwrap().items[0]
            .as_ref()
            .unwrap()
    };
    assert_eq!(item(0).id, ItemId::LINKENS_SPHERE);
    assert_eq!(item(0).cooldown_left(), dotaoss_proto::Ticks::ZERO);
    assert!(item(1).cooldown_left().count() > 0);
    assert_eq!(sphere_procs(&replay), [(Some(owner), None)]);
}

#[test]
fn transferred_linkens_block_names_the_protected_hero() {
    assert_transferred_linkens_block(
        vec![create_particle(
            80,
            SPHERE_BLOCK_PARTICLE,
            Handle::new(10, 1),
        )],
        false,
    );
}

#[test]
fn transferred_linkens_block_can_be_reported_by_sound() {
    assert_transferred_linkens_block(vec![sphere_block_sound()], false);
}

#[test]
fn paired_linkens_sound_and_particle_report_one_block() {
    assert_transferred_linkens_block(
        vec![
            sphere_block_sound(),
            create_particle(80, SPHERE_BLOCK_PARTICLE, Handle::new(10, 1)),
        ],
        false,
    );
}

#[test]
fn a_transferred_linkens_cue_survives_a_delayed_shield_removal() {
    assert_transferred_linkens_block(vec![sphere_block_sound()], true);
}

fn assert_transferred_linkens_block(mut msgs: Vec<(u32, Vec<u8>)>, delayed_removal: bool) {
    let mut demo = SyntheticMatch::new(CLS_HERO_LINA, CLS_HERO_ANTIMAGE);
    let recipient = Handle::new(10, 1);
    let name = demo.add_modifier_name("modifier_item_sphere_target");
    demo.modifiers.push(ModSpec {
        parent_handle: recipient.raw(),
        index: 0,
        serial_num: 1,
        modifier_class: name,
        ability_level: 1,
        creation_time: 99.0,
        duration: 14.0,
        caster_handle: None,
        ability_handle: None,
    });
    let removal = (
        SVC_UPDATE_STRING_TABLE,
        update_string_table(ST_ACTIVE_MODIFIERS, &[(0, "0", None)]),
    );
    if !delayed_removal {
        msgs.push(removal.clone());
    }
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs,
    });
    if delayed_removal {
        demo.extra_ticks.push(ExtraTick {
            server_tick: 3004,
            ops: vec![],
            msgs: vec![removal],
        });
    }
    let replay = convert_and_validate(demo.build());
    let hero = replay.snapshots[0]
        .player(SlotId::of::<0>())
        .unwrap()
        .unit
        .unwrap();
    let has_block = |index: usize| {
        replay.snapshots[index]
            .unit(hero)
            .unwrap()
            .effects
            .iter()
            .any(|effect| effect.id == EffectId::SPHERE_TARGET)
    };
    assert!(has_block(0));
    assert_eq!(has_block(1), delayed_removal);
    if delayed_removal {
        assert!(!has_block(2));
    }
    assert_eq!(sphere_procs(&replay), [(Some(hero), None)]);
}

#[test]
fn spell_block_particle_alone_does_not_identify_linkens_sphere() {
    let replay = sphere_block(false);

    assert!(sphere_procs(&replay).is_empty());
}

fn chain_link(index: i32, start: f32, target: Handle) -> Vec<(u32, Vec<u8>)> {
    let carrier = Handle::new(10, 1);
    let create = pb_msg(&[
        pb_fixed64(1, resource_id("particles/items_fx/chain_lightning.vpcf")),
        pb_i32(2, 2),
        pb_varint(4, u64::from(carrier.raw())),
    ]);
    let at = pb_msg(&[pb_f32(1, start), pb_f32(2, 0.0)]);
    let origin = pb_msg(&[pb_i32(1, 0), pb_bytes(2, &at)]);
    let end = pb_msg(&[pb_i32(1, 1), pb_varint(2, u64::from(target.raw()))]);
    vec![
        particle_message(particle_messages::CREATE, index, 4, &create),
        particle_message(particle_messages::UPDATE_TRANSFORM, index, 30, &origin),
        particle_message(particle_messages::UPDATE_ENT, index, 12, &end),
    ]
}

fn recorded_chain(
    item: Option<&'static str>,
    carrier_motion: Option<(f32, f32)>,
) -> Vec<(ItemId, u32, u32)> {
    let mut demo = SyntheticMatch::new(CLS_HERO_LINA, CLS_HERO_ANTIMAGE);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.rad_hero.move_speed = 500;
    demo.dire_hero.pos = (400.0, 0.0);
    demo.npcs
        .push(NpcSpec::new(15, CLS_CREEP_LANE, TEAM_DIRE, (500.0, 0.0)));
    if let Some(item) = item {
        let name = demo.add_entity_name(item);
        demo.items.push(ItemSpec::new(20, name, 0));
        demo.rad_hero.items.push((0, Handle::new(20, 1).raw()));
    }
    let first_origin = carrier_motion.map_or(0.0, |(origin, _)| origin);
    for (server_tick, index, start, target) in [(3002, 80, first_origin, 11), (3010, 81, 400.0, 15)]
    {
        let mut msgs = chain_link(index, start, Handle::new(target, 1));
        if index == 80
            && let Some((_, sampled_endpoint)) = carrier_motion
        {
            let mut fields = pos_updates(sampled_endpoint, 0.0);
            fields.push((HERO_MOVE_SPEED, Val::I32(310)));
            msgs.push((SVC_PACKET_ENTITIES, update_entity_packet(10, &fields)));
        }
        demo.extra_ticks.push(ExtraTick {
            server_tick,
            ops: vec![],
            msgs,
        });
    }
    let replay = convert_and_validate(demo.build());

    replay
        .events
        .iter()
        .flat_map(|(_, events)| events)
        .filter_map(|event| match *event {
            EventKind::Proc {
                inflictor: dotaoss_proto::Inflictor::Item(item),
                carrier: Some(carrier),
                target: Some(target),
            } => Some((item, carrier.index(), target.index())),
            _ => None,
        })
        .collect()
}

#[test]
fn maelstrom_chain_emits_the_trigger_and_omits_bounces() {
    assert_eq!(
        recorded_chain(Some("item_maelstrom"), None),
        [(ItemId::MAELSTROM, 10, 11)]
    );
}

#[test]
fn mjollnir_chain_uses_the_carried_item() {
    assert_eq!(
        recorded_chain(Some("item_mjollnir"), None),
        [(ItemId::MJOLLNIR, 10, 11)]
    );
}

#[test]
fn a_chain_particle_without_a_known_chain_item_omits_the_item_proc() {
    assert!(recorded_chain(None, None).is_empty());
}

#[test]
fn a_chain_start_between_carrier_positions_emits_the_trigger() {
    assert_eq!(
        recorded_chain(Some("item_maelstrom"), Some((8.0, 16.0))),
        [(ItemId::MAELSTROM, 10, 11)]
    );
}

#[test]
fn a_chain_start_during_a_carrier_speed_change_emits_the_trigger() {
    assert_eq!(
        recorded_chain(Some("item_maelstrom"), Some((15.0, 30.0))),
        [(ItemId::MAELSTROM, 10, 11)]
    );
}

#[test]
fn a_chain_link_across_a_carrier_relocation_omits_the_item_proc() {
    assert!(recorded_chain(Some("item_maelstrom"), Some((1000.0, 2000.0))).is_empty());
}

fn modifier_trigger(
    item_key: &'static str,
    modifier_key: &'static str,
    on_self: bool,
) -> DecodedReplay {
    let mut demo = SyntheticMatch::new(CLS_HERO_LINA, CLS_HERO_ANTIMAGE);
    let item = demo.add_entity_name(item_key);
    demo.items.push(ItemSpec::new(20, item, 0));
    demo.rad_hero.items.push((0, Handle::new(20, 1).raw()));
    let class = demo.add_modifier_name(modifier_key);
    let parent = Handle::new(if on_self { 10 } else { 11 }, 1);
    let modifier = ModSpec {
        parent_handle: parent.raw(),
        index: 6,
        serial_num: 1,
        modifier_class: class,
        ability_level: 1,
        creation_time: IMPACT_GAME_TIME,
        duration: 1.2,
        caster_handle: Some(Handle::new(10, 1).raw()),
        ability_handle: Some(Handle::new(20, 1).raw()),
    };
    let report = (
        SVC_UPDATE_STRING_TABLE,
        update_string_table(ST_ACTIVE_MODIFIERS, &[(0, "0", Some(&modifier.encode()))]),
    );
    for server_tick in [3002, 3004] {
        demo.extra_ticks.push(ExtraTick {
            server_tick,
            ops: Vec::new(),
            msgs: vec![report.clone()],
        });
    }
    convert_and_validate(demo.build())
}

fn item_procs(replay: &DecodedReplay) -> Vec<(ItemId, Option<EntityId>, Option<EntityId>)> {
    replay
        .events
        .iter()
        .flat_map(|(_, events)| events)
        .filter_map(|event| match *event {
            EventKind::Proc {
                inflictor: dotaoss_proto::Inflictor::Item(item),
                carrier,
                target,
            } => Some((item, carrier, target)),
            _ => None,
        })
        .collect()
}

fn replay_body(replay: &DecodedReplay, team: dotaoss_proto::Team) -> EntityId {
    replay.snapshots[0]
        .players
        .iter()
        .find(|player| player.team == team)
        .unwrap()
        .unit
        .unwrap()
}

#[test]
fn basher_modifier_uses_the_exact_item_and_bodies_once() {
    let replay = modifier_trigger("item_basher", "modifier_bashed", false);
    assert_eq!(
        item_procs(&replay),
        [(
            ItemId::SKULL_BASHER,
            Some(replay_body(&replay, dotaoss_proto::Team::Radiant)),
            Some(replay_body(&replay, dotaoss_proto::Team::Dire)),
        )]
    );
}

#[test]
fn abyssal_passive_bash_is_attributed_to_its_own_item() {
    let replay = modifier_trigger("item_abyssal_blade", "modifier_bashed", false);
    assert_eq!(
        item_procs(&replay),
        [(
            dotaoss_core::item_by_key("item_abyssal_blade").unwrap(),
            Some(replay_body(&replay, dotaoss_proto::Team::Radiant)),
            Some(replay_body(&replay, dotaoss_proto::Team::Dire)),
        )]
    );
}

#[test]
fn aeon_protection_starts_one_reactive_item_proc() {
    let replay = modifier_trigger("item_aeon_disk", "modifier_item_aeon_disk_buff", true);
    assert_eq!(
        item_procs(&replay),
        [(
            ItemId::AEON_DISK,
            Some(replay_body(&replay, dotaoss_proto::Team::Radiant)),
            None,
        )]
    );
}

#[test]
fn permanent_aeon_modifier_does_not_announce_a_trigger() {
    let replay = modifier_trigger("item_aeon_disk", "modifier_item_aeon_disk", true);
    assert!(item_procs(&replay).is_empty());
}

#[test]
fn active_abyssal_stun_does_not_announce_a_passive_bash() {
    let replay = modifier_trigger(
        "item_abyssal_blade",
        "modifier_item_abyssal_blade_stun",
        false,
    );
    assert!(item_procs(&replay).is_empty());
}

fn critical_sound(guid: i32) -> (u32, Vec<u8>) {
    (
        base_game_events::SOS_START_SOUND_EVENT,
        pb_msg(&[
            pb_i32(1, guid),
            pb_fixed32(2, soundevent_hash("DOTA_Item.Daedelus.Crit")),
            pb_i32(3, 11),
        ]),
    )
}

fn critical_item_replay(
    item: Option<&'static str>,
    delayed_cue: bool,
    marker: bool,
    damage_category: i32,
) -> DecodedReplay {
    let mut demo = SyntheticMatch::new(CLS_HERO_LINA, CLS_HERO_ANTIMAGE);
    if let Some(item_key) = item {
        let item = demo.add_entity_name(item_key);
        demo.items.push(ItemSpec::new(20, item, 0));
        demo.rad_hero.items.push((0, Handle::new(20, 1).raw()));
    }
    demo.add_combat_log_name("");
    let source = demo.add_combat_log_name("npc_dota_hero_lina");
    let target = demo.add_combat_log_name("npc_dota_hero_antimage");
    let combat = |kind, health, value| {
        (
            DOTA_UM_COMBAT_LOG_DATA_HLTV,
            pb_msg(&[
                pb_i32(1, kind),
                pb_varint(2, u64::from(target)),
                pb_varint(4, u64::from(source)),
                pb_varint(8, 1),
                pb_varint(10, 1),
                pb_varint(13, value),
                pb_i32(14, health),
                pb_f32(24, IMPACT_GAME_TIME),
                pb_i32(28, TEAM_RADIANT),
                pb_i32(29, TEAM_DIRE),
                pb_i32(51, damage_category),
            ]),
        )
    };
    let mut msgs = Vec::new();
    if marker {
        msgs.push(combat(
            dotadem::kinds::combat_log::CRITICAL_DAMAGE,
            1000,
            260,
        ));
    }
    msgs.push(combat(dotadem::kinds::combat_log::DAMAGE, 800, 200));
    let cue = critical_sound(921);
    if !delayed_cue {
        msgs.push(cue.clone());
    }
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: Vec::new(),
        msgs,
    });
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3004,
        ops: Vec::new(),
        msgs: vec![cue],
    });
    convert_and_validate(demo.build())
}

#[test]
fn a_delayed_item_critical_cue_recovers_the_impact_parties() {
    let replay = critical_item_replay(Some("item_greater_crit"), true, true, 1);
    assert_eq!(
        item_procs(&replay),
        [(
            ItemId::DAEDALUS,
            Some(replay_body(&replay, dotaoss_proto::Team::Radiant)),
            Some(replay_body(&replay, dotaoss_proto::Team::Dire)),
        )]
    );
}

#[test]
fn a_repeated_item_critical_cue_does_not_duplicate_the_impact() {
    let replay = critical_item_replay(Some("item_greater_crit"), false, true, 1);
    assert_eq!(item_procs(&replay).len(), 1);
}

#[test]
fn a_critical_cue_without_a_matching_carried_item_stays_unattributed() {
    let replay = critical_item_replay(None, false, true, 1);
    assert!(item_procs(&replay).is_empty());
}

#[test]
fn item_critical_cue_confirms_a_physical_attack_without_a_combat_marker() {
    let replay = critical_item_replay(Some("item_greater_crit"), false, false, 1);
    assert_eq!(
        item_procs(&replay),
        [(
            ItemId::DAEDALUS,
            Some(replay_body(&replay, dotaoss_proto::Team::Radiant)),
            Some(replay_body(&replay, dotaoss_proto::Team::Dire)),
        )]
    );
    assert!(
        replay
            .events
            .iter()
            .flat_map(|(_, events)| events)
            .any(|event| matches!(event, EventKind::Damaged { critical: true, .. }))
    );
}

#[test]
fn item_critical_cue_does_not_turn_physical_spell_damage_into_an_attack() {
    let replay = critical_item_replay(Some("item_greater_crit"), false, false, 0);
    assert!(item_procs(&replay).is_empty());
    assert!(
        replay
            .events
            .iter()
            .flat_map(|(_, events)| events)
            .all(|event| !matches!(event, EventKind::Damaged { critical: true, .. }))
    );
}

const LOTUS_REFLECT_PARTICLE: &str = "particles/items3_fx/lotus_orb_reflect.vpcf";

fn lotus_reflect_sound_with_guid(guid: i32) -> (u32, Vec<u8>) {
    (
        base_game_events::SOS_START_SOUND_EVENT,
        pb_msg(&[
            pb_i32(1, guid),
            pb_fixed32(2, soundevent_hash("Item.LotusOrb.Activate")),
            pb_i32(3, 10),
        ]),
    )
}

fn lotus_reflect_sound() -> (u32, Vec<u8>) {
    lotus_reflect_sound_with_guid(95)
}

type RawPacketMsg = (u32, Vec<u8>);

fn lotus_reflect_multi_tick_replay(
    with_echo_shell: bool,
    ticks: Vec<(u32, Vec<RawPacketMsg>)>,
) -> DecodedReplay {
    let mut demo = SyntheticMatch::new(CLS_HERO_LINA, CLS_HERO_ANTIMAGE);
    let wearer = Handle::new(10, 1);
    if with_echo_shell {
        let mod_class = demo.add_modifier_name("modifier_item_lotus_orb_active");
        demo.modifiers.push(ModSpec {
            parent_handle: wearer.raw(),
            index: 0,
            serial_num: 1,
            modifier_class: mod_class,
            ability_level: 1,
            creation_time: 99.0,
            duration: 6.0,
            caster_handle: Some(wearer.raw()),
            ability_handle: None,
        });
    }
    for (server_tick, msgs) in ticks {
        demo.extra_ticks.push(ExtraTick {
            server_tick,
            ops: Vec::new(),
            msgs,
        });
    }
    convert_and_validate(demo.build())
}

fn lotus_reflect_replay(
    with_echo_shell: bool,
    with_hostile_cast: bool,
    mut msgs: Vec<(u32, Vec<u8>)>,
) -> DecodedReplay {
    let mut demo = SyntheticMatch::new(CLS_HERO_LINA, CLS_HERO_ANTIMAGE);
    let wearer = Handle::new(10, 1);
    if with_echo_shell {
        let mod_class = demo.add_modifier_name("modifier_item_lotus_orb_active");
        demo.modifiers.push(ModSpec {
            parent_handle: wearer.raw(),
            index: 0,
            serial_num: 1,
            modifier_class: mod_class,
            ability_level: 1,
            creation_time: 99.0,
            duration: 6.0,
            caster_handle: Some(wearer.raw()),
            ability_handle: None,
        });
    }
    if with_hostile_cast {
        demo.add_combat_log_name("");
        let lina = demo.add_combat_log_name("npc_dota_hero_lina");
        let am = demo.add_combat_log_name("npc_dota_hero_antimage");
        let void = demo.add_combat_log_name("antimage_mana_void");
        msgs.push((
            DOTA_UM_COMBAT_LOG_DATA_HLTV,
            pb_msg(&[
                pb_i32(1, dotadem::kinds::combat_log::ABILITY),
                pb_varint(2, u64::from(lina)),
                pb_varint(4, u64::from(am)),
                pb_varint(6, u64::from(void)),
                pb_varint(19, 3),
                pb_f32(24, IMPACT_GAME_TIME),
                pb_i32(28, TEAM_DIRE),
                pb_i32(29, TEAM_RADIANT),
            ]),
        ));
    }
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: Vec::new(),
        msgs,
    });
    convert_and_validate(demo.build())
}

#[test]
fn lotus_reflect_particle_with_echo_shell_emits_item_proc_and_recovers_caster() {
    let replay = lotus_reflect_replay(
        true,
        true,
        vec![create_particle(
            82,
            LOTUS_REFLECT_PARTICLE,
            Handle::new(10, 1),
        )],
    );
    assert_eq!(
        item_procs(&replay),
        [(
            ItemId::LOTUS_ORB,
            Some(replay_body(&replay, dotaoss_proto::Team::Radiant)),
            Some(replay_body(&replay, dotaoss_proto::Team::Dire)),
        )]
    );
}

#[test]
fn paired_lotus_reflect_particle_and_sound_emit_one_item_proc() {
    let replay = lotus_reflect_replay(
        true,
        false,
        vec![
            lotus_reflect_sound(),
            create_particle(82, LOTUS_REFLECT_PARTICLE, Handle::new(10, 1)),
        ],
    );
    assert_eq!(
        item_procs(&replay),
        [(
            ItemId::LOTUS_ORB,
            Some(replay_body(&replay, dotaoss_proto::Team::Radiant)),
            None,
        )]
    );
}

#[test]
fn lotus_reflect_cue_without_echo_shell_does_not_emit_lotus_proc() {
    let replay = lotus_reflect_replay(
        false,
        true,
        vec![
            lotus_reflect_sound(),
            create_particle(82, LOTUS_REFLECT_PARTICLE, Handle::new(10, 1)),
        ],
    );
    assert!(item_procs(&replay).is_empty());
}

#[test]
fn split_packet_lotus_reflect_particle_then_sound_emits_one_item_proc() {
    let wearer = Handle::new(10, 1);
    let replay = lotus_reflect_multi_tick_replay(
        true,
        vec![
            (
                3002,
                vec![create_particle(82, LOTUS_REFLECT_PARTICLE, wearer)],
            ),
            (3004, vec![lotus_reflect_sound_with_guid(95)]),
        ],
    );
    assert_eq!(
        item_procs(&replay),
        [(
            ItemId::LOTUS_ORB,
            Some(replay_body(&replay, dotaoss_proto::Team::Radiant)),
            None,
        )]
    );
}

#[test]
fn split_packet_lotus_reflect_sound_then_particle_emits_one_item_proc() {
    let wearer = Handle::new(10, 1);
    let replay = lotus_reflect_multi_tick_replay(
        true,
        vec![
            (3002, vec![lotus_reflect_sound_with_guid(95)]),
            (
                3004,
                vec![create_particle(82, LOTUS_REFLECT_PARTICLE, wearer)],
            ),
        ],
    );
    assert_eq!(
        item_procs(&replay),
        [(
            ItemId::LOTUS_ORB,
            Some(replay_body(&replay, dotaoss_proto::Team::Radiant)),
            None,
        )]
    );
}

#[test]
fn two_separate_lotus_reflections_emit_two_item_procs() {
    let wearer = Handle::new(10, 1);
    let radiant = |replay: &DecodedReplay| replay_body(replay, dotaoss_proto::Team::Radiant);

    // Adjacent full-pair reflections on consecutive packets.
    let adjacent = lotus_reflect_multi_tick_replay(
        true,
        vec![
            (
                3002,
                vec![
                    create_particle(82, LOTUS_REFLECT_PARTICLE, wearer),
                    lotus_reflect_sound_with_guid(95),
                ],
            ),
            (
                3004,
                vec![
                    create_particle(83, LOTUS_REFLECT_PARTICLE, wearer),
                    lotus_reflect_sound_with_guid(96),
                ],
            ),
        ],
    );
    assert_eq!(
        item_procs(&adjacent),
        [
            (ItemId::LOTUS_ORB, Some(radiant(&adjacent)), None),
            (ItemId::LOTUS_ORB, Some(radiant(&adjacent)), None),
        ]
    );

    // Interleaved split-packet reflections: p1@3002, (s1 + p2)@3004, s2@3006 -> exactly 2 procs.
    let interleaved = lotus_reflect_multi_tick_replay(
        true,
        vec![
            (
                3002,
                vec![create_particle(82, LOTUS_REFLECT_PARTICLE, wearer)],
            ),
            (
                3004,
                vec![
                    lotus_reflect_sound_with_guid(95),
                    create_particle(83, LOTUS_REFLECT_PARTICLE, wearer),
                ],
            ),
            (3006, vec![lotus_reflect_sound_with_guid(96)]),
        ],
    );
    assert_eq!(
        item_procs(&interleaved),
        [
            (ItemId::LOTUS_ORB, Some(radiant(&interleaved)), None),
            (ItemId::LOTUS_ORB, Some(radiant(&interleaved)), None),
        ]
    );
}

#[test]
fn lotus_reflect_halves_beyond_broadcast_window_emit_two_item_procs() {
    let wearer = Handle::new(10, 1);
    let replay = lotus_reflect_multi_tick_replay(
        true,
        vec![
            (
                3002,
                vec![create_particle(82, LOTUS_REFLECT_PARTICLE, wearer)],
            ),
            (3004, vec![]),
            (3006, vec![lotus_reflect_sound_with_guid(96)]),
        ],
    );
    let lina = replay_body(&replay, dotaoss_proto::Team::Radiant);
    assert_eq!(
        item_procs(&replay),
        [
            (ItemId::LOTUS_ORB, Some(lina), None),
            (ItemId::LOTUS_ORB, Some(lina), None),
        ]
    );
}
