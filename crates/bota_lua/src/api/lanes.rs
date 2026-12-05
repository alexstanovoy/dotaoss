//! Lane geometry and lane fronts derived from the client's own observations, never hidden units.
#![expect(
    clippy::float_arithmetic,
    reason = "the API returns normalized geometry of the configured lane"
)]

use bota_proto::{Team, UnitKind, Vec2};
use luagee::{Args, Lua, LuaError, Value, Vm};

use super::{
    context::{ApiContext, register_globals},
    globals::{boolean, bounded_integer, distance, fixed_f64},
};
use crate::{BindingError, state::Snapshot, vector};

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_globals(
        lua,
        context,
        &[
            ("GetLocationAlongLane", location_along_lane),
            ("GetAmountAlongLane", amount_along_lane),
            ("GetLaneFrontAmount", front_amount),
            ("GetLaneFrontLocation", front_location),
        ],
    )
}

// Engine lane enums are TOP=1, MID=2, BOT=3; core geometry is indexed MID, TOP, BOT.
pub(super) fn lane_id(lane: i64) -> Option<u8> {
    match lane {
        1 => Some(bota_core::rules::LANE_TOP),
        2 => Some(bota_core::rules::LANE_MID),
        3 => Some(bota_core::rules::LANE_BOT),
        _ => None,
    }
}

/// A lane number as Dota reads it: a float cut to an `int`. A number beyond what an `int` holds is undefined in the
/// engine, so the host refuses it instead of guessing.
fn lane_number(vm: &mut Vm, args: Args, index: usize) -> Result<i64, LuaError> {
    let number = vector::number(vm, args, index)?;
    if number.abs() >= f64::from(i32::MAX) {
        return Err(vm.arg_error(
            args,
            index,
            "lane within the engine's integer range expected",
        ));
    }
    Ok(number.trunc() as i64)
}

fn lane_length(line: &[Vec2]) -> f64 {
    line.windows(2)
        .map(|points| distance(points[0], points[1]))
        .sum()
}

fn lane_position(line: &[Vec2], mut remaining: f64) -> Vec2 {
    for points in line.windows(2) {
        let length = distance(points[0], points[1]);
        if remaining <= length && length > 0.0 {
            return interpolate(points[0], points[1], remaining.max(0.0) / length);
        }
        remaining -= length;
    }
    *line.last().expect("a lane has endpoints")
}

fn interpolate(a: Vec2, b: Vec2, fraction: f64) -> Vec2 {
    let component = |a: i32, b: i32| bota_proto::Fixed {
        raw: (f64::from(a) + (f64::from(b) - f64::from(a)) * fraction).round_ties_even() as i32,
    };
    Vec2 {
        x: component(a.x.raw, b.x.raw),
        y: component(a.y.raw, b.y.raw),
    }
}

fn location_along_lane(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let state = context.state.borrow();
    let lane = lane_number(vm, args, 0)?;
    let amount = vector::float(vm, args, 1)?;
    let snapshot = state.snapshot(vm)?;
    // Dota truncates the lane number and answers the origin for one that is not a lane. An amount past the lane
    // clamps to its end, and NaN is past it; one before the lane clamps to its start.
    let Some(lane) = lane_id(lane).filter(|&lane| lane < snapshot.map.lanes) else {
        vm.charge_fuel(super::CALL_FUEL)?;
        let origin = context.vectors.value(vm, [0.0; 3])?;
        return vm.results(&[origin]);
    };
    let amount = if amount < 1.0 { amount.max(0.0) } else { 1.0 };
    vm.charge_fuel(128)?;
    let line = bota_core::lane_polyline(snapshot.map, lane);
    let progress = if state.team == Team::Dire {
        1.0 - amount
    } else {
        amount
    };
    let result = lane_position(&line, lane_length(&line) * progress);
    let value = context.vectors.location(vm, result)?;
    vm.results(&[value])
}

fn amount_along_lane(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let lane = lane_number(vm, args, 0)?;
    let plane = vector::plane(vm, vm.arg(args, 1))?;
    let state = context.state.borrow();
    let map = state.snapshot(vm)?.map;
    let result = vm.new_table()?;
    let Some(lane) = lane_id(lane).filter(|&lane| lane < map.lanes) else {
        // Dota: lane 0 has no progress and no distance; any other number that is not a lane reports no progress at
        // all (NaN) at a distance that stands for infinity.
        vm.charge_fuel(super::CALL_FUEL)?;
        let (amount, distance) = if lane == 0 {
            (0.0, 0.0)
        } else {
            (f64::NAN, NO_LANE_DISTANCE)
        };
        vm.raw_set_field(result, b"amount", Value::Number(amount))?;
        vm.raw_set_field(result, b"distance", Value::Number(distance))?;
        return vm.results(&[Value::Table(result)]);
    };
    vm.charge_fuel(128)?;
    let line = bota_core::lane_polyline(map, lane);
    vm.charge_fuel(8 * line.len() as u64)?;
    let origin = point(vector::origin());
    let (amount, distance) = along_point(&line, [plane[0] + origin[0], plane[1] + origin[1]]);
    let distance = distance.sqrt();
    // Dota 7.42a (round-5 run p6lane): a lane is found within 100000 units of the point; beyond that, or for a point
    // that is no place at all, it reports no progress at that distance, for either team.
    let (amount, distance) = if distance < NO_LANE_DISTANCE {
        let progress = if state.team == Team::Dire {
            1.0 - amount
        } else {
            amount
        };
        (progress, distance)
    } else {
        (0.0, NO_LANE_DISTANCE)
    };
    vm.raw_set_field(result, b"amount", Value::Number(amount))?;
    vm.raw_set_field(result, b"distance", Value::Number(distance))?;
    vm.results(&[Value::Table(result)])
}

/// What Dota reports as the distance to a lane that does not exist.
const NO_LANE_DISTANCE: f64 = 100_000.0;

fn front_amount(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let ignore_towers = boolean(vm, args, 2)?;
    front(context, vm, args, ignore_towers, None)
}

fn front_location(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let offset = vector::number(vm, args, 2)?;
    front(context, vm, args, false, Some(offset))
}

fn front(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    ignore_towers: bool,
    offset: Option<f64>,
) -> Result<usize, LuaError> {
    let team = if bounded_integer(vm, args, 0, 2, 3)? == 2 {
        Team::Radiant
    } else {
        Team::Dire
    };
    let lane = lane_number(vm, args, 1)?;
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    // Dota truncates the lane number and answers the origin, or no progress, for one that is not a lane.
    let Some(lane) = lane_id(lane).filter(|&lane| lane < snapshot.map.lanes) else {
        vm.charge_fuel(super::CALL_FUEL)?;
        let nothing = if offset.is_some() {
            context.vectors.value(vm, [0.0; 3])?
        } else {
            Value::Number(0.0)
        };
        return vm.results(&[nothing]);
    };
    let front = cached_front(
        vm,
        snapshot,
        state.team,
        team,
        lane,
        ignore_towers,
        offset.is_some(),
    )?;
    let value = front.amount;
    let result = if let Some(offset) = offset {
        context
            .vectors
            .location(vm, offset_position(&front.line, value, offset, state.team))?
    } else {
        Value::Number(f64::from(value.clamp(0.0, 1.0) as f32))
    };
    if let Some(index) = front.uncached {
        let mut fronts = snapshot.lane_fronts.get();
        fronts[index] = Some(value);
        snapshot.lane_fronts.set(fronts);
    }
    vm.results(&[result])
}

struct Front {
    amount: f64,
    line: Vec<Vec2>,
    uncached: Option<usize>,
}

fn cached_front(
    vm: &mut Vm,
    snapshot: &Snapshot,
    viewer: Team,
    team: Team,
    lane: u8,
    ignore_towers: bool,
    position: bool,
) -> Result<Front, LuaError> {
    let index =
        6 * usize::from(team == Team::Dire) + 2 * usize::from(lane) + usize::from(ignore_towers);
    if let Some(value) = snapshot.lane_fronts.get()[index] {
        vm.charge_fuel(if position { 128 } else { super::CALL_FUEL })?;
        let line = if position {
            bota_core::lane_polyline(snapshot.map, lane)
        } else {
            Vec::new()
        };
        return Ok(Front {
            amount: value,
            line,
            uncached: None,
        });
    }
    let wave_lanes = snapshot.rules().wave_lanes;
    let other_lanes = [
        bota_core::rules::LANE_MID,
        bota_core::rules::LANE_TOP,
        bota_core::rules::LANE_BOT,
    ]
    .into_iter()
    .filter(|&other| wave_lanes.has_lane(lane) && wave_lanes.has_lane(other) && other != lane);
    vm.charge_fuel(128 * (1 + other_lanes.clone().count() as u64))?;
    let line = bota_core::lane_polyline(snapshot.map, lane);
    let other_lines: Vec<_> = other_lanes
        .map(|other| (other, bota_core::lane_polyline(snapshot.map, other)))
        .collect();
    let towers = if team == Team::Radiant {
        snapshot.map.radiant_towers
    } else {
        snapshot.map.dire_towers
    };
    let line_segments = line.len().saturating_sub(1);
    let total_segments = line_segments
        + other_lines
            .iter()
            .map(|(_, line)| line.len().saturating_sub(1))
            .sum::<usize>();
    let mut matching_creeps = 0usize;
    let mut matching_towers = 0usize;
    let has_wave_lane = snapshot.rules().wave_lanes.has_lane(lane);
    for known in &snapshot.units {
        let unit = &known.unit;
        if !known.visible || unit.hp <= 0 || unit.team != team {
            continue;
        }
        if has_wave_lane && bota_core::kind_def(unit.kind).lane_creep {
            matching_creeps += 1;
        } else if !ignore_towers && unit.kind == UnitKind::Tower {
            matching_towers += 1;
        }
    }
    let work = work(
        line_segments,
        total_segments,
        snapshot.units.len(),
        matching_creeps,
        matching_towers,
        towers.len(),
    );
    vm.charge_fuel(work)?;
    let value = extreme(
        snapshot,
        viewer,
        team,
        lane,
        ignore_towers,
        (&line, &other_lines),
        towers,
    );

    Ok(Front {
        amount: value,
        line,
        uncached: Some(index),
    })
}

fn offset_position(line: &[Vec2], front: f64, offset: f64, viewer: Team) -> Vec2 {
    let amount = if viewer == Team::Dire {
        1.0 - front
    } else {
        front
    };
    // Live Dota 7.42a always orients `delta` along the caller's (`viewer`) lane direction
    // (negative pulls toward own base, positive pushes toward enemy base), even for enemy fronts.
    let delta = if viewer == Team::Dire {
        -offset
    } else {
        offset
    };
    let length = lane_length(line);
    lane_position(line, (amount * length + delta).clamp(0.0, length))
}

fn extreme(
    snapshot: &Snapshot,
    viewer: Team,
    team: Team,
    lane: u8,
    ignore_towers: bool,
    (line, other_lines): (&[Vec2], &[(u8, Vec<Vec2>)]),
    towers: &[(u8, u8, Vec2)],
) -> f64 {
    let allied = team == viewer;
    let mut value = if allied { 0.0f64 } else { 1.0 };
    for known in &snapshot.units {
        let unit = &known.unit;
        if !known.visible || unit.hp <= 0 || unit.team != team {
            continue;
        }
        let creep =
            bota_core::kind_def(unit.kind).lane_creep && snapshot.rules().wave_lanes.has_lane(lane);
        let tower = !ignore_towers
            && unit.kind == UnitKind::Tower
            && towers
                .iter()
                .any(|&(at, tier, pos)| at == lane && tier <= 3 && pos == unit.pos);
        if !creep && !tower {
            continue;
        }
        let (amount, distance) = along(line, unit.pos);
        if creep && !belongs_to_lane(lane, unit.pos, distance, other_lines) {
            continue;
        }
        let amount = if viewer == Team::Dire {
            1.0 - amount
        } else {
            amount
        };
        value = if allied {
            value.max(amount)
        } else {
            value.min(amount)
        };
    }
    value
}

fn belongs_to_lane(
    lane: u8,
    position: Vec2,
    distance: f64,
    other_lines: &[(u8, Vec<Vec2>)],
) -> bool {
    distance < 1000.0 * 1000.0
        && other_lines.iter().all(|(other, line)| {
            let (_, other_distance) = along(line, position);
            (distance.total_cmp(&other_distance).then(lane.cmp(other))).is_lt()
        })
}

fn work(
    line_segments: usize,
    total_segments: usize,
    units: usize,
    creeps: usize,
    towers_seen: usize,
    towers_map: usize,
) -> u64 {
    32 + 2 * units as u64
        + 4 * total_segments as u64
        + creeps as u64 * (4 + 2 * total_segments as u64)
        + towers_seen as u64 * (4 + 2 * line_segments as u64 + towers_map as u64)
}

fn point(position: Vec2) -> [f64; 2] {
    [fixed_f64(position.x), fixed_f64(position.y)]
}

fn along(line: &[Vec2], position: Vec2) -> (f64, f64) {
    along_point(line, point(position))
}

/// The progress along a lane of its nearest point to `position` (map coordinates, unchecked) and the squared
/// distance to it.
fn along_point(line: &[Vec2], position: [f64; 2]) -> (f64, f64) {
    let mut total = 0.0;
    let mut nearest = (f64::MAX, 0.0);
    for segment in line.windows(2) {
        let a = point(segment[0]);
        let b = point(segment[1]);
        let delta = [b[0] - a[0], b[1] - a[1]];
        let squared = delta[0] * delta[0] + delta[1] * delta[1];
        let length = squared.sqrt();
        let fraction = if squared == 0.0 {
            0.0
        } else {
            ((position[0] - a[0]) * delta[0] + (position[1] - a[1]) * delta[1]) / squared
        }
        .clamp(0.0, 1.0);
        let dx = position[0] - a[0] - delta[0] * fraction;
        let dy = position[1] - a[1] - delta[1] * fraction;
        let distance = dx * dx + dy * dy;
        if distance < nearest.0 {
            nearest = (distance, total + length * fraction);
        }
        total += length;
    }
    (if total > 0.0 { nearest.1 / total } else { 0.0 }, nearest.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bota_proto::MapId;

    #[test]
    fn a_creep_in_range_of_two_full_map_lanes_only_advances_the_closest() {
        let map = bota_core::map_of(MapId(0));
        let top = bota_core::rules::LANE_TOP;
        let mid = bota_core::rules::LANE_MID;
        let bot = bota_core::rules::LANE_BOT;
        let top_line = bota_core::lane_polyline(map, top);
        let mid_line = bota_core::lane_polyline(map, mid);
        let bot_line = bota_core::lane_polyline(map, bot);
        let position = top_line
            .windows(2)
            .flat_map(|pair| {
                [64, 128, 256, 512, 768, 1024].map(|distance| {
                    bota_core::point_along(pair[0], pair[1], bota_proto::Fixed::from_int(distance))
                })
            })
            .find(|&point| {
                let mid_distance = along(&mid_line, point).1;
                (1.0..1_000_000.0).contains(&mid_distance) && along(&bot_line, point).1 > 1.0
            })
            .expect("full-map lanes approach each other in base");
        assert!(belongs_to_lane(
            top,
            position,
            along(&top_line, position).1,
            &[(mid, mid_line.clone()), (bot, bot_line.clone())]
        ));
        assert!(!belongs_to_lane(
            mid,
            position,
            along(&mid_line, position).1,
            &[(top, top_line), (bot, bot_line)]
        ));
    }

    #[test]
    fn an_observed_lane_with_no_wave_uses_only_its_furthest_living_tower() {
        use crate::api::guard_tests::Rig;
        let mut rig = Rig::new(|snapshot, _| {
            let outer = snapshot
                .map
                .radiant_towers
                .iter()
                .find(|&&(lane, tier, _)| lane == bota_core::rules::LANE_MID && tier == 1)
                .unwrap()
                .2;
            snapshot
                .units
                .iter_mut()
                .find(|unit| {
                    unit.unit.kind == UnitKind::Tower
                        && unit.unit.team == Team::Radiant
                        && unit.unit.pos == outer
                })
                .unwrap()
                .unit
                .hp = 0;
        });
        rig.run("local t=GetTower(GetTeam(), TOWER_MID_2); local proj=GetLocationAlongLane(LANE_MID, GetAmountAlongLane(LANE_MID, t:GetLocation()).amount); local front=GetLaneFrontLocation(GetTeam(), LANE_MID, 0); assert(t and ((front.x-proj.x)^2+(front.y-proj.y)^2)^0.5 < 1)").unwrap();
    }
}
