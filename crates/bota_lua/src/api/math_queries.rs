//! Small numeric globals with checked engine-float operands.

use super::context::{ApiContext, register_global};
use crate::{BindingError, vector};
use luagee::{Args, Lua, LuaError, Value, Vm};

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_global(lua, context, "Min", minimum)?;
    register_global(lua, context, "Max", maximum)?;
    install_random(lua, context)
}

fn install_random(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    let Value::Table(math) = lua.global("math")? else {
        return Err(BindingError::Configuration("math library is unavailable"));
    };
    let key = lua.string(b"random")?;
    let random = lua.vm().raw_get(math, key)?;
    lua.pin(random)?;
    for name in ["RandomInt", "RandomFloat", "RandomVector", "RollPercentage"] {
        let vectors = context.vectors;
        super::global(
            lua,
            name,
            std::rc::Rc::new(move |vm, args| random_value(vm, args, name, random, vectors)),
        )?;
    }
    Ok(())
}

#[expect(
    clippy::float_arithmetic,
    reason = "scale the VM's seeded samples to the requested range"
)]
fn random_value(
    vm: &mut Vm,
    args: Args,
    name: &str,
    random: Value,
    vectors: vector::Vectors,
) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    if name == "RollPercentage" {
        let probability = vector::number(vm, args, 0)?.clamp(0.0, 100.0);
        let yes = draw(vm, random, &[])? * 100.0 < probability;
        return vm.results(&[Value::Boolean(yes)]);
    }
    if name == "RandomVector" {
        let length = operand(vm, args, 0)?;
        let angle = draw(vm, random, &[])? * std::f64::consts::TAU;
        let (sine, cosine) = crate::math::sin_cos(angle);
        let vector = vectors.value(vm, [length * cosine, length * sine, 0.0])?;
        return vm.results(&[vector]);
    }
    let (low, high) = if name == "RandomInt" {
        let low = super::globals::bounded_integer(vm, args, 0, i32::MIN, i32::MAX)?;
        let high = super::globals::bounded_integer(vm, args, 1, i32::MIN, i32::MAX)?;
        (f64::from(low), f64::from(high))
    } else {
        (operand(vm, args, 0)?, operand(vm, args, 1)?)
    };
    if low > high {
        return Err(vm.arg_error(args, 1, "upper bound must be at least the lower bound"));
    }
    let value = if name == "RandomInt" {
        draw(vm, random, &[Value::Number(low), Value::Number(high)])?
    } else {
        low + (high - low) * draw(vm, random, &[])?
    };
    vm.results(&[Value::Number(value)])
}

fn draw(vm: &mut Vm, random: Value, arguments: &[Value]) -> Result<f64, LuaError> {
    let result = vm.call(random, arguments)?;
    match result.first() {
        Some(Value::Number(value)) => Ok(*value),
        _ => Err(vm.error("math.random did not return a number")),
    }
}

fn operand(vm: &mut Vm, args: Args, index: usize) -> Result<f64, LuaError> {
    let value = vector::number(vm, args, index)?;
    if value.abs() > f64::from(f32::MAX) {
        return Err(vm.arg_error(args, index, "engine float within bounds expected"));
    }
    Ok(value)
}

fn minimum(_context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    let left = operand(vm, args, 0)?;
    let right = operand(vm, args, 1)?;
    vm.results(&[Value::Number(if left < right { left } else { right })])
}

fn maximum(_context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    let left = operand(vm, args, 0)?;
    let right = operand(vm, args, 1)?;
    vm.results(&[Value::Number(if left > right { left } else { right })])
}
