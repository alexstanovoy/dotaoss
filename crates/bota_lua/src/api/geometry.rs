//! Bounded circle and segment projection queries over visible positions and their linear predictions.

#![allow(
    clippy::float_arithmetic,
    reason = "circle intersection candidates and line projections use finite binary64 coordinates"
)]

use std::cmp::Ordering;

use bota_client_core::VelocityEstimate;
use bota_proto::{UnitKind, Vec2};
use luagee::{Args, Lua, LuaError, Value, Vm};

use super::{
    context::{ApiContext, register_global, register_unit},
    globals::{boolean, fixed_f64, integer},
};
use crate::{
    BindingError,
    vector::{self, Vectors},
};

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_unit(lua, context, "FindAoELocation", aoe)?;
    register_global(lua, context, "PointToLineDistance", point_to_line)
}

/// A position in the protocol's plane (the script's coordinates shifted by [`vector::origin`]). Predictions and
/// search results are not bounded by the protocol's fixed-point range: Dota 7.42a answers for places far off its map.
type Point = [f64; 2];

fn point(value: Vec2) -> Point {
    [fixed_f64(value.x), fixed_f64(value.y)]
}

/// The point on the protocol's 1/65536 grid nearest `value`, or none where a coordinate is not finite.
fn snap(value: Point) -> Option<Point> {
    let component = |number: f64| {
        let snapped = (number * 65536.0).round_ties_even() / 65536.0;
        snapped.is_finite().then_some(snapped)
    };
    Some([component(value[0])?, component(value[1])?])
}

/// What a script sees at `point`: its coordinates and no height.
fn script_vector(vectors: Vectors, vm: &mut Vm, point: Point) -> Result<Value, LuaError> {
    let origin = point_of_origin();
    vectors.value(vm, [point[0] - origin[0], point[1] - origin[1], 0.0])
}

fn point_of_origin() -> Point {
    point(vector::origin())
}

/// Where Dota 7.42a puts a unit `delay` seconds on: `position + velocity * delay`, in the plane and bounded by
/// nothing. A prediction far off the map is a point like any other, a negative delay looks back, and a delay that is
/// not finite gives coordinates that are not (a unit with no observed motion has zero velocity, so its coordinates are
/// not numbers then).
pub(super) fn extrapolated(
    position: Vec2,
    velocity: Option<VelocityEstimate>,
    delay: f64,
) -> Point {
    let per_second = |delta: bota_proto::Fixed, ticks: u32| {
        fixed_f64(delta) * f64::from(bota_core::rules::TICKS_PER_SECOND) / f64::from(ticks)
    };
    let [x, y] = match velocity.filter(|estimate| estimate.elapsed_ticks > 0) {
        Some(estimate) => [
            per_second(estimate.delta.x, estimate.elapsed_ticks),
            per_second(estimate.delta.y, estimate.elapsed_ticks),
        ],
        None => [0.0; 2],
    };
    let position = point(position);
    [position[0] + x * delay, position[1] + y * delay]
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

fn squared(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)
}

fn intersections(a: Point, ar: f64, b: Point, br: f64) -> Option<[Point; 2]> {
    let distance = squared(a, b).sqrt();
    if distance == 0.0 || distance > ar + br || distance < (ar - br).abs() {
        return None;
    }
    let along = (ar * ar - br * br + distance * distance) / (2.0 * distance);
    let height = (ar * ar - along * along).max(0.0).sqrt();
    let direction = [(b[0] - a[0]) / distance, (b[1] - a[1]) / distance];
    let middle = [a[0] + along * direction[0], a[1] + along * direction[1]];
    Some([
        [
            middle[0] - height * direction[1],
            middle[1] + height * direction[0],
        ],
        [
            middle[0] + height * direction[1],
            middle[1] - height * direction[0],
        ],
    ])
}

struct CircleSearch<'a> {
    origin: Point,
    range: f64,
    radius: f64,
    units: &'a [Point],
    best: (Point, usize),
}

impl CircleSearch<'_> {
    fn consider(
        &mut self,
        candidate: Point,
        charge: &mut impl FnMut(u64) -> Result<(), LuaError>,
    ) -> Result<(), LuaError> {
        charge(1)?;
        let Some(candidate) = snap(candidate) else {
            return Ok(());
        };
        if squared(self.origin, candidate) > self.range * self.range {
            return Ok(());
        }
        // Only reachable candidates scan targets, and that scan is paid before it runs.
        charge(self.units.len() as u64)?;
        let count = self
            .units
            .iter()
            .filter(|&&unit| squared(unit, candidate) <= self.radius * self.radius)
            .count();
        let (best, best_count) = self.best;
        if count > best_count
            || (count == best_count
                && (candidate[0], candidate[1])
                    .partial_cmp(&(best[0], best[1]))
                    .is_some_and(Ordering::is_lt))
        {
            self.best = (candidate, count);
        }
        Ok(())
    }
}

fn best_circle(
    origin: Point,
    range: f64,
    radius: f64,
    units: &[Point],
    charge: &mut impl FnMut(u64) -> Result<(), LuaError>,
) -> Result<(Point, usize), LuaError> {
    let mut search = CircleSearch {
        origin,
        range,
        radius,
        units,
        best: (origin, 0),
    };
    search.consider(origin, charge)?;
    for (index, &unit) in units.iter().enumerate() {
        // Fixed-size intersection arithmetic is independent of the following containment scans.
        charge(8)?;
        let center = unit;
        search.consider(center, charge)?;
        let distance = squared(origin, center).sqrt();
        if distance > 0.0 {
            let ratio = (range / distance).min(1.0);
            search.consider(
                [
                    origin[0] + (center[0] - origin[0]) * ratio,
                    origin[1] + (center[1] - origin[1]) * ratio,
                ],
                charge,
            )?;
        }
        if let Some(points) = intersections(origin, range, center, radius) {
            for point in points {
                search.consider(point, charge)?;
            }
        }
        for &other in &units[..index] {
            charge(8)?;
            if let Some(points) = intersections(center, radius, other, radius) {
                for point in points {
                    search.consider(point, charge)?;
                }
            }
        }
    }
    Ok(search.best)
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
