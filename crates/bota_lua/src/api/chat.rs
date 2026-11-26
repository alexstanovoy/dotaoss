//! Script chat uses the same checked transport lines as every other client.
use super::{
    context::{ApiContext, register_global, register_unit},
    globals::string,
};
use crate::BindingError;
use bota_proto::{Audience, Body, Line, Ping, PingAt, PingKind};
use luagee::{Args, Lua, LuaError, Value, Vm};
const CHAT_INTERVAL_TICKS: u32 = 30;
pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_global(lua, context, "InstallChatCallback", install_callback)?;
    register_unit(lua, context, "ActionImmediate_Chat", chat)?;
    register_unit(lua, context, "Action_Chat", chat)?;
    register_unit(lua, context, "ActionImmediate_Ping", ping)
}
fn install_callback(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    if !matches!(vm.arg(args, 0), Value::Function(_)) {
        return Err(vm.arg_error(args, 0, "function expected"));
    }
    let state = context.state.borrow();
    if let Some(callbacks) = state.chat_callbacks {
        vm.raw_set(
            callbacks,
            Value::Number(f64::from(state.current_slot.0)),
            vm.arg(args, 0),
        )?;
    }
    Ok(0)
}

pub(crate) fn enable(lua: &mut Lua, state: super::Shared) -> Result<Value, BindingError> {
    let callbacks = lua.vm().new_table()?;
    lua.pin(Value::Table(callbacks))?;
    let arguments = lua.load(
        "chat_arguments",
        b"local f,id,text,team=...; f({player_id=id,string=text,team_only=team})",
    )?;
    lua.pin(arguments)?;
    state.borrow_mut().chat_callbacks = Some(callbacks);
    let dispatch = lua.function(
        "chat_dispatch",
        std::rc::Rc::new(move |vm, args| {
            let state = state.borrow();
            let callback = vm.raw_get(callbacks, Value::Number(f64::from(state.current_slot.0)))?;
            if callback == Value::Nil {
                return Ok(0);
            }
            let speaker = super::globals::bounded_integer(vm, args, 0, 0, 9)?;
            let team_only = vm.arg(args, 2) == Value::Boolean(true);
            vm.charge_fuel(40)?;
            let Some(id) =
                super::players::chat_player(&state, bota_proto::SlotId(speaker as u8), team_only)
            else {
                return Ok(0);
            };
            drop(state);
            vm.call(
                arguments,
                &[
                    callback,
                    Value::Number(f64::from(id)),
                    vm.arg(args, 1),
                    vm.arg(args, 2),
                ],
            )?;
            Ok(0)
        }),
    )?;
    lua.pin(dispatch)?;
    Ok(dispatch)
}

fn chat(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    vm.charge_fuel(super::CALL_FUEL)?;
    let raw = string(vm, args, 1)?;
    if raw.len() > bota_proto::MAX_CHAT_BYTES {
        return Err(vm.error("chat text exceeds the byte limit"));
    }
    let length = raw.len() as u64;
    let text = match std::str::from_utf8(raw) {
        Ok(text) => text.to_owned(),
        Err(_) => return Err(vm.error("chat text must be UTF-8")),
    };
    vm.charge_fuel(length * 2)?;
    let all = match vm.arg(args, 2) {
        Value::Boolean(all) => all,
        _ => return Err(vm.arg_error(args, 2, "boolean expected")),
    };
    // Normalize printable padding only; the shared policy rejects control padding too.
    let text = text.trim_matches(|ch: char| ch.is_whitespace() && !ch.is_control());
    if bota_core::chat_text_fault(text).is_some() {
        return Err(vm.error("chat text does not meet transport limits"));
    }
    let line = Line {
        to: if all { Audience::All } else { Audience::Team },
        body: Body::Text(text.to_owned()),
    };
    let mut state = context.state.borrow_mut();
    if state.own_id() != Some(id) {
        return Err(vm.error("chat requires the active bot"));
    }
    let tick = state
        .snapshot
        .as_ref()
        .ok_or_else(|| vm.error("a current view is required"))?
        .tick;
    let index = state.bot_index();
    if state.bots[index]
        .last_chat
        .is_some_and(|last| tick.saturating_sub(last) < CHAT_INTERVAL_TICKS)
    {
        return Ok(0);
    }
    if state
        .chat
        .iter()
        .any(|line| matches!(line.body, Body::Text(_)))
    {
        return Ok(0);
    }
    state.chat.push(line);
    state.bots[index].last_chat = Some(tick);
    Ok(0)
}

fn ping(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    vm.charge_fuel(super::CALL_FUEL)?;
    let x = crate::vector::number(vm, args, 1)?;
    let y = crate::vector::number(vm, args, 2)?;
    let spot = crate::vector::world_position(vm, x, y)?;
    let kind = match vm.arg(args, 3) {
        Value::Boolean(true) => PingKind::Regular,
        Value::Boolean(false) => PingKind::Danger,
        _ => return Err(vm.arg_error(args, 3, "boolean expected")),
    };
    let ping = Ping {
        kind,
        at: PingAt::Spot(spot),
    };
    if bota_core::ping_fault(ping) {
        return Err(vm.error("ping is outside the map"));
    }
    let mut state = context.state.borrow_mut();
    if state.own_id() != Some(id) {
        return Err(vm.error("ping requires the active bot"));
    }
    if state
        .chat
        .iter()
        .filter(|line| matches!(line.body, Body::Ping(_)))
        .count()
        < 3
    {
        state.chat.push(Line {
            to: Audience::Team,
            body: Body::Ping(ping),
        });
    }
    Ok(0)
}
