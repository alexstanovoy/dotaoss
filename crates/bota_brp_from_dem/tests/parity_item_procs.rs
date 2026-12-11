//! Passive item triggers disclosed by Source replay messages.

mod parity_support;

use bota_proto::{EffectId, EntityId, EventKind, ItemId, SlotId};
use dotadem::Handle;
use dotadem::kinds::{base_game_events, dota_user_messages, particle_messages};
use dotadem::name_hash::{resource_id, soundevent_hash};
use parity_support::*;

const SPHERE_BLOCK_PARTICLE: &str = "particles/items_fx/immunity_sphere.vpcf";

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
            EventKind::ItemProc {
                item: ItemId::LINKENS_SPHERE,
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
    let owner = replay.snapshots[0].player(SlotId(0)).unwrap().unit.unwrap();
    let item = |index: usize| {
        replay.snapshots[index].unit(owner).unwrap().items[0]
            .as_ref()
            .unwrap()
    };
    assert_eq!(item(0).id, ItemId::LINKENS_SPHERE);
    assert_eq!(item(0).cooldown_left, 0);
    assert!(item(1).cooldown_left > 0);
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
    let hero = replay.snapshots[0].player(SlotId(0)).unwrap().unit.unwrap();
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
            EventKind::ItemProc {
                item,
                carrier: Some(carrier),
                target: Some(target),
            } => Some((item, carrier.idx, target.idx)),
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
