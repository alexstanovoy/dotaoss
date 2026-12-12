//! Bounded circle and segment projection queries over visible positions and their linear predictions.

#![allow(
    clippy::float_arithmetic,
    reason = "circle intersection candidates and line projections use finite binary64 coordinates"
)]

use bota_bot::geometry::{extrapolated, best_circle, point, Point, squared};

use bota_client_core::VelocityEstimate;
use bota_proto::{UnitKind, Vec2};
use luagee::{Args, Lua, LuaError, Value, Vm};

use super::{
    context::{ApiContext, register_global, register_unit},
    globals::{boolean, integer},
};
use crate::{
    BindingError,
    vector::{self, Vectors},
};

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_unit(lua, context, "FindAoELocation", aoe)?;
    register_global(lua, context, "PointToLineDistance", point_to_line)
}

/// What a script sees at `point`: its coordinates and no height.
fn script_vector(vectors: Vectors, vm: &mut Vm, point: Point) -> Result<Value, LuaError> {
    let origin = point_of_origin();
    vectors.value(vm, [point[0] - origin[0], point[1] - origin[1], 0.0])
}

fn point_of_origin() -> Point {
    point(vector::origin())
}

/// [`extrapolated`] as the vector a script reads.
pub(super) fn extrapolated_vector(
    vectors: Vectors,
    vm: &mut Vm,
    position: Vec2,
    velocity: Option<VelocityEstimate>,
    delay: f64,
) -> Result<Value, LuaError> {
    script_vector(vectors, vm, extrapolated(position, velocity, delay))
}

/// Dota 7.42a (runs p6aoe and p6aoe2) names no place when nothing is in reach: the target is the zero vector.
fn aoe_result(
    vm: &mut Vm,
    vectors: Vectors,
    count: usize,
    target: Point,
) -> Result<usize, LuaError> {
    let table = vm.new_table()?;
    vm.raw_set_field(table, b"count", Value::Number(count as f64))?;
    let loc = match count {
        0 => vectors.value(vm, [0.0; 3])?,
        _ => script_vector(vectors, vm, target)?,
    };
    vm.raw_set_field(table, b"targetloc", loc)?;
    vm.results(&[Value::Table(table)])
}

fn aoe(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let own = context.receiver(vm, args)?;
    let enemies = boolean(vm, args, 1)?;
    let heroes = boolean(vm, args, 2)?;
    let [base_x, base_y, _] = vector::read(vm, vm.arg(args, 3))?;
    let origin = point_of_origin();
    let base = [base_x + origin[0], base_y + origin[1]];
    let range = vector::number(vm, args, 4)?.clamp(0.0, 32767.0);
    let radius = vector::number(vm, args, 5)?.clamp(0.0, 1600.0);
    let delay = vector::float(vm, args, 6)?;
    let health = integer(vm, args, 7)?;
    let state = context.state.borrow();
    let Some(unit) = state.or_stale_unit(vm, state.unit(own).map(Some), None)? else {
        return aoe_result(vm, context.vectors, 0, base);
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
            || (!state.workshop_layout && other.id == own)
            || other.hp <= 0
            || (other.team != unit.team) != enemies
            || !kind
            || (health > 0 && i64::from(other.hp) > health)
        {
            continue;
        }
        let position = extrapolated(known.last_visible.1, known.velocity, delay);
        if squared(base, position) <= (range + radius).powi(2) {
            points.push(position);
        }
    }
    let (target, count) = best_circle(base, range, radius, &points, &mut |fuel| {
        vm.charge_fuel(fuel)
    })?;
    aoe_result(vm, context.vectors, count, target)
}

fn point_to_line(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(32)?;
    let a = vector::read(vm, vm.arg(args, 0))?;
    let b = vector::read(vm, vm.arg(args, 1))?;
    let p = vector::read(vm, vm.arg(args, 2))?;
    let delta = [b[0] - a[0], b[1] - a[1]];
    let toward = [p[0] - a[0], p[1] - a[1]];
    let squared = delta[0] * delta[0] + delta[1] * delta[1];
    let along = if squared > 0.0 {
        (delta[0] * toward[0] + delta[1] * toward[1]) / squared
    } else {
        0.0
    };
    let fraction = along.clamp(0.0, 1.0);
    let point = std::array::from_fn(|index| a[index] + (b[index] - a[index]) * fraction);
    let distance = crate::math::hypot(p[0] - point[0], p[1] - point[1]);
    if !along.is_finite() || !distance.is_finite() {
        return Err(vm.error("point projection is not finite"));
    }
    let point = context.vectors.value(vm, point)?;
    vm.pin(point)?;
    let result = (|| {
        let table = vm.new_table()?;
        for (name, value) in [
            (
                b"within".as_slice(),
                Value::Boolean((0.0..=1.0).contains(&along)),
            ),
            (b"distance", Value::Number(distance)),
            (b"point", point),
        ] {
            vm.raw_set_field(table, name, value)?;
        }
        vm.results(&[Value::Table(table)])
    })();
    vm.unpin(point)?;
    result
}
