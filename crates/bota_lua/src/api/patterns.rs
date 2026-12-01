//! Three complete examples for API families: a global, a filtered getter and an action.
use super::context::{ApiContext, register_global, register_units};
use crate::{BindingError, vector};
use luagee::{Args, Lua, LuaError, Value, Vm};

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_global(lua, context, "GetBot", get_bot)?;
    // Action_MoveDirectly skips the bot pathfinder, while its ordinary move order still uses it.
    register_units(
        lua,
        context,
        &[
            ("GetHealth", get_health),
            ("GetLocation", get_location),
            ("GetOrigin", get_location),
            ("Action_MoveToLocation", move_to_location),
            ("Action_MoveDirectly", move_directly),
        ],
    )
}

fn get_location(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    let id = context.receiver(vm, args)?;
    let state = context.state.borrow();
    let known_position = if state.workshop_layout {
        state.askable(id).then(|| state.position(id)).flatten()
    } else {
        state.position(id)
    };
    let position = match known_position {
        Some(position) => position,
        None if state.workshop_layout => vector::origin(),
        None => return Err(vm.error("unit is no longer known")),
    };
    drop(state);
    let value = context.vectors.location(vm, position)?;
    vm.results(&[value])
}

fn get_bot(context: &ApiContext, vm: &mut Vm, _args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    let id = {
        let state = context.state.borrow();
        state.get_bot_called.set(true);
        state.own_id()
    };
    let value = context.unit_value(vm, id)?;
    vm.results(&[value])
}

fn get_health(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    let id = context.receiver(vm, args)?;
    let health = {
        let state = context.state.borrow();
        if state.is_dead_hero(id) {
            0
        } else {
            state.unit(id).map_or(0, |unit| unit.hp)
        }
    };
    vm.results(&[Value::Number(f64::from(health))])
}

fn move_to_location(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let receiver = context.receiver(vm, args)?;
    let position = vector::position(vm, vm.arg(args, 1))?;
    context.state.borrow_mut().request_action(
        vm,
        receiver,
        bota_client_core::bot_actions::BotAction {
            kind: bota_client_core::bot_actions::BotActionType::MoveTo,
            order: bota_proto::Order::Move {
                target: bota_proto::Target::Pos(position),
            },
            once: false,
            effect: None,
        },
        bota_client_core::bot_actions::BotActionMode::Replace,
    )?;
    Ok(0)
}

fn move_directly(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let receiver = context.receiver(vm, args)?;
    let position = vector::position(vm, vm.arg(args, 1))?;
    context.state.borrow_mut().request_action(
        vm,
        receiver,
        bota_client_core::bot_actions::BotAction {
            kind: bota_client_core::bot_actions::BotActionType::MoveDirectly,
            order: bota_proto::Order::Move {
                target: bota_proto::Target::Pos(position),
            },
            once: false,
            effect: None,
        },
        bota_client_core::bot_actions::BotActionMode::Replace,
    )?;
    Ok(0)
}
