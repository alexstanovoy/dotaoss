//! The engine's event callbacks: damage and casts of a player, the courier's death, Roshan's death.
//!
//! The host checks the arguments of an installation as Dota does, and drops the function: it delivers none of
//! these events to a script (only chat is delivered, by `InstallChatCallback`).

use luagee::{Args, Lua, LuaError, Value, Vm};

use crate::{
    BindingError,
    api::{
        CALL_FUEL,
        context::{ApiContext, register_named_globals},
        globals::integer,
    },
};

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_named_globals(
        lua,
        context,
        &[
            "InstallDamageCallback",
            "InstallCastCallback",
            "InstallCourierDeathCallback",
            "InstallRoshanDeathCallback",
        ],
        install_callback,
    )
}

fn install_callback(
    _: &ApiContext,
    vm: &mut Vm,
    args: Args,
    name: &'static str,
) -> Result<usize, LuaError> {
    vm.charge_fuel(CALL_FUEL)?;
    let per_player = matches!(name, "InstallDamageCallback" | "InstallCastCallback");
    let function = if per_player {
        let _ = integer(vm, args, 0)?;
        1
    } else {
        0
    };
    if !matches!(vm.arg(args, function), Value::Function(_) | Value::Nil) {
        return Err(vm.arg_error(args, function, "function expected"));
    }
    Ok(0)
}
