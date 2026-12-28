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
fn a_hero_with_an_active_item_lifetime_fits_384_bytes() {
    let mut hero = hero_unit();
    hero.items[0].as_mut().expect("fixture item").expires_in =
        Some(Ticks::new(300 * TICK_RATE as u32));
    let len = encoded_len(&hero);
    assert!(len <= 384, "hero unit grew to {len} bytes");
}

/// Full-view creep with no private block (`own = None`).
#[test]
fn a_creep_fits_108_bytes() {
    let len = encoded_len(&creep_unit(1));
    assert!(len <= 108, "creep unit grew to {len} bytes");
}

#[test]
fn a_1v1_snapshot_fits_in_a_tcp_burst() {
    let msg = ServerMsg::Spectate(Box::new(FullRecord {
        tick: Tick::new(5400),
        view: world_view(UNITS_1V1 - 1),
        events: Vec::new(),
    }));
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
        let msg = ClientMsg::Order {
            seq: 12345,
            unit: None,
            order,
            seen: Some(Tick::new(u32::MAX)),
            queue: QueueMode::Append,
            layout: None,
        };
        let len = encoded_len(&msg);
        assert!(len <= 32, "order encoded to {len} bytes: {msg:?}");
    }
    for order in all_seat_orders() {
        let msg = ClientMsg::SeatOrder {
            seq: 12345,
            order,
            seen: Some(Tick::new(u32::MAX)),
        };
        let len = encoded_len(&msg);
        assert!(len <= 32, "seat order encoded to {len} bytes: {msg:?}");
    }
    for cheat in all_cheats() {
        let msg = ClientMsg::Cheat {
            seq: 12345,
            unit: None,
            cheat: Box::new(cheat),
            seen: Some(Tick::new(u32::MAX)),
        };
        let len = encoded_len(&msg);
        assert!(len <= 80, "cheat encoded to {len} bytes: {msg:?}");
    }
}

/// The widest a cheat message can be: every number at its wire maximum.
#[test]
fn the_widest_cheat_order_fits_its_budget() {
    let widest = EntityId::new(u32::MAX, u32::MAX);
    let msg = ClientMsg::Cheat {
        seq: u32::MAX,
        unit: Some(widest),
        cheat: Box::new(Cheat::ApplyModifier {
            target: Target::Unit(widest),
            spec: BoundedModifierSpec::new(ModifierSpec {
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
            })
            .expect("bounded modifier spec"),
            ticks: ModifierTicks::of::<MAX_MODIFIER_TICKS>(),
        }),
        seen: Some(Tick::new(u32::MAX)),
    };
    let len = encoded_len(&msg);
    assert_eq!(len, 77, "the widest cheat message is pinned");
}

#[test]
fn a_modifier_cheat_encodes_canonically() {
    // Postcard: cheat tag 4, target tag 2, entity idx and generation varints,
    // twelve zigzag varints, then the tick count.
    let cheat = modifier_cheat();
    let bytes = encode_frame_to_vec(&cheat).expect("encode");
    assert_eq!(
        bytes,
        vec![
            37, 0, 0, 0, // frame length
            4, // Cheat::ApplyModifier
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
    let msg = ServerMsg::Spectate(Box::new(FullRecord {
        tick: Tick::ZERO,
        view: empty_world_view(),
        events: Vec::new(),
    }));
    let len = encoded_len(&msg);
    assert!(len <= 44, "an empty spectate record cost {len} bytes");
}

/// The hero fixture with a forced-movement phase and an active channel.
#[test]
fn a_hero_with_active_motion_channel_and_item_lifetime_fits_392_bytes() {
    let mut hero = hero_unit();
    hero.items[0].as_mut().expect("item").expires_in = Some(Ticks::new(300 * TICK_RATE as u32));
    hero.forced = Some(crate::ForcedView {
        phase: crate::ForcedPhase::Airborne,
        height: crate::Fixed::from_int(100),
        inflictor: Some(crate::Inflictor::Ability(crate::AbilityId(86))),
    });
    hero.action = Some(crate::UnitActionView {
        began: Tick::new(5320),
        phase: crate::ActionPhase::Channel,
        phase_zero: crate::Beat::at(Tick::new(5320)),
        inflictor: Some(crate::Inflictor::Ability(crate::AbilityId::DISMEMBER)),
    });
    let len = encoded_len(&hero);
    assert!(len <= 392, "active hero unit grew to {len} bytes");
}

#[test]
fn an_active_unit_action_fits_its_compact_wire_budget() {
    let mut hero = hero_unit();
    hero.action = None;
    let absent = encoded_len(&hero);
    hero.action = Some(crate::UnitActionView {
        began: Tick::new(5400),
        phase: crate::ActionPhase::Channel,
        phase_zero: crate::Beat::at(Tick::new(5400)),
        inflictor: Some(crate::Inflictor::Ability(crate::AbilityId::DISMEMBER)),
    });
    let growth = encoded_len(&hero) - absent;
    assert!(growth <= 16, "UnitActionView added {growth} bytes");
}

#[test]
fn boxed_variants_preserve_exact_postcard_wire_bytes() {
    fn fnv64(bytes: &[u8]) -> u64 {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        for &b in bytes {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        h
    }

    let mut side = SideRecord::empty(Team::Radiant);
    side.tick = Tick::new(5400);
    side.view = empty_world_view();
    let tick_msg = ServerMsg::Tick(Box::new(side.clone()));
    let tick_bytes = encode_frame_to_vec(&tick_msg).expect("encode tick");
    let tick_direct = ServerMsg::encode_tick_without_orders_frame(&side).expect("encode tick ref");
    assert_eq!(tick_bytes, tick_direct);
    assert_eq!(
        (tick_bytes.len(), fnv64(&tick_bytes)),
        (44, 0xfbf9_7a3f_19bf_de8c)
    );

    let full = FullRecord {
        tick: Tick::new(5400),
        view: empty_world_view(),
        events: Vec::new(),
    };
    let spec_msg = ServerMsg::Spectate(Box::new(full.clone()));
    let spec_bytes = encode_frame_to_vec(&spec_msg).expect("encode spectate");
    let spec_direct =
        ServerMsg::encode_spectate_frame(full.tick, &full.view, &full.events).expect("spec ref");
    assert_eq!(spec_bytes, spec_direct);
    assert_eq!(
        (spec_bytes.len(), fnv64(&spec_bytes)),
        (42, 0x9b45_c4d6_8ef4_c5ed)
    );

    let start_msg = ServerMsg::MatchStart {
        info: Box::new(match_info()),
    };
    let start_bytes = encode_frame_to_vec(&start_msg).expect("encode match_start");
    assert_eq!(
        (start_bytes.len(), fnv64(&start_bytes)),
        (45, 0xec60_1d27_19b2_e8bf)
    );

    let replay_msg = ReplayRecord::Msg(tick_msg);
    let replay_bytes = encode_frame_to_vec(&replay_msg).expect("encode replay_msg");
    assert_eq!(
        (replay_bytes.len(), fnv64(&replay_bytes)),
        (45, 0xa1e8_6cb1_470d_8685)
    );

    let cheat_msg = ClientMsg::Cheat {
        seq: 1,
        unit: None,
        cheat: Box::new(modifier_cheat()),
        seen: None,
    };
    let cheat_bytes = encode_frame_to_vec(&cheat_msg).expect("encode cheat");
    assert_eq!(
        (cheat_bytes.len(), fnv64(&cheat_bytes)),
        (45, 0x9526_707d_9dd4_6529)
    );
    assert_eq!(
        decode_payload::<ClientMsg>(&cheat_bytes[4..]),
        Ok(cheat_msg)
    );

    assert!(
        std::mem::size_of::<ServerMsg>() <= 72,
        "ServerMsg grew to {} bytes",
        std::mem::size_of::<ServerMsg>()
    );
    assert!(
        std::mem::size_of::<ReplayRecord>() <= 72,
        "ReplayRecord grew to {} bytes",
        std::mem::size_of::<ReplayRecord>()
    );
    assert!(
        std::mem::size_of::<Order>() <= 24,
        "Order grew to {} bytes",
        std::mem::size_of::<Order>()
    );
    assert!(
        std::mem::size_of::<PickPhase>() <= 16,
        "PickPhase grew to {} bytes",
        std::mem::size_of::<PickPhase>()
    );
}
