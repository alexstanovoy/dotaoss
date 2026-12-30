//! Reference activity ids over the shared, filtered client activity model.

use super::{
    context::{ApiContext, register_tagged_units},
    globals::fixed_f64,
    unit_names,
};
use crate::BindingError;
use crate::engine::{Args, Lua, LuaError, Value, Vm};
use dotaoss_bot_sdk::Activity;

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_tagged_units(
        lua,
        context,
        &[("GetAnimActivity", false), ("GetAnimCycle", true)],
        read,
    )
}

fn read(context: &ApiContext, vm: &mut Vm, args: Args, cycle: bool) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    let id = context.receiver(vm, args)?;
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel((2 * snapshot.units.len() + 2 * snapshot.players.len()) as u64)?;
    if !state.or_stale_unit(vm, state.tracked(id).then_some(true), false)? {
        return vm.results(&[Value::Number(-1.0)]);
    }
    let Some(known) = state.visible_unit(id) else {
        return vm.results(&[Value::Number(-1.0)]);
    };
    let profile = match unit_names::key(&state, id)
        .and_then(|key| state.activity_profiles.get(&key).copied())
    {
        Some(profile) => profile,
        None if state.workshop_layout && !cycle => dotaoss_bot_sdk::ActivityProfile::default(),
        None => return vm.results(&[Value::Number(-1.0)]),
    };
    let Some(observation) = known.activity.sample(profile) else {
        return vm.results(&[Value::Number(-1.0)]);
    };
    let value = if cycle {
        observation.cycle.map_or(-1.0, fixed_f64)
    } else {
        f64::from(reference_id(
            vm,
            observation.activity,
            state.workshop_layout,
        )?)
    };
    vm.results(&[Value::Number(value)])
}

fn reference_id(vm: &mut Vm, activity: Activity, workshop: bool) -> Result<i32, LuaError> {
    let mut slot = |slot: Option<dotaoss_proto::AbilitySlot>, base: i32| {
        let slot = slot.map_or(0, |slot| slot.index());
        if slot >= 6 {
            Err(vm.error("activity ability slot has no reference mapping"))
        } else {
            Ok(base + i32::from(slot))
        }
    };
    match activity {
        Activity::Idle => Ok(1500),
        Activity::IdleRare => Ok(1501),
        Activity::Run => Ok(1502),
        Activity::Attack { alternate } => Ok(if alternate { 1504 } else { 1503 }),
        Activity::Cast { slot: s, .. } => slot(s, 1510),
        Activity::Channel { slot: None, .. } if workshop => Ok(1500),
        Activity::Channel { slot: s, .. } => slot(s, 1520),
        Activity::Flail => Ok(1508),
        Activity::Stunned => Ok(1509),
        Activity::Die => Ok(1506),
        Activity::Spawn => Ok(1534),
        Activity::Teleport if workshop => Ok(1500),
        Activity::Teleport => Err(vm.error("teleport activity has no reference mapping")),
    }
}
