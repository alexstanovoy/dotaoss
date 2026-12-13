//! Budgets for how much a snapshot costs on the wire.
//!
//! Full views are sent every tick with no delta encoding.

use super::fixtures::*;
use crate::*;

fn encoded_len<T: serde::Serialize>(value: &T) -> usize {
    encode_frame_to_vec(value).expect("encode").len()
}

/// Units in a 1v1 match: two heroes, two creep waves, towers, fountains.
const UNITS_1V1: u32 = 25;

/// Ticks per second the server runs at.
const TICK_RATE: usize = TickRate::DOTA.per_second() as usize;

// The wire v3 illusion marker adds one byte to each UnitView; wire v6 adds one for its empty
// barrier list, one for each effect's control bits, three for UnitView::activity, three per
// AbilityView (visible/enabled/alternate_action) and one per ItemView (alternate_action); wire v7 adds
// an empty Option tag each for the control host, the summoning cause and the unit template; wire v8
// adds empty Option tags for objective readiness, deny eligibility, each AbilityView's courier role
// and ForcedView::inflictor; wire v9 adds an empty Option tag per ItemView (sell_price).
/// Full-view hero with three abilities, inventory, two effects and a queued order.
#[test]
fn a_hero_with_an_active_item_lifetime_fits_352_bytes() {
    let mut hero = hero_unit();
    hero.items[0].as_mut().expect("fixture item").expires_in = Some(300 * TICK_RATE as u32);
    let len = encoded_len(&hero);
    assert!(len <= 352, "hero unit grew to {len} bytes");
}

/// Full-view creep with present vision and true-sight radii.
#[test]
fn a_creep_fits_107_bytes() {
    let len = encoded_len(&creep_unit(1));
    assert!(len <= 107, "creep unit grew to {len} bytes");
}

#[test]
fn a_1v1_snapshot_fits_in_a_tcp_burst() {
    let msg = ServerMsg::Snapshot {
        view: world_view(UNITS_1V1 - 1),
    };
    let len = encoded_len(&msg);
    let per_second = len * TICK_RATE;

    assert!(
        len <= 4096,
        "snapshot of {UNITS_1V1} units grew to {len} bytes, \
         which is {} KB/s per viewer at {TICK_RATE} Hz",
        per_second / 1024,
    );
}

#[test]
fn an_order_stays_small() {
    for order in all_orders() {
        // Cheats may carry a whole modifier spec; ordinary orders may not
        // grow into that room.
        let budget = if matches!(order, Order::Cheat { .. }) {
            80
        } else {
            32
        };
        let msg = ClientMsg::Order {
            seq: 12345,
            unit: None,
            order,
            seen: Some(u32::MAX),
            queue: true,
        };
        let len = encoded_len(&msg);
        assert!(len <= budget, "order encoded to {len} bytes: {msg:?}");
    }
}

/// The widest a cheat order can be: every number at its wire maximum.
#[test]
fn the_widest_cheat_order_fits_its_budget() {
    let widest = EntityId {
        idx: u32::MAX,
        generation: u32::MAX,
    };
    let msg = ClientMsg::Order {
        seq: u32::MAX,
        unit: Some(widest),
        order: Order::Cheat {
            cheat: Cheat::ApplyModifier {
                target: Target::Unit(widest),
                spec: ModifierSpec {
                    magic_resist: ModifierSpec::MAX_RESIST,
                    status_resist: ModifierSpec::MAX_STATUS_RESIST,
                    physical_damage: ModifierSpec::MAX_SCALE,
                    magic_damage: ModifierSpec::MAX_SCALE,
                    pure_damage: ModifierSpec::MAX_SCALE,
                    cooldown_rate: ModifierSpec::MAX_SCALE,
                    mana_cost_rate: ModifierSpec::MAX_SCALE,
                    move_speed: ModifierSpec::MAX_SCALE,
                    max_hp: ModifierSpec::MAX_SCALE,
                    max_mana: ModifierSpec::MAX_SCALE,
                    gold_income: ModifierSpec::MAX_SCALE,
                    attack_speed: -ModifierSpec::MAX_ATTACK_SPEED,
                },
                ticks: MAX_MODIFIER_TICKS,
            },
        },
        seen: Some(u32::MAX),
        queue: true,
    };
    let len = encoded_len(&msg);
    assert_eq!(len, 79, "the widest cheat order is pinned");
}

#[test]
fn a_modifier_cheat_encodes_canonically() {
    // Postcard: order tag 10, cheat tag 4, target tag 2, entity idx and
    // generation varints, twelve zigzag varints, then the tick count.
    let order = Order::Cheat {
        cheat: modifier_cheat(),
    };
    let bytes = encode_frame_to_vec(&order).expect("encode");
    assert_eq!(
        bytes,
        vec![
            38, 0, 0, 0,  // frame length
            10, // Order::Cheat
            4,  // Cheat::ApplyModifier
            2, 7, 1, // Target::Unit(entity(7))
            0xD0, 0x0F, // magic_resist 1_000 zigzag
            0xA0, 0x1F, // status_resist 2_000 zigzag
            0xF0, 0xAB, 0x01, // physical_damage 11_000 zigzag
            0xC0, 0xBB, 0x01, // magic_damage 12_000 zigzag
            0x90, 0xCB, 0x01, // pure_damage 13_000 zigzag
            0xD0, 0x8C, 0x01, // cooldown_rate 9_000 zigzag
            0x80, 0x7D, // mana_cost_rate 8_000 zigzag
            0xE8, 0x84, 0x01, // move_speed 8_500 zigzag
            0xF0, 0xAB, 0x01, // max_hp 11_000 zigzag
            0xC0, 0xBB, 0x01, // max_mana 12_000 zigzag
            0x98, 0x75, // gold_income 7_500 zigzag
            0xB0, 0x09, // attack_speed 600 zigzag
            0x84, 0x07, // ticks 900
        ]
    );
}

#[test]
fn an_empty_view_costs_almost_nothing() {
    let msg = ServerMsg::Snapshot {
        view: empty_world_view(),
    };
    let len = encoded_len(&msg);
    // The clock shift's and the cheat switches' absence are one byte each, and the runes' list its
    // length's, as are the pools', lairs', tethers' and Relocate warnings' lists.
    // The missing power rune prediction also takes one byte.
    // The empty zone list and the absent pause take one byte each.
    // The semantic planted-tree metadata list adds its one-byte empty length.
    assert!(len <= 32, "an empty snapshot cost {len} bytes");
}

/// The hero fixture with a forced-movement phase and an active channel.
#[test]
fn a_hero_with_active_motion_channel_and_item_lifetime_fits_361_bytes() {
    let mut hero = hero_unit();
    hero.items[0].as_mut().expect("item").expires_in = Some(300 * TICK_RATE as u32);
    hero.forced = Some(crate::ForcedView {
        ability: crate::AbilityId(86),
        phase: crate::ForcedPhase::Airborne,
        height: crate::Fixed::from_int(100),
        inflictor: None,
    });
    hero.channel = Some(crate::ChannelView {
        ability: crate::AbilityId::DISMEMBER,
        elapsed: 80,
    });
    let len = encoded_len(&hero);
    assert!(len <= 361, "active hero unit grew to {len} bytes");
}

#[test]
fn an_active_action_phase_fits_its_seven_byte_wire_budget() {
    let mut hero = hero_unit();
    let absent = encoded_len(&hero);
    // One Some tag, one enum tag and one maximal-width u32 varint.
    hero.action_phase = Some(crate::ActionPhaseView {
        phase: crate::UnitActionPhase::Channel,
        elapsed: 1 << 28,
    });
    assert_eq!(
        encoded_len(&hero) - absent,
        6,
        "7 bytes replace the one-byte None tag"
    );
}
