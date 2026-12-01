//! Public match configuration and the team's own lane assignments.

use super::context::{ApiContext, register_global, register_unit};
use crate::BindingError;
use luagee::{Args, Lua, LuaError, Value, Vm};

pub(crate) const SELECTION_TICKS: u32 = 75 * bota_core::rules::TICKS_PER_SECOND;

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_global(lua, context, "GetGameMode", game_mode)?;
    register_global(lua, context, "GetHeroPickState", hero_pick_state)?;
    register_unit(lua, context, "GetAssignedLane", assigned_lane)
}

fn game_mode(context: &ApiContext, vm: &mut Vm, _args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    let state = context.state.borrow();
    let (map, preset) = state
        .snapshot
        .as_ref()
        .map(|snapshot| (snapshot.map.id, snapshot.rules().preset))
        .or_else(|| {
            state
                .selection_lobby
                .as_ref()
                .map(|lobby| (lobby.map, lobby.rules))
        })
        .ok_or_else(|| vm.error("a current view is required"))?;
    let mode = match (map, preset) {
        (bota_core::DOTA_ID, bota_proto::RulePreset::Default) => 1.0,
        (_, bota_proto::RulePreset::SoloMid) => 21.0,
        _ => {
            return Err(vm.error("the configured map has no engine game-mode mapping"));
        }
    };
    vm.results(&[Value::Number(mode)])
}

fn hero_pick_state(context: &ApiContext, vm: &mut Vm, _args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    let state = context.state.borrow();
    let all_pick = state.selecting
        && state.selection_lobby.as_ref().is_some_and(|lobby| {
            lobby.map == bota_core::DOTA_ID && lobby.rules == bota_proto::RulePreset::Default
        });
    vm.results(&[Value::Number(f64::from(u8::from(all_pick)))])
}

fn assigned_lane(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let state = context.state.borrow();
    let snapshot = state
        .snapshot
        .as_ref()
        .ok_or_else(|| vm.error("a current view is required"))?;
    vm.charge_fuel(
        super::CALL_FUEL + 2 * snapshot.players.len() as u64 + snapshot.units.len() as u64,
    )?;
    let player = state.player(id);
    if player.is_none() && state.unit(id).is_none() {
        if state.workshop_layout {
            return vm.results(&[Value::Number(0.0)]);
        }
        return Err(vm.error("unit is no longer known"));
    }
    let lane = player.map_or(0, |player| {
        if snapshot.rules().preset == bota_proto::RulePreset::SoloMid {
            return 2;
        }
        if player.team != state.team || snapshot.map.id != bota_core::DOTA_ID {
            return 0;
        }
        super::players::engine_id(snapshot, player.slot)
            .map_or(0, |id| state.assigned_lanes[id as usize % 5])
    });
    vm.results(&[Value::Number(f64::from(lane))])
}
