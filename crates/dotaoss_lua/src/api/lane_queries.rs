//! Lane geometry and lane fronts derived from the client's own observations, never hidden units.
#![expect(
    clippy::float_arithmetic,
    reason = "the API returns normalized geometry of the configured lane"
)]

use crate::engine::{Args, Lua, LuaError, Value, Vm};
use dotaoss_bot_sdk::{
    geometry::point,
    lanes::{along_point, cached_front, lane_length, lane_position, offset_position},
};
use dotaoss_proto::Team;

use super::{
    context::{ApiContext, register_globals},
    globals::{boolean, bounded_integer},
};
use crate::{BindingError, vector};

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
        1 => Some(dotaoss_core::rules::LANE_TOP),
        2 => Some(dotaoss_core::rules::LANE_MID),
        3 => Some(dotaoss_core::rules::LANE_BOT),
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
    let line = dotaoss_core::lane_polyline(snapshot.map, lane);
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
    let line = dotaoss_core::lane_polyline(map, lane);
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
        |work| vm.charge_fuel(work),
        snapshot,
        team,
        lane,
        ignore_towers,
        offset.is_some(),
        super::CALL_FUEL,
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

#[cfg(test)]
mod tests {
    use super::*;
    use dotaoss_proto::UnitKind;

    #[test]
    fn an_observed_lane_with_no_wave_uses_only_its_furthest_living_tower() {
        use crate::api::guard_tests::Rig;
        let mut rig = Rig::new(|snapshot, _| {
            let outer = snapshot
                .map
                .radiant_towers
                .iter()
                .find(|&&(lane, tier, _)| lane == dotaoss_core::rules::LANE_MID && tier == 1)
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
