//! Public spawns and observations drawn only from the receiving side's stream.
use super::{
    context::{ApiContext, register_named_globals, register_unit},
    globals::{bounded_integer, seconds},
    *,
};
use crate::state::Snapshot;
use bota_client_core::IssuedOrder;
use bota_proto::{Order, RuneKind, Target, Vec2};

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_named_globals(
        lua,
        context,
        &[
            "GetRuneSpawnLocation",
            "GetRuneStatus",
            "GetRuneType",
            "GetRuneTimeSinceSeen",
        ],
        read,
    )?;
    register_unit(lua, context, "Action_PickUpRune", pick_up)
}

pub(crate) fn observe(state: &mut State, snapshot: &Snapshot) {
    state.rune_visible = [None; 6];
    let team = state.team;
    for (index, spot) in snapshot
        .map
        .rune_spots
        .iter()
        .take(state.rune_seen.len())
        .enumerate()
    {
        if snapshot.runes.iter().any(|rune| rune.pos == spot.at) {
            state.rune_seen[index] = Some(snapshot.tick);
        }
        state.rune_visible[index] = if state.sight_lit_ready.get() {
            state
                .sight_lit
                .borrow()
                .as_deref()
                .map(|lit| bota_client_core::SightGround::bit_at(lit, spot.at))
        } else {
            state.sight.as_ref().map(|sight| {
                sight.sees_units(
                    snapshot
                        .units
                        .iter()
                        .filter(|known| known.visible)
                        .map(|known| &known.unit),
                    team,
                    spot.at,
                )
            })
        };
    }
}

fn read(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    name: &'static str,
) -> Result<usize, LuaError> {
    let index = bounded_integer(vm, args, 0, -1, 5)? as usize;
    vm.charge_fuel(super::CALL_FUEL)?;
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    let location = snapshot.map.rune_spots.get(index).map(|spot| spot.at);
    let value = match name {
        "GetRuneSpawnLocation" => {
            if let Some(at) = location {
                context.vectors.location(vm, at)?
            } else {
                context.vectors.value(vm, [0.0; 3])?
            }
        }
        "GetRuneTimeSinceSeen" => Value::Number(
            state
                .rune_seen
                .get(index)
                .copied()
                .flatten()
                .map_or(-1.0, |tick| seconds(snapshot.tick.saturating_sub(tick))),
        ),
        "GetRuneType" | "GetRuneStatus" => {
            vm.charge_fuel(snapshot.runes.len() as u64)?;
            let rune = snapshot
                .runes
                .iter()
                .find(|rune| Some(rune.pos) == location);
            if name == "GetRuneType" {
                Value::Number(rune.map_or(-1.0, |rune| rune_type(rune.kind)))
            } else if rune.is_some() {
                Value::Number(1.0)
            } else {
                Value::Number(status_of_empty(vm, &state, snapshot, index, location)?)
            }
        }
        _ => unreachable!(),
    };
    vm.results(&[value])
}

fn pick_up(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    pick_up_rune(context, vm, args, false)
}

/// `Action_PickUpRune` and its Push and Queue forms: walk to the rune at a spot and take it; nothing when the spot
/// holds no rune. `queue` appends to the unit's orders instead of replacing them.
pub(super) fn pick_up_rune(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    queue: bool,
) -> Result<usize, LuaError> {
    let unit = context.receiver(vm, args)?;
    let index = bounded_integer(vm, args, 1, -1, 5)? as usize;
    let target = {
        let state = context.state.borrow();
        let snapshot = state.snapshot(vm)?;
        vm.charge_fuel(super::CALL_FUEL + snapshot.runes.len() as u64)?;
        snapshot.map.rune_spots.get(index).and_then(|spot| {
            snapshot
                .runes
                .iter()
                .find(|rune| rune.pos == spot.at)
                .map(|rune| rune.id)
        })
    };
    if let Some(target) = target {
        vm.charge_fuel(2)?;
        let mut state = context.state.borrow_mut();
        state.require_own(vm, unit)?;
        state.order(
            vm,
            IssuedOrder {
                unit: None,
                order: Order::Take {
                    target: Target::Unit(target),
                },
                queue,
            },
        )?;
    }
    Ok(0)
}

fn status_of_empty(
    vm: &mut Vm,
    state: &State,
    snapshot: &Snapshot,
    index: usize,
    location: Option<Vec2>,
) -> Result<f64, LuaError> {
    let Some(at) = location else {
        return Ok(2.0);
    };
    if let Some(visible) = state.rune_visible.get(index).copied().flatten() {
        return Ok(if visible { 2.0 } else { 0.0 });
    }
    if state.sight.is_some() && super::world::location_visible(vm, state, snapshot, at)? {
        Ok(2.0)
    } else {
        Ok(0.0)
    }
}

fn rune_type(kind: RuneKind) -> f64 {
    match kind {
        RuneKind::AmplifyDamage => 0.0,
        RuneKind::Haste => 1.0,
        RuneKind::Illusion => 2.0,
        RuneKind::Invisibility => 3.0,
        RuneKind::Regeneration => 4.0,
        RuneKind::Bounty => 5.0,
        RuneKind::Arcane => 6.0,
        RuneKind::Water => 7.0,
        RuneKind::Shield => 9.0,
    }
}
