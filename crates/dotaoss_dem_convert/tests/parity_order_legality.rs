//! Order admission against the observation preceding the recorded input.

#![expect(clippy::unwrap_used, reason = "integration test helpers")]

mod parity_support;

use dotadem::Handle;
use dotaoss_core::admission::Verdict;
use dotaoss_proto::{Order, RejectReason};
use parity_support::*;

fn telekinesis_verdict(shard: bool, target: i32) -> Verdict {
    let mut demo = SyntheticMatch::new(CLS_HERO_RUBICK, CLS_HERO_LINA);
    let lift = demo.add_entity_name("rubick_telekinesis");
    demo.abilities.push(AbilitySpec::new(20, lift, 1));
    demo.rad_hero.abilities.push(Handle::new(20, 1).raw());
    demo.npcs
        .push(NpcSpec::new(25, CLS_CREEP_LANE, TEAM_RADIANT, (100.0, 0.0)));
    demo.npcs
        .push(NpcSpec::new(26, CLS_TOWER, TEAM_RADIANT, (150.0, 0.0)));
    if shard {
        let name = demo.add_modifier_name("modifier_item_aghanims_shard");
        demo.modifiers.push(ModSpec {
            parent_handle: Handle::new(10, 1).raw(),
            index: 0,
            serial_num: 1,
            modifier_class: name,
            ability_level: 1,
            creation_time: 99.0,
            duration: -1.0,
            caster_handle: None,
            ability_handle: None,
        });
    }
    let cast = pb_msg(&[
        pb_i32(1, 5),
        pb_i32(2, dotadem::kinds::unit_orders::CAST_TARGET),
        pb_i32(3, 10),
        pb_i32(4, target),
        pb_i32(5, 20),
    ]);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![(DOTA_UM_SPECTATOR_UNIT_ORDERS, cast)],
    });
    let replay = convert_and_validate(demo.build());
    assert_eq!(
        replay.team_snapshots[0][0].players[0]
            .upgrades()
            .unwrap()
            .shard,
        shard
    );
    let [(order, verdict)] = replay.order_verdicts[0].as_slice() else {
        panic!("expected one projected order evaluated against its preceding snapshot");
    };
    assert!(matches!(
        order.order,
        dotaoss_proto::RecordedOrder::Unit {
            order: Order::Cast { .. },
            ..
        }
    ));
    *verdict
}

#[test]
fn a_recorded_shard_telekinesis_accepts_an_allied_creep() {
    assert_eq!(telekinesis_verdict(true, 25), Verdict::Legal);
}

#[test]
fn a_recorded_shard_telekinesis_accepts_the_caster() {
    assert_eq!(telekinesis_verdict(true, 10), Verdict::Legal);
}

#[test]
fn a_recorded_telekinesis_without_shard_rejects_an_ally() {
    assert_eq!(
        telekinesis_verdict(false, 25),
        Verdict::Illegal(RejectReason::WrongTargetKind)
    );
}

#[test]
fn a_recorded_shard_telekinesis_rejects_an_allied_tower() {
    assert_eq!(
        telekinesis_verdict(true, 26),
        Verdict::Illegal(RejectReason::WrongTargetKind)
    );
}
