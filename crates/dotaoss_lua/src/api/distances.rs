//! Planar distance and facing queries over the same received positions as GetLocation.

use crate::engine::{Args, Lua, LuaError, Value, Vm};
use dotaoss_proto::{Angle, EntityId, Fixed, Vec2};

use super::{
    context::{ApiContext, register_global, register_tagged_globals, register_units},
    globals::distance,
    null_handles::unit_or_null,
};
use crate::{BindingError, state::State, vector};

#[derive(Clone, Copy)]
enum Query {
    Location,
    LocationSquared,
    UnitsSquared,
}

enum Destination {
    /// Script coordinates as the script wrote them, however far off the map.
    Point([f64; 2]),
    Unit(Option<EntityId>),
}

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_tagged_globals(
        lua,
        context,
        &[
            ("GetUnitToLocationDistance", Query::Location),
            ("GetUnitToLocationDistanceSqr", Query::LocationSquared),
            ("GetUnitToUnitDistanceSqr", Query::UnitsSquared),
        ],
        query,
    )?;
    register_global(lua, context, "GetUnitToUnitDistance", unit_distance)?;
    register_units(
        lua,
        context,
        &[
            ("IsFacingLocation", facing_location),
            ("DistanceFromFountain", fountain_distance),
            ("DistanceFromSecretShop", secret_distance),
            ("DistanceFromSideShop", side_distance),
        ],
    )
}

/// Whether a facing lies within `degrees` of the direction to a point the protocol cannot name. Dota 7.42a (round-5
/// run p6loc) answered false for an infinite or NaN place and by the plain angle for every finite one.
#[expect(
    clippy::float_arithmetic,
    reason = "the direction to a far point is an angle in floating world units"
)]
fn faces_far_point(from: Vec2, facing: Angle, [x, y]: [f64; 2], degrees: f64) -> bool {
    let dx = x - (f64::from(from.x.raw) / 65536.0 - 9216.0);
    let dy = y - (f64::from(from.y.raw) / 65536.0 - 9216.0);
    if !(dx.is_finite() && dy.is_finite()) {
        return false;
    }
    // Only the direction matters: scale it into the protocol's integers and read it as any facing is.
    let scale = dx.abs().max(dy.abs());
    let reach = |delta: f64| Fixed {
        raw: (delta / scale * 1_000_000_000.0).round_ties_even() as i32,
    };
    let wanted = dotaoss_core::facing_towards(
        Vec2::default(),
        Vec2 {
            x: reach(dx),
            y: reach(dy),
        },
    );
    f64::from(dotaoss_core::facing_gap(facing, wanted)) <= degrees * (65536.0 / 360.0)
}

#[expect(
    clippy::float_arithmetic,
    reason = "convert a Lua angle in degrees to engine angle units"
)]
fn facing_location(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let target = vector::plane(vm, vm.arg(args, 1))?;
    let degrees = vector::number(vm, args, 2)?;
    let state = context.state.borrow();
    if !state.workshop_layout && !(0.0..=180.0).contains(&degrees) {
        return Err(vm.arg_error(args, 2, "angle must be in 0..180 degrees"));
    }
    let snapshot = state.snapshot(vm)?;
    let unit_lookup = 1 + u64::from(snapshot.units.len().max(1).ilog2());
    vm.charge_fuel(16 + unit_lookup)?;
    if degrees < 0.0 {
        return vm.results(&[Value::Boolean(false)]);
    }
    let Some(known) = state.visible_unit(id).filter(|known| known.unit.hp > 0) else {
        return vm.results(&[Value::Boolean(false)]);
    };
    let unit = &known.unit;
    let faces = match vector::snapped(target) {
        Some(target) => {
            unit.pos == target || {
                let angle = dotaoss_core::facing_towards(unit.pos, target);
                let gap = f64::from(dotaoss_core::facing_gap(unit.facing, angle));
                gap <= degrees * (65536.0 / 360.0)
            }
        }
        None => faces_far_point(unit.pos, unit.facing, target, degrees),
    };
    vm.results(&[Value::Boolean(faces)])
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

/// The squared distance to a point the protocol cannot name: Dota's plain float answer, NaN and infinity included
/// (round-5 run p6loc).
#[expect(
    clippy::float_arithmetic,
    reason = "API distances use floating world units"
)]
fn squared_to_far_point(a: Vec2, [x, y]: [f64; 2]) -> f64 {
    let dx = x - (f64::from(a.x.raw) / 65536.0 - 9216.0);
    let dy = y - (f64::from(a.y.raw) / 65536.0 - 9216.0);
    dx * dx + dy * dy
}

fn query(context: &ApiContext, vm: &mut Vm, args: Args, kind: Query) -> Result<usize, LuaError> {
    let id = unit_or_null(context, vm, args, 0)?;
    let destination = match kind {
        Query::UnitsSquared => Destination::Unit(unit_or_null(context, vm, args, 1)?),
        Query::Location | Query::LocationSquared => {
            Destination::Point(vector::plane(vm, vm.arg(args, 1))?)
        }
    };
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    let lookups = if matches!(kind, Query::UnitsSquared) {
        2
    } else {
        1
    };
    let unit_lookup = 1 + u64::from(snapshot.units.len().max(1).ilog2());
    vm.charge_fuel(8 + lookups * (unit_lookup + snapshot.players.len() as u64))?;
    // Dota answers 0 for the null handle and for a unit it cannot see.
    let Some(a) = locate(&state, vm, id)? else {
        return vm.results(&[Value::Number(0.0)]);
    };
    let distance = match destination {
        Destination::Point(plane) => match vector::snapped(plane) {
            Some(b) => squared(a, b),
            None => squared_to_far_point(a, plane),
        },
        Destination::Unit(id) => {
            let Some(pos) = locate(&state, vm, id)? else {
                return vm.results(&[Value::Number(0.0)]);
            };
            squared(a, pos)
        }
    };
    vm.results(&[Value::Number(if matches!(kind, Query::Location) {
        distance.sqrt()
    } else {
        distance
    })])
}

/// Where `id` stands as far as this seat may ask, nothing for the null handle.
fn locate(state: &State, vm: &mut Vm, id: Option<EntityId>) -> Result<Option<Vec2>, LuaError> {
    let Some(id) = id else { return Ok(None) };
    state.or_stale_unit(vm, state.askable_position(id).map(Some), None)
}

/// Preserves exact `isqrt64 / 65536.0` rounding and strict non-Workshop `unit()` check. A Workshop pack may pass
/// nil, which Dota reads as the null handle and answers with 0.
fn unit_distance(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let state = context.state.borrow();
    vm.charge_fuel(1 + 2 * crate::state::HANDLE_FUEL)?;
    let operand = |value: Value| match state.id(value) {
        Some(id) => Some(Some(id)),
        None if value == Value::Nil && state.workshop_layout => Some(None),
        None => None,
    };
    let (Some(first_id), Some(second_id)) = (operand(vm.arg(args, 0)), operand(vm.arg(args, 1)))
    else {
        return Err(vm.error("two unit handles expected"));
    };
    let pos = |id: Option<EntityId>| {
        let id = id?;
        if state.workshop_layout {
            state.askable(id).then(|| state.position(id)).flatten()
        } else {
            state.unit(id).map(|unit| unit.pos)
        }
    };
    let value = match (pos(first_id), pos(second_id)) {
        (Some(a), Some(b)) => distance(a, b),
        _ if state.workshop_layout => 0.0,
        _ => return Err(vm.error("two unit handles expected")),
    };
    vm.results(&[Value::Number(value)])
}

fn fountain_distance(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    let observed = state
        .unit(id)
        .map(|unit| (unit.pos, unit.team))
        .or_else(|| {
            state
                .dead_ally_pos(id)
                .map(|(player, pos)| (pos, player.team))
        })
        .or_else(|| {
            state
                .ally_courier_last_seen(id)
                .map(|(pos, _)| (pos, state.team))
        });
    let (pos, team) = state.or_stale_unit(vm, observed, (vector::origin(), state.team))?;
    let centre_distance = distance(pos, dotaoss_core::fountain_pos(snapshot.map, team));
    vm.results(&[Value::Number(distance_from_fountain_area(centre_distance))])
}

/// How far from a fountain's centre its area reaches, the same for both sides: Dota 7.42a (build 6997) counts
/// `DistanceFromFountain` from the area's edge, so a unit anywhere inside the area reads 0 (probe of a hero walking
/// out of the Radiant fountain: 0 at the spawn, 132 at 1282 from the centre, 232 at 1382, 252 at 1402).
const FOUNTAIN_AREA_RADIUS: f64 = 1150.0;

/// What `DistanceFromFountain` answers for a unit `centre_distance` from its fountain's centre: whole units past the
/// edge of the fountain's area, 0 inside it. Dota cuts the distance to whole units before it takes the radius off.
#[expect(
    clippy::float_arithmetic,
    reason = "the API's distances are floating world units"
)]
fn distance_from_fountain_area(centre_distance: f64) -> f64 {
    (centre_distance.floor() - FOUNTAIN_AREA_RADIUS).max(0.0)
}

fn secret_distance(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel(16 + snapshot.units.len() as u64)?;
    vm.charge_fuel(
        snapshot
            .map
            .secret_shops
            .iter()
            .map(|shop| shop.corners.len() as u64)
            .sum(),
    )?;
    let distance = if let Some(known) = state.visible_unit(id) {
        dotaoss_core::distance_from_secret_shop(snapshot.map, known.unit.pos, known.unit.bound)
    } else if let Some((player, pos)) = state.dead_ally_pos(id) {
        vm.charge_fuel(snapshot.players.len() as u64)?;
        let bound = player
            .statistics
            .map_or(dotaoss_proto::Fixed::ZERO, |stats| stats.bound);
        dotaoss_core::distance_from_secret_shop(snapshot.map, pos, bound)
    } else if let Some((pos, bound)) = state.ally_courier_last_seen(id) {
        vm.charge_fuel(snapshot.players.len() as u64)?;
        dotaoss_core::distance_from_secret_shop(snapshot.map, pos, bound)
    } else {
        None
    };
    vm.results(&[distance.map_or(Value::Nil, |value| Value::Number(f64::from(value)))])
}

fn side_distance(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    vm.charge_fuel(super::CALL_FUEL)?;
    let state = context.state.borrow();
    state.or_stale_unit(vm, state.position(id).is_some().then_some(()), ())?;
    // An absent shop's integer distance.
    vm.results(&[Value::Number(f64::from(i32::MIN))])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fountain_distance_is_zero_anywhere_inside_the_fountain_area() {
        assert_eq!(distance_from_fountain_area(0.0), 0.0);
        assert_eq!(distance_from_fountain_area(968.27), 0.0);
        assert_eq!(distance_from_fountain_area(1150.0), 0.0);
    }

    #[test]
    fn fountain_distance_counts_whole_units_past_the_edge_of_the_area() {
        // Dota 7.42a's probe of a hero walking out of the Radiant fountain: centre distances 1282.52, 1382.50 and
        // 1402.09 read 132, 232 and 252.
        assert_eq!(distance_from_fountain_area(1151.0), 1.0);
        assert_eq!(distance_from_fountain_area(1282.52), 132.0);
        assert_eq!(distance_from_fountain_area(1382.50), 232.0);
        assert_eq!(distance_from_fountain_area(1402.09), 252.0);
    }

    #[test]
    fn squared_distance_widens_both_raw_axes_before_subtraction_and_summing() {
        let high = Vec2 {
            x: dotaoss_proto::Fixed { raw: i32::MAX },
            y: dotaoss_proto::Fixed { raw: i32::MAX },
        };
        let low = Vec2 {
            x: dotaoss_proto::Fixed { raw: i32::MIN },
            y: dotaoss_proto::Fixed { raw: i32::MIN },
        };
        assert_eq!(squared(high, low), 8589934588.0);
        assert_eq!(squared(low, high), 8589934588.0);
    }
}
