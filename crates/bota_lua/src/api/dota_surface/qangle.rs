//! `QAngle(pitch, yaw, roll)`: the engine's angle value, read as `x`, `y` and `z` as Dota's own is.

use std::sync::Arc;

use luagee::{Args, Lua, LuaError, Value, Vm};

use crate::BindingError;

#[derive(Clone, Copy)]
struct QAngle([f64; 3]);

pub(super) fn install(lua: &mut Lua) -> Result<(), BindingError> {
    let metatable = lua.vm().new_table()?;
    lua.pin(Value::Table(metatable))?;
    let index = lua.function(
        "QAngle.__index",
        Arc::new(|vm: &mut Vm, args: Args| {
            let [x, y, z] = read(vm, vm.arg(args, 0))?;
            let value = match vm.bytes(vm.arg(args, 1)) {
                Some(b"x") => Value::Number(x),
                Some(b"y") => Value::Number(y),
                Some(b"z") => Value::Number(z),
                _ => Value::Nil,
            };
            vm.results(&[value])
        }),
    )?;
    let text = lua.function(
        "QAngle.__tostring",
        Arc::new(|vm: &mut Vm, args: Args| {
            let [x, y, z] = read(vm, vm.arg(args, 0))?;
            let text = vm.new_string(format!("QAngle [{x:.6} {y:.6} {z:.6}]").as_bytes())?;
            vm.results(&[text])
        }),
    )?;
    let constructor = lua.function(
        "QAngle",
        Arc::new(move |vm: &mut Vm, args: Args| {
            let mut angle = [0.0; 3];
            for (at, part) in angle.iter_mut().enumerate() {
                if vm.arg(args, at) != Value::Nil {
                    *part = crate::vector::float(vm, args, at)?;
                }
            }
            let value = vm.userdata(QAngle(angle), Some(metatable), 0)?;
            vm.results(&[value])
        }),
    )?;
    lua.vm().raw_set_field(metatable, b"__index", index)?;
    lua.vm().raw_set_field(metatable, b"__tostring", text)?;
    lua.vm()
        .raw_set_field(metatable, b"__metatable", Value::Boolean(false))?;
    lua.set_global("QAngle", constructor)?;
    Ok(())
}

fn read(vm: &mut Vm, value: Value) -> Result<[f64; 3], LuaError> {
    vm.userdata_ref::<QAngle>(value)
        .map(|angle| angle.0)
        .ok_or_else(|| vm.error("QAngle expected"))
}
