//! Numeric bot API constants.
use crate::BindingError;
use crate::aot_host_spec::{CONSTANTS, WORKSHOP_CONSTANTS};
use crate::engine::{Lua, Value};

pub(super) fn install(lua: &mut Lua) -> Result<(), BindingError> {
    for &(name, value) in CONSTANTS {
        lua.set_global(name, Value::Number(value))?;
    }
    Ok(())
}

pub(super) fn install_workshop_extensions(lua: &mut Lua) -> Result<(), BindingError> {
    for &(name, value) in WORKSHOP_CONSTANTS {
        lua.set_global(name, Value::Number(value))?;
    }
    Ok(())
}
