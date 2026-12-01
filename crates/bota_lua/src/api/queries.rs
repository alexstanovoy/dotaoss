#![allow(
    clippy::float_arithmetic,
    reason = "finite script geometry is converted to protocol fixed point at the boundary"
)]

use bota_proto::{UnitKind, Vec2};

use super::context::{ApiContext, register_globals, register_named_units, register_units};
use super::globals::{boolean, distance, integer, push_unit_handles};
use super::*;

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_named_units(
        lua,
        context,
        &[
            "GetNearbyHeroes",
            "GetNearbyCreeps",
            "GetNearbyTowers",
            "GetNearbyBarracks",
        ],
        nearby,
    )?;
    register_units(
        lua,
        context,
        &[
            ("DistanceFromFountain", fountain_distance),
            ("FindAoELocation", aoe),
        ],
    )?;
    register_globals(
        lua,
        context,
        &[
            ("GetTower", get_tower),
            ("GetLocationAlongLane", location_along_lane),
        ],
    )
}

fn nearby(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    name: &'static str,
) -> Result<usize, LuaError> {
    let own = context.receiver(vm, args)?;
    let radius = vector::number(vm, args, 1)?.clamp(0.0, 1600.0);
    let enemies = boolean(vm, args, 2)?;
    let mode = if name == "GetNearbyHeroes" {
        integer(vm, args, 3)?
    } else {
        0
    };
    let mut state = context.state.borrow_mut();
    let snapshot = state.snapshot(vm)?;
    let length = snapshot.units.len() as u64;
    let Some(unit) = state.unit(own) else {
        if state.workshop_layout || state.is_dead_ally(own) {
            vm.charge_fuel(1 + length * (1 + u64::from(length.max(1).ilog2())) / 4)?;
            let table = vm.new_table()?;
            return vm.results(&[Value::Table(table)]);
        }
        return Err(vm.error("unit is no longer known"));
    };
    vm.charge_fuel(1 + length * (1 + u64::from(length.max(1).ilog2())) / 4)?;
    let mut found: Vec<_> = snapshot
        .units
        .iter()
        .filter(|known| {
            let other = &known.unit;
            let kind = match name {
                "GetNearbyHeroes" => other.kind == UnitKind::Hero,
                "GetNearbyCreeps" => bota_core::UNIT_KINDS[other.kind as usize].creep,
                "GetNearbyBarracks" => other.kind == UnitKind::Barracks,
                _ => other.kind == UnitKind::Tower,
            };
            let matches_mode = enemies
                || mode == 0
                || other
                    .owner
                    .and_then(|slot| state.seat_index(slot))
                    .is_some_and(|index| {
                        i64::from(crate::team::engine_mode(state.bots[index].mode)) == mode
                    });
            known.visible
                && other.id != own
                && other.hp > 0
                && kind
                && matches_mode
                && (other.team != unit.team) == enemies
                && distance(other.pos, unit.pos) <= radius
        })
        .map(|known| (known.unit.pos.distance_squared(unit.pos), known.unit.id))
        .collect();
    found.sort_unstable();
    push_unit_handles(vm, &mut state, found.into_iter().map(|(_, id)| id))
}

fn location_along_lane(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let state = context.state.borrow();
    let lane = integer(vm, args, 0)?;
    let amount = vector::number(vm, args, 1)?.clamp(0.0, 1.0);
    let snapshot = state.snapshot(vm)?;
    let lane = lane_id(lane)
        .filter(|&lane| lane < snapshot.map.lanes)
        .ok_or_else(|| vm.error("lane is not on this map"))?;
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

fn get_tower(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let team = match integer(vm, args, 0)? {
        2 => Team::Radiant,
        3 => Team::Dire,
        _ => return vm.results(&[Value::Nil]),
    };
    let tower = integer(vm, args, 1)?;
    let mut state = context.state.borrow_mut();
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel(1 + snapshot.units.len() as u64 / 8)?;
    let towers = if team == Team::Radiant {
        snapshot.map.radiant_towers
    } else {
        snapshot.map.dire_towers
    };
    let position = tower_position(towers, tower);
    let id = snapshot
        .units
        .iter()
        .find(|known| {
            known.visible
                && known.unit.kind == UnitKind::Tower
                && known.unit.team == team
                && Some(known.unit.pos) == position
                && known.unit.hp > 0
        })
        .map(|known| known.unit.id);
    let value = state.handle(vm, id)?;
    vm.results(&[value])
}

fn fountain_distance(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    let (pos, team) = if let Some(unit) = state.unit(id) {
        (unit.pos, unit.team)
    } else if let Some((player, pos)) = state.dead_ally_pos(id) {
        (pos, player.team)
    } else if state.workshop_layout {
        (vector::origin(), state.team)
    } else {
        return Err(vm.error("unit is no longer known"));
    };
    vm.results(&[Value::Number(distance(
        pos,
        bota_core::fountain_pos(snapshot.map, team),
    ))])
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

fn tower_position(towers: &[(u8, u8, Vec2)], tower: i64) -> Option<Vec2> {
    match tower {
        0..=8 => {
            let lane = lane_id(tower / 3 + 1)?;
            let tier = u8::try_from(tower % 3 + 1).ok()?;
            towers
                .iter()
                .find(|&&(l, t, _)| l == lane && t == tier)
                .map(|&(_, _, position)| position)
        }
        9..=10 => towers
            .iter()
            .filter(|&&(_, tier, _)| tier == 4)
            .nth(usize::try_from(tower - 9).ok()?)
            .map(|&(_, _, position)| position),
        _ => None,
    }
}

pub(super) fn lane_length(line: &[Vec2]) -> f64 {
    line.windows(2)
        .map(|points| distance(points[0], points[1]))
        .sum()
}

pub(super) fn lane_position(line: &[Vec2], mut remaining: f64) -> Vec2 {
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

fn aoe_result(
    vm: &mut Vm,
    vectors: Vectors,
    count: usize,
    target: Option<Vec2>,
) -> Result<usize, LuaError> {
    let table = vm.new_table()?;
    vm.raw_set_field(table, b"count", Value::Number(count as f64))?;
    let loc = match target {
        Some(target) => vectors.location(vm, target)?,
        None => vectors.value(vm, [0.0; 3])?,
    };
    vm.raw_set_field(table, b"targetloc", loc)?;
    vm.results(&[Value::Table(table)])
}

fn aoe(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let own = context.receiver(vm, args)?;
    let enemies = boolean(vm, args, 1)?;
    let heroes = boolean(vm, args, 2)?;
    let base = vector::position(vm, vm.arg(args, 3))?;
    let range = vector::number(vm, args, 4)?.clamp(0.0, 32767.0);
    let radius = vector::number(vm, args, 5)?.clamp(0.0, 1600.0);
    let delay = vector::number(vm, args, 6)?.max(0.0);
    let health = integer(vm, args, 7)?;
    let state = context.state.borrow();
    let Some(unit) = state.unit(own) else {
        if state.workshop_layout {
            return aoe_result(vm, context.vectors, 0, None);
        }
        return Err(vm.error("unit is no longer known"));
    };
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel(1 + snapshot.units.len() as u64 / 4)?;
    let mut points = Vec::with_capacity(snapshot.units.len());
    for known in &snapshot.units {
        let other = &known.unit;
        let kind = if heroes {
            other.kind == UnitKind::Hero
        } else {
            bota_core::kind_def(other.kind).creep
        };
        if !known.visible
            || other.id == own
            || other.hp <= 0
            || (other.team != unit.team) != enemies
            || !kind
            || (health > 0 && i64::from(other.hp) > health)
        {
            continue;
        }
        let position = super::geometry::project(known.last_visible.1, known.velocity, delay)
            .ok_or_else(|| vm.error("predicted location is outside protocol coordinates"))?;
        if distance(base, position) <= range + radius {
            points.push(position);
        }
    }
    let (target, count) =
        super::geometry::best_circle(base, range, radius, &points, &mut |fuel| {
            vm.charge_fuel(fuel)
        })?;
    aoe_result(vm, context.vectors, count, Some(target))
}
