//! Bounded circle and segment projection queries over visible protocol positions.

#![allow(
    clippy::float_arithmetic,
    reason = "circle intersection candidates and line projections use finite binary64 coordinates"
)]

use bota_proto::{Fixed, UnitKind, Vec2};
use luagee::{Args, Lua, LuaError, Value, Vm};

use super::{
    context::{ApiContext, register_global, register_unit},
    globals::{boolean, distance, fixed_f64, integer},
};
use crate::{
    BindingError,
    vector::{self, Vectors},
};

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_unit(lua, context, "FindAoELocation", aoe)?;
    register_global(lua, context, "PointToLineDistance", point_to_line)
}

type Point = [f64; 2];

fn point(value: Vec2) -> Point {
    [fixed_f64(value.x), fixed_f64(value.y)]
}

fn fixed(value: Point) -> Option<Vec2> {
    let component = |number: f64| {
        let raw = (number * 65536.0).round_ties_even();
        (raw.is_finite() && raw >= f64::from(i32::MIN) && raw <= f64::from(i32::MAX))
            .then_some(Fixed { raw: raw as i32 })
    };
    Some(Vec2 {
        x: component(value[0])?,
        y: component(value[1])?,
    })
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
    units: &'a [Vec2],
    best: (Vec2, usize),
}

impl CircleSearch<'_> {
    fn consider(
        &mut self,
        candidate: Point,
        charge: &mut impl FnMut(u64) -> Result<(), LuaError>,
    ) -> Result<(), LuaError> {
        charge(1)?;
        let Some(candidate) = fixed(candidate) else {
            return Ok(());
        };
        let candidate_point = point(candidate);
        if squared(self.origin, candidate_point) > self.range * self.range {
            return Ok(());
        }
        // Only reachable candidates scan targets, and that scan is paid before it runs.
        charge(self.units.len() as u64)?;
        let count = self
            .units
            .iter()
            .filter(|&&unit| squared(point(unit), candidate_point) <= self.radius * self.radius)
            .count();
        if count > self.best.1
            || (count == self.best.1
                && (candidate.x.raw, candidate.y.raw) < (self.best.0.x.raw, self.best.0.y.raw))
        {
            self.best = (candidate, count);
        }
        Ok(())
    }
}

fn best_circle(
    base: Vec2,
    range: f64,
    radius: f64,
    units: &[Vec2],
    charge: &mut impl FnMut(u64) -> Result<(), LuaError>,
) -> Result<(Vec2, usize), LuaError> {
    let origin = point(base);
    let mut search = CircleSearch {
        origin,
        range,
        radius,
        units,
        best: (base, 0),
    };
    search.consider(origin, charge)?;
    for (index, &unit) in units.iter().enumerate() {
        // Fixed-size intersection arithmetic is independent of the following containment scans.
        charge(8)?;
        let center = point(unit);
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
            if let Some(points) = intersections(center, radius, point(other), radius) {
                for point in points {
                    search.consider(point, charge)?;
                }
            }
        }
    }
    Ok(search.best)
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
    let Some(unit) = state.or_stale_unit(vm, state.unit(own).map(Some), None)? else {
        return aoe_result(vm, context.vectors, 0, None);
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
        let position = bota_client_core::project_observed_position(
            known.last_visible.1,
            known.velocity,
            delay,
        )
        .ok_or_else(|| vm.error("predicted location is outside protocol coordinates"))?;
        if distance(base, position) <= range + radius {
            points.push(position);
        }
    }
    let (target, count) = best_circle(base, range, radius, &points, &mut |fuel| {
        vm.charge_fuel(fuel)
    })?;
    aoe_result(vm, context.vectors, count, Some(target))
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
