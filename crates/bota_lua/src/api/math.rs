//! Small numeric and seeded random globals with checked engine-float operands.

use luagee::{Args, Lua, LuaError, Value, Vm};

use super::context::{ApiContext, register_named_globals, register_tagged_globals};
use crate::{BindingError, vector};

#[derive(Clone, Copy)]
enum RandomKind {
    Int,
    Float,
    Vector,
    Percentage,
}

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_tagged_globals(lua, context, &[("Min", true), ("Max", false)], extrema)?;
    register_named_globals(lua, context, &["Clamp", "RemapValClamped"], utility)?;
    install_random(lua, context)
}

fn install_random(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    let Value::Table(math) = lua.global("math")? else {
        return Err(BindingError::Configuration("math library is unavailable"));
    };
    let random = lua.vm().raw_get_field(math, b"random")?;
    lua.pin(random)?;
    register_tagged_globals(
        lua,
        context,
        &[
            ("RandomInt", (RandomKind::Int, random)),
            ("RandomFloat", (RandomKind::Float, random)),
            ("RandomVector", (RandomKind::Vector, random)),
            ("RollPercentage", (RandomKind::Percentage, random)),
        ],
        random_value,
    )
}

#[expect(
    clippy::float_arithmetic,
    reason = "scale the VM's seeded samples to the requested range"
)]
fn random_value(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    (kind, random): (RandomKind, Value),
) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    match kind {
        RandomKind::Percentage => {
            let probability = vector::number(vm, args, 0)?.clamp(0.0, 100.0);
            let yes = draw(vm, random, &[])? * 100.0 < probability;
            vm.results(&[Value::Boolean(yes)])
        }
        RandomKind::Vector => {
            let length = operand(vm, args, 0)?;
            let angle = draw(vm, random, &[])? * std::f64::consts::TAU;
            let (sine, cosine) = crate::math::sin_cos(angle);
            let vector = context
                .vectors
                .value(vm, [length * cosine, length * sine, 0.0])?;
            vm.results(&[vector])
        }
        RandomKind::Int | RandomKind::Float => {
            let (low, high) = if matches!(kind, RandomKind::Int) {
                let low = super::globals::bounded_integer(vm, args, 0, i32::MIN, i32::MAX)?;
                let high = super::globals::bounded_integer(vm, args, 1, i32::MIN, i32::MAX)?;
                (f64::from(low), f64::from(high))
            } else {
                (operand(vm, args, 0)?, operand(vm, args, 1)?)
            };
            if low > high {
                return Err(vm.arg_error(args, 1, "upper bound must be at least the lower bound"));
            }
            let value = if matches!(kind, RandomKind::Int) {
                draw(vm, random, &[Value::Number(low), Value::Number(high)])?
            } else {
                low + (high - low) * draw(vm, random, &[])?
            };
            vm.results(&[Value::Number(value)])
        }
    }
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

fn extrema(
    _context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    take_min: bool,
) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    let left = operand(vm, args, 0)?;
    let right = operand(vm, args, 1)?;
    let picked = if (left < right) == take_min {
        left
    } else {
        right
    };
    vm.results(&[Value::Number(picked)])
}

#[expect(
    clippy::float_arithmetic,
    reason = "finite script utility clamp and linear remapping"
)]
fn utility(
    _context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    name: &'static str,
) -> Result<usize, LuaError> {
    let x = vector::number(vm, args, 0)?;
    let a = vector::number(vm, args, 1)?;
    let b = vector::number(vm, args, 2)?;
    let value = if name == "Clamp" {
        if a > b {
            return Err(vm.error("Clamp minimum exceeds maximum"));
        }
        x.clamp(a, b)
    } else {
        let c = vector::number(vm, args, 3)?;
        let d = vector::number(vm, args, 4)?;
        if a == b {
            if x >= b { d } else { c }
        } else {
            c + ((x - a) / (b - a)).clamp(0.0, 1.0) * (d - c)
        }
    };
    if !value.is_finite() {
        return Err(vm.error("numeric result is not finite"));
    }
    vm.results(&[Value::Number(value)])
}
