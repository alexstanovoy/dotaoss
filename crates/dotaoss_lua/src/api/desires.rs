//! Team desire queries reading the host's validated script-decision cache.

use crate::engine::{Args, Lua, LuaError, Value, Vm};

use super::{
    context::{ApiContext, register_global, register_globals, register_tagged_globals},
    globals::bounded_integer,
};
use crate::{BindingError, state::Lane};

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_tagged_globals(
        lua,
        context,
        &[("GetPushLaneDesire", true), ("GetDefendLaneDesire", false)],
        lane_desire,
    )?;
    register_global(lua, context, "GetRoshanDesire", roshan_desire)
}

pub(super) fn install_workshop_extensions(
    lua: &mut Lua,
    context: &ApiContext,
) -> Result<(), BindingError> {
    register_globals(
        lua,
        context,
        &[
            ("GetFarmLaneDesire", farm_lane_desire),
            ("GetRoamDesire", roam_desire),
            ("GetRoamTarget", roam_target),
        ],
    )
}

fn lane_desire(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    pushing: bool,
) -> Result<usize, LuaError> {
    let state = context.state.borrow();
    if !matches!(vm.arg(args, 0), Value::Number(_)) {
        return Err(vm.arg_error(args, 0, "integer within bounds expected"));
    }
    let engine = if state.workshop_layout {
        bounded_integer(vm, args, 0, i32::MIN, i32::MAX)?
    } else {
        bounded_integer(vm, args, 0, 1, 3)?
    };
    vm.charge_fuel(2)?;
    let Some(lane) = Lane::from_engine(engine) else {
        if state.workshop_layout {
            return vm.results(&[Value::Number(0.0)]);
        }
        return Err(vm.error("unknown engine lane"));
    };
    let desires = if pushing {
        state.team_desires.push.or(state.team_desires.baseline_push)
    } else {
        state
            .team_desires
            .defend
            .or(state.team_desires.baseline_defend)
    };
    vm.results(&[Value::Number(
        desires.map_or(0.0, |desires| desires.get(lane)),
    )])
}

fn roshan_desire(context: &ApiContext, vm: &mut Vm, _: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    vm.results(&[Value::Number(context.state.borrow().team_desires.roshan)])
}

fn farm_lane_desire(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    let state = context.state.borrow();
    let engine = if state.workshop_layout {
        bounded_integer(vm, args, 0, i32::MIN, i32::MAX)?
    } else {
        bounded_integer(vm, args, 0, 0, 4)?
    };
    let value = Lane::from_engine(engine)
        .and_then(|lane| {
            let desires = state.team_desires;
            desires
                .farm
                .or(desires.baseline_farm)
                .map(|desires| desires.get(lane))
        })
        .unwrap_or(0.0);
    vm.results(&[Value::Number(value)])
}

fn roam_desire(context: &ApiContext, vm: &mut Vm, _: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    vm.results(&[Value::Number(context.state.borrow().team_desires.roam)])
}

fn roam_target(context: &ApiContext, vm: &mut Vm, _: Args) -> Result<usize, LuaError> {
    let mut state = context.state.borrow_mut();
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel(super::CALL_FUEL + (snapshot.units.len() + snapshot.players.len()) as u64)?;
    let target = state
        .team_desires
        .roam_target
        .filter(|&id| state.askable(id));
    let value = state.handle(vm, target)?;
    vm.results(&[value])
}
