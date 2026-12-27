//! Ground spells whose thinkers a demo keeps back, told by the effects drawn where they lie.

#![expect(clippy::unwrap_used, reason = "integration test helpers")]

mod parity_support;

use dotadem::kinds::{dota_user_messages, particle_messages};
use dotadem::name_hash::resource_id;
use dotaoss_proto::{AbilityId, GroundZoneView, SlotId, Team, Vec2};
use parity_support::*;

const CAST_TICK: u32 = 3002;
const CAST_TIME: f32 = 100.066_666;
/// Handles as a demo holds them: the serial number above fourteen bits of index.
const RADIANT_HERO: u32 = 1 << 14 | 10;
/// A unit the demo tells modifiers of and never sends.
const UNSENT: u32 = 1 << 14 | 900;
const NOBODY: u32 = (1 << 24) - 1;
/// Where every spell here is cast: on the Dire hero, whose place the replay tells as well.
const CAST_AT: (f32, f32) = (800.0, 0.0);

type Message = (u32, Vec<u8>);

fn particle_message(kind: i32, index: i32, field: u32, body: &[u8]) -> Message {
    (
        dota_user_messages::PARTICLE_MANAGER,
        pb_msg(&[pb_i32(1, kind), pb_i32(2, index), pb_bytes(field, body)]),
    )
}

/// An effect made for one unit, with its control points.
fn drawn(index: i32, path: &str, made_for: u32, points: &[(i32, [f32; 3])]) -> Vec<Message> {
    let create = pb_msg(&[
        pb_fixed64(1, resource_id(path)),
        pb_varint(4, u64::from(made_for)),
    ]);
    let mut messages = vec![particle_message(
        particle_messages::CREATE,
        index,
        4,
        &create,
    )];
    for &(point, [x, y, z]) in points {
        let at = pb_msg(&[pb_f32(1, x), pb_f32(2, y), pb_f32(3, z)]);
        let update = pb_msg(&[pb_i32(1, point), pb_bytes(2, &at)]);
        messages.push(particle_message(
            particle_messages::UPDATE_TRANSFORM,
            index,
            30,
            &update,
        ));
    }
    messages
}

fn spot_of_cast() -> [f32; 3] {
    [CAST_AT.0, CAST_AT.1, 128.0]
}

/// A modifier of the Radiant hero's, told on the tick of the cast.
struct Laid {
    modifier: &'static str,
    on: u32,
    level: i32,
    secs: f32,
}

/// Converts a match where `messages` and a modifier, if there is one, come on one tick. Tells the
/// spot of the cast too.
fn cast(laid: Option<&Laid>, mut messages: Vec<Message>) -> (DecodedReplay, Vec2) {
    let mut demo = SyntheticMatch::new(CLS_HERO_LINA, CLS_HERO_ANTIMAGE);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = CAST_AT;
    if let Some(laid) = laid {
        let modifier = ModSpec {
            parent_handle: laid.on,
            index: 0,
            serial_num: 77,
            modifier_class: demo.add_modifier_name(laid.modifier),
            ability_level: laid.level,
            creation_time: CAST_TIME,
            duration: laid.secs,
            caster_handle: Some(RADIANT_HERO),
            ability_handle: None,
        };
        messages.push((
            SVC_UPDATE_STRING_TABLE,
            update_string_table(ST_ACTIVE_MODIFIERS, &[(0, "0", Some(&modifier.encode()))]),
        ));
    }
    demo.extra_ticks.push(ExtraTick {
        server_tick: CAST_TICK,
        ops: vec![],
        msgs: messages,
    });
    demo.extra_ticks.push(ExtraTick {
        server_tick: CAST_TICK + 30,
        ops: vec![],
        msgs: vec![],
    });
    let replay = convert_and_validate(demo.build());
    let snapshot = &replay.snapshots[0];
    let hero = snapshot.player(SlotId::of::<5>()).unwrap().unit.unwrap();
    let cast_at = snapshot.unit(hero).unwrap().pos;
    (replay, cast_at)
}

/// The zones of a spell on the tick it was cast.
fn zones(replay: &DecodedReplay, ability: AbilityId) -> Vec<GroundZoneView> {
    replay
        .snapshots
        .iter()
        .map(|snapshot| {
            snapshot
                .ground_zones
                .iter()
                .filter(|zone| zone.inflictor == dotaoss_proto::Inflictor::Ability(ability))
                .cloned()
                .collect::<Vec<_>>()
        })
        .find(|zones| !zones.is_empty())
        .unwrap_or_default()
}

fn zone_radius(zone: &GroundZoneView) -> i32 {
    match zone.shape {
        dotaoss_proto::ZoneShape::Circle { radius } => radius,
        dotaoss_proto::ZoneShape::Ring { outer, .. } => outer,
        dotaoss_proto::ZoneShape::Wall { half_width, .. } => half_width,
    }
}

#[test]
fn shrapnel_lies_where_its_shells_come_down() {
    let thinker = Laid {
        modifier: "modifier_sniper_shrapnel_thinker",
        on: UNSENT,
        level: 2,
        secs: 11.3,
    };
    let launch = drawn(
        80,
        "particles/units/heroes/hero_sniper/sniper_shrapnel_launch.vpcf",
        RADIANT_HERO,
        &[(1, spot_of_cast())],
    );
    let (replay, cast_at) = cast(Some(&thinker), launch);
    let [zone] = zones(&replay, AbilityId::SHRAPNEL)[..] else {
        panic!("one Shrapnel");
    };
    assert_eq!(zone.at, cast_at);
    assert_eq!(zone.team, Team::Radiant);
    assert_eq!(zone_radius(&zone), 425);
    assert_eq!(zone.remaining.count(), 339);
    assert_eq!(zone.formation.count(), 36);
}

#[test]
fn a_skins_effect_places_its_spell_and_says_how_wide_it_is() {
    let thinker = Laid {
        modifier: "modifier_ancient_apparition_ice_vortex_thinker",
        on: UNSENT,
        level: 1,
        secs: 8.0,
    };
    let vortex = drawn(
        80,
        "particles/econ/items/ancient_apparition/ancient_apparation_ti8/ancient_ice_vortex_ti8.vpcf",
        RADIANT_HERO,
        &[(0, spot_of_cast()), (5, [310.0, 310.0, 310.0])],
    );
    let (replay, cast_at) = cast(Some(&thinker), vortex);
    let [zone] = zones(&replay, AbilityId::ICE_VORTEX)[..] else {
        panic!("one Ice Vortex");
    };
    assert_eq!(zone.at, cast_at);
    assert_eq!(zone_radius(&zone), 310);
}

#[test]
fn a_thinker_without_an_effect_of_its_spell_is_not_told() {
    let thinker = Laid {
        modifier: "modifier_sniper_shrapnel_thinker",
        on: UNSENT,
        level: 1,
        secs: 11.3,
    };
    let other = drawn(
        80,
        "particles/units/heroes/hero_enigma/enigma_midnight_pulse.vpcf",
        NOBODY,
        &[(0, spot_of_cast())],
    );
    let (replay, _) = cast(Some(&thinker), other);
    assert_eq!(zones(&replay, AbilityId::SHRAPNEL), []);
}

#[test]
fn an_effect_whose_thinker_is_not_told_is_no_zone() {
    let pulse = drawn(
        80,
        "particles/units/heroes/hero_enigma/enigma_midnight_pulse.vpcf",
        NOBODY,
        &[(0, spot_of_cast()), (1, [600.0, 0.0, 0.0])],
    );
    let (replay, _) = cast(None, pulse);
    assert_eq!(zones(&replay, AbilityId::MIDNIGHT_PULSE), []);
}

#[test]
fn macropyre_is_a_row_of_circles_from_end_to_end() {
    let fire = drawn(
        80,
        "particles/units/heroes/hero_jakiro/jakiro_macropyre.vpcf",
        RADIANT_HERO,
        &[
            (0, [0.0, 0.0, 128.0]),
            (1, spot_of_cast()),
            (2, [10.0, 0.0, 0.0]),
            (4, [250.0, 250.0, 1.0]),
        ],
    );
    let (replay, cast_at) = cast(None, fire);
    let row = zones(&replay, AbilityId::MACROPYRE);
    assert_eq!(row.len(), 5, "one circle for every 200 units of 800");
    assert!(row.iter().any(|zone| zone.at == cast_at));
    for zone in &row {
        assert_eq!(zone.team, Team::Radiant);
        assert_eq!(zone_radius(zone), 250);
        assert_eq!(zone.remaining.count(), 300);
    }
}

const SURGE: Laid = Laid {
    modifier: "modifier_dark_seer_surge",
    on: RADIANT_HERO,
    level: 4,
    secs: 6.0,
};

fn surge_trail(index: i32) -> Vec<Message> {
    drawn(
        index,
        "particles/units/heroes/hero_dark_seer/dark_seer_surge_trail.vpcf",
        UNSENT,
        &[
            (0, spot_of_cast()),
            (2, [7.0, 0.0, 0.0]),
            (3, [150.0, 150.0, 150.0]),
        ],
    )
}

#[test]
fn a_surge_trail_is_of_the_side_whose_unit_runs_there() {
    let (replay, cast_at) = cast(Some(&SURGE), surge_trail(80));
    let [zone] = zones(&replay, AbilityId::SURGE)[..] else {
        panic!("one puddle of the trail");
    };
    assert_eq!(zone.at, cast_at);
    assert_eq!(zone.team, Team::Radiant);
    assert_eq!(zone_radius(&zone), 150);
    assert_eq!(zone.remaining.count(), 210);
}

#[test]
fn a_surge_trail_nobody_can_have_left_is_not_told() {
    let (replay, _) = cast(None, surge_trail(80));
    assert_eq!(zones(&replay, AbilityId::SURGE), []);
}

#[test]
fn an_effect_taken_away_ends_its_spell() {
    let mut messages = surge_trail(80);
    let gone = pb_msg(&[pb_i32(1, 1)]);
    messages.push(particle_message(particle_messages::DESTROY, 80, 5, &gone));
    let (replay, _) = cast(Some(&SURGE), messages);
    assert_eq!(zones(&replay, AbilityId::SURGE), []);
}
