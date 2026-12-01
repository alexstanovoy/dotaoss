//! Planar distance queries over the same received positions as GetLocation.

use super::context::{ApiContext, register_global, register_unit};
use crate::{BindingError, vector};
use bota_proto::{EntityId, Vec2};
use luagee::{Args, Lua, LuaError, Value, Vm};

#[derive(Clone, Copy)]
enum Query {
    Location,
    LocationSquared,
    UnitsSquared,
}
enum Destination {
    Point(Vec2),
    Unit(EntityId),
}

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_global(lua, context, "GetUnitToLocationDistance", location)?;
    register_global(
        lua,
        context,
        "GetUnitToLocationDistanceSqr",
        location_squared,
    )?;
    register_global(lua, context, "GetUnitToUnitDistanceSqr", units_squared)?;
    register_unit(lua, context, "IsFacingLocation", facing_location)
}

#[expect(
    clippy::float_arithmetic,
    reason = "convert a Lua angle in degrees to engine angle units"
)]
fn facing_location(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let target = vector::position(vm, vm.arg(args, 1))?;
    let degrees = vector::number(vm, args, 2)?;
    if !(0.0..=180.0).contains(&degrees) {
        return Err(vm.arg_error(args, 2, "angle must be in 0..180 degrees"));
    }
    let state = context.state.borrow();
    let snapshot = state
        .snapshot
        .as_ref()
        .ok_or_else(|| vm.error("a current view is required"))?;
    let unit_lookup = 1 + u64::from(snapshot.units.len().max(1).ilog2());
    vm.charge_fuel(16 + unit_lookup)?;
    let Some(known) = state.visible_unit(id).filter(|known| known.unit.hp > 0) else {
        return vm.results(&[Value::Boolean(false)]);
    };
    let unit = &known.unit;
    let faces = unit.pos == target || {
        let angle = bota_core::facing_towards(unit.pos, target);
        let gap = f64::from(bota_core::facing_gap(unit.facing, angle));
        gap <= degrees * (65536.0 / 360.0)
    };
    vm.results(&[Value::Boolean(faces)])
}
fn location(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    query(context, vm, args, Query::Location)
}
fn location_squared(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    query(context, vm, args, Query::LocationSquared)
}
fn units_squared(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    query(context, vm, args, Query::UnitsSquared)
}

#[expect(
    clippy::float_arithmetic,
    reason = "API distances use floating world units; integer coordinates are widened before subtraction and squaring"
)]
fn squared(a: Vec2, b: Vec2) -> f64 {
    let x = f64::from(a.x.raw) - f64::from(b.x.raw);
    let y = f64::from(a.y.raw) - f64::from(b.y.raw);
    (x * x + y * y) / 4294967296.0
}

fn query(context: &ApiContext, vm: &mut Vm, args: Args, kind: Query) -> Result<usize, LuaError> {
    let id = context.unit_id(vm, args, 0)?;
    let destination = match kind {
        Query::UnitsSquared => Destination::Unit(context.unit_id(vm, args, 1)?),
        Query::Location | Query::LocationSquared => {
            Destination::Point(vector::position(vm, vm.arg(args, 1))?)
        }
    };
    let state = context.state.borrow();
    let snapshot = state
        .snapshot
        .as_ref()
        .ok_or_else(|| vm.error("a current view is required"))?;
    let lookups = if matches!(kind, Query::UnitsSquared) {
        2
    } else {
        1
    };
    let unit_lookup = 1 + u64::from(snapshot.units.len().max(1).ilog2());
    vm.charge_fuel(8 + lookups * (unit_lookup + snapshot.players.len() as u64))?;
    let position_of = |id| {
        if state.workshop_layout {
            state.askable(id).then(|| state.position(id)).flatten()
        } else {
            state.position(id)
        }
    };
    let a = match position_of(id) {
        Some(position) => position,
        None if state.workshop_layout => return vm.results(&[Value::Number(0.0)]),
        None => return Err(vm.error("unit is no longer known")),
    };
    let b = match destination {
        Destination::Point(point) => point,
        Destination::Unit(id) => match position_of(id) {
            Some(position) => position,
            None if state.workshop_layout => return vm.results(&[Value::Number(0.0)]),
            None => return Err(vm.error("unit is no longer known")),
        },
    };
    let distance = squared(a, b);
    vm.results(&[Value::Number(if matches!(kind, Query::Location) {
        distance.sqrt()
    } else {
        distance
    })])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn squared_distance_widens_both_raw_axes_before_subtraction_and_summing() {
        let high = Vec2 {
            x: bota_proto::Fixed { raw: i32::MAX },
            y: bota_proto::Fixed { raw: i32::MAX },
        };
        let low = Vec2 {
            x: bota_proto::Fixed { raw: i32::MIN },
            y: bota_proto::Fixed { raw: i32::MIN },
        };
        assert_eq!(squared(high, low), 8589934588.0);
        assert_eq!(squared(low, high), 8589934588.0);
    }
}
