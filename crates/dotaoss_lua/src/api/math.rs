//! Small numeric and seeded random globals with checked engine-float operands.

use crate::engine::{Args, Lua, LuaError, Value, Vm};

use super::context::{ApiContext, register_named_globals, register_tagged_globals};
use crate::BindingError;

#[derive(Clone, Copy)]
enum RandomKind {
    Int,
    Float,
    Vector,
    Percentage,
}

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_tagged_globals(lua, context, &[("Min", true), ("Max", false)], extrema)?;
    register_named_globals(
        lua,
        context,
        &["Clamp", "RemapValClamped", "Script_RemapVal"],
        utility,
    )?;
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
            ("Script_RandomFloat", (RandomKind::Float, random)),
            ("RandomFloatWrapper", (RandomKind::Float, random)),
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
            // Dota rolls against any float: NaN and negative odds never hit, odds above a hundred always do.
            let probability = engine_number(vm, args, 0)?;
            let yes = draw(vm, random, &[])? * 100.0 < probability;
            vm.results(&[Value::Boolean(yes)])
        }
        RandomKind::Vector => {
            let length = engine_number(vm, args, 0)?;
            let angle = draw(vm, random, &[])? * std::f64::consts::TAU;
            let (sine, cosine) = crate::math::sin_cos(angle);
            // A length that is not a number leaves every component not a number, the height included.
            let height = if length.is_finite() { 0.0 } else { f64::NAN };
            let vector = context
                .vectors
                .value(vm, [length * cosine, length * sine, height])?;
            vm.results(&[vector])
        }
        RandomKind::Float => {
            let low = engine_number(vm, args, 0)?;
            let high = engine_number(vm, args, 1)?;
            let value = low + draw(vm, random, &[])? * (high - low);
            vm.results(&[Value::Number(value)])
        }
        RandomKind::Int => {
            let low = engine_integer(vm, args, 0)?;
            let high = engine_integer(vm, args, 1)?;
            // Source's random stream answers the lower bound for a range that holds no second value, and for one
            // wider than its own: Dota answered -2147483648 for the whole integer range.
            let value = if low >= high || i64::from(high) - i64::from(low) >= RANDOM_SPAN {
                f64::from(low)
            } else {
                draw(
                    vm,
                    random,
                    &[
                        Value::Number(f64::from(low)),
                        Value::Number(f64::from(high)),
                    ],
                )?
            };
            vm.results(&[Value::Number(value)])
        }
    }
}

/// The widest span `high - low` that the random stream draws inside.
const RANDOM_SPAN: i64 = 1 << 31;

/// A number as the engine's own functions take it: only a number, never text that reads as one, and NaN and
/// infinity pass (Dota raised "Parameter type mismatch" for a string, `nil` or a table).
fn engine_number(vm: &mut Vm, args: Args, index: usize) -> Result<f64, LuaError> {
    match vm.arg(args, index) {
        Value::Number(number) => Ok(number),
        _ => Err(vm.arg_error(args, index, "number expected")),
    }
}

/// An `int` parameter fed a float: truncated, past the range of `int` the nearest end, NaN the lowest.
fn engine_integer(vm: &mut Vm, args: Args, index: usize) -> Result<i32, LuaError> {
    let number = engine_number(vm, args, index)?;
    Ok(if number.is_nan() {
        i32::MIN
    } else {
        // `as` saturates for a float too large for the integer.
        number as i32
    })
}

fn draw(vm: &mut Vm, random: Value, arguments: &[Value]) -> Result<f64, LuaError> {
    let result = vm.call(random, arguments)?;
    match result.first() {
        Some(Value::Number(value)) => Ok(*value),
        _ => Err(vm.error("math.random did not return a number")),
    }
}

fn extrema(
    _context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    take_min: bool,
) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    if args.len() != 2 {
        let name = if take_min { "Min" } else { "Max" };
        return Err(vm.error(format!(
            "{name} called with {} arguments - expected 2",
            args.len()
        )));
    }
    let left = engine_number(vm, args, 0)?;
    let right = engine_number(vm, args, 1)?;
    // The engine's own comparison: the second operand answers whenever the test fails, NaN included.
    let first_wins = if take_min { left < right } else { left > right };
    let picked = if first_wins { left } else { right };
    vm.results(&[Value::Number(picked)])
}

fn utility(
    _context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    name: &'static str,
) -> Result<usize, LuaError> {
    let x = engine_number(vm, args, 0)?;
    let a = engine_number(vm, args, 1)?;
    let b = engine_number(vm, args, 2)?;
    let value = if name == "Clamp" {
        clamp(x, a, b)
    } else {
        let c = engine_number(vm, args, 3)?;
        let d = engine_number(vm, args, 4)?;
        if name == "Script_RemapVal" {
            remap_unclamped(x, a, b, c, d)
        } else {
            remap_clamped(x, a, b, c, d)
        }
    };
    vm.results(&[Value::Number(value)])
}

#[expect(
    clippy::float_arithmetic,
    reason = "linear remapping over engine floats"
)]
fn remap_unclamped(x: f64, a: f64, b: f64, c: f64, d: f64) -> f64 {
    if a == b {
        return if x >= b { d } else { c };
    }
    c + (d - c) * ((x - a) / (b - a))
}

/// Dota's `Clamp`: a NaN value passes through unchanged, and the bounds are compared in order, so reversed
/// bounds give the upper one for a value above it and the lower one otherwise.
fn clamp(x: f64, low: f64, high: f64) -> f64 {
    if x < low {
        low
    } else if x > high {
        high
    } else {
        x
    }
}

/// Dota's `RemapValClamped`: the fraction is clamped like a hardware `min(max(t, 0), 1)`, which turns NaN into 0.
#[expect(
    clippy::float_arithmetic,
    reason = "linear remapping over engine floats"
)]
fn remap_clamped(x: f64, a: f64, b: f64, c: f64, d: f64) -> f64 {
    if a == b {
        return if x >= b { d } else { c };
    }
    let fraction = (x - a) / (b - a);
    let fraction = if fraction > 0.0 { fraction } else { 0.0 };
    let fraction = if fraction < 1.0 { fraction } else { 1.0 };
    c + (d - c) * fraction
}
