//! Engine vectors and checked conversion to protocol coordinates.

#![allow(
    clippy::float_arithmetic,
    reason = "the script API uses finite binary64 coordinates"
)]

use crate::engine::{Args, Lua, LuaError, TableId, Value, Vm};
use dotaoss_proto::{Fixed, Vec2};

use crate::{BindingError, statistics::SharedStatistics};

#[derive(Clone, Copy)]
struct Vector([f64; 3]);

#[derive(Clone, Copy)]
pub(crate) struct Vectors {
    metatable: TableId,
}

pub(crate) fn origin() -> Vec2 {
    Vec2::from_ints(9216, 9216)
}

pub(crate) fn number(vm: &mut Vm, args: Args, index: usize) -> Result<f64, LuaError> {
    let number = vm.check_number(args, index)?;
    if !number.is_finite() {
        return Err(vm.arg_error(args, index, "finite number expected"));
    }
    Ok(number)
}

/// A number argument as Dota's float parameters take it: NaN and infinities pass through, only a non-number is
/// refused.
pub(crate) fn float(vm: &mut Vm, args: Args, index: usize) -> Result<f64, LuaError> {
    vm.check_number(args, index)
}

/// A `Vector` constructor component: as the reference engine, one left out
/// (or nil) is zero, so `Vector()` is the origin and `Vector(x, y)` lies on the ground.
/// Components are plain floats, so NaN and infinity stay what the script wrote.
fn component(vm: &mut Vm, args: Args, index: usize) -> Result<f64, LuaError> {
    if vm.arg(args, index) == Value::Nil {
        return Ok(0.0);
    }
    float(vm, args, index)
}

pub(crate) fn read(vm: &mut Vm, value: Value) -> Result<[f64; 3], LuaError> {
    vm.userdata_ref::<Vector>(value)
        .map(|vector| vector.0)
        .ok_or_else(|| vm.error("Vector expected"))
}

impl Vectors {
    pub fn value(self, vm: &mut Vm, value: [f64; 3]) -> Result<Value, LuaError> {
        vm.userdata(Vector(value), Some(self.metatable), 0)
    }

    pub fn location(self, vm: &mut Vm, point: Vec2) -> Result<Value, LuaError> {
        self.location_with_height(vm, point, 0.0)
    }

    pub(crate) fn location_with_height(
        self,
        vm: &mut Vm,
        point: Vec2,
        height: f64,
    ) -> Result<Value, LuaError> {
        self.value(
            vm,
            [
                f64::from(point.x.raw) / 65536.0 - 9216.0,
                f64::from(point.y.raw) / 65536.0 - 9216.0,
                height,
            ],
        )
    }
}

/// The protocol position for an action location: finite coordinates far off the map clamp to
/// protocol bounds (and the server clamps further to the map), while NaN/infinite coordinates
/// return `None` so action APIs ignore them cleanly without throwing a Lua error (Dota 7.42a).
pub(crate) fn action_coords([x, y]: [f64; 2]) -> Option<Vec2> {
    if !x.is_finite() || !y.is_finite() {
        return None;
    }
    let convert = |number: f64| {
        let raw = ((number + 9216.0) * 65536.0)
            .round_ties_even()
            .clamp(f64::from(i32::MIN), f64::from(i32::MAX));
        Fixed { raw: raw as i32 }
    };
    Some(Vec2 {
        x: convert(x),
        y: convert(y),
    })
}

pub(crate) fn action_position(vm: &mut Vm, value: Value) -> Result<Option<Vec2>, LuaError> {
    let [x, y, _] = read(vm, value)?;
    Ok(action_coords([x, y]))
}

/// The ground coordinates of a `Vector` as a query takes them: whatever the script holds, NaN, infinity and a
/// prediction a million seconds ahead included. Dota's queries do plain float arithmetic on them and never refuse.
pub(crate) fn plane(vm: &mut Vm, value: Value) -> Result<[f64; 2], LuaError> {
    let [x, y, _] = read(vm, value)?;
    Ok([x, y])
}

/// The protocol position of script coordinates, nothing where they lie beyond what the protocol can name.
pub(crate) fn snapped([x, y]: [f64; 2]) -> Option<Vec2> {
    let convert = |number: f64| {
        let raw = ((number + 9216.0) * 65536.0).round_ties_even();
        (raw >= f64::from(i32::MIN) && raw <= f64::from(i32::MAX))
            .then_some(Fixed { raw: raw as i32 })
    };
    Some(Vec2 {
        x: convert(x)?,
        y: convert(y)?,
    })
}

pub(crate) fn world_position(vm: &mut Vm, x: f64, y: f64) -> Result<Vec2, LuaError> {
    snapped([x, y]).ok_or_else(|| vm.error("Vector position is outside protocol coordinates"))
}

fn field(
    lua: &mut Lua,
    statistics: Option<&SharedStatistics>,
    table: TableId,
    name: &'static str,
    function: impl Fn(&mut Vm, Args) -> Result<usize, LuaError> + Send + Sync + 'static,
) -> Result<(), BindingError> {
    let function = lua.function(
        name,
        crate::statistics::instrument(statistics, "other", function),
    )?;
    let key = lua.string(name.as_bytes())?;
    lua.vm().raw_set(table, key, function)?;
    Ok(())
}

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(test)]
pub(crate) fn install(lua: &mut Lua) -> Result<Vectors, BindingError> {
    install_measured(lua, None, None)
}

pub(crate) fn install_measured(
    lua: &mut Lua,
    statistics: Option<&SharedStatistics>,
    mutable: Option<Arc<AtomicBool>>,
) -> Result<Vectors, BindingError> {
    let metatable = lua.vm().new_table()?;
    lua.pin(Value::Table(metatable))?;
    let vectors = Vectors { metatable };
    let methods = lua.vm().new_table()?;
    lua.pin(Value::Table(methods))?;
    let constructor = lua.function(
        "Vector",
        crate::statistics::instrument(statistics, "Vector", move |vm, args| {
            let value = [
                component(vm, args, 0)?,
                component(vm, args, 1)?,
                component(vm, args, 2)?,
            ];
            let value = vectors.value(vm, value)?;
            vm.results(&[value])
        }),
    )?;
    lua.set_global("Vector", constructor)?;
    install_index(lua, statistics, metatable, methods)?;
    install_newindex(lua, statistics, metatable, mutable)?;
    install_binary_arithmetic(lua, statistics, metatable, vectors)?;
    install_unary_methods(lua, statistics, metatable, vectors)?;
    install_vector_methods(lua, statistics, methods, vectors)?;
    let key = lua.string(b"__metatable")?;
    lua.vm().raw_set(metatable, key, Value::Boolean(false))?;
    Ok(vectors)
}

fn install_index(
    lua: &mut Lua,
    statistics: Option<&SharedStatistics>,
    metatable: TableId,
    methods: TableId,
) -> Result<(), BindingError> {
    field(lua, statistics, metatable, "__index", move |vm, args| {
        let [x, y, z] = read(vm, vm.arg(args, 0))?;
        let key = vm.arg(args, 1);
        let value = match key {
            Value::Number(1.0) => Value::Number(x),
            Value::Number(2.0) => Value::Number(y),
            Value::Number(3.0) => Value::Number(z),
            _ => match vm.bytes(key) {
                Some(b"x") => Value::Number(x),
                Some(b"y") => Value::Number(y),
                Some(b"z") => Value::Number(z),
                _ => vm.raw_get(methods, key)?,
            },
        };
        vm.results(&[value])
    })
}

fn install_newindex(
    lua: &mut Lua,
    statistics: Option<&SharedStatistics>,
    metatable: TableId,
    mutable: Option<Arc<AtomicBool>>,
) -> Result<(), BindingError> {
    field(lua, statistics, metatable, "__newindex", move |vm, args| {
        if mutable
            .as_ref()
            .is_none_or(|flag| !flag.load(Ordering::Relaxed))
        {
            return Err(vm.error("vectors are immutable"));
        }
        let index = match vm.arg(args, 1) {
            Value::Number(1.0) => Some(0),
            Value::Number(2.0) => Some(1),
            Value::Number(3.0) => Some(2),
            key => match vm.bytes(key) {
                Some(b"x") => Some(0),
                Some(b"y") => Some(1),
                Some(b"z") => Some(2),
                _ => None,
            },
        };
        if let Some(index) = index {
            let component = float(vm, args, 2)?;
            let Some(vector) = vm.userdata_mut::<Vector>(vm.arg(args, 0)) else {
                return Err(vm.error("Vector expected"));
            };
            vector.0[index] = component;
        }
        Ok(0)
    })
}

fn install_binary_arithmetic(
    lua: &mut Lua,
    statistics: Option<&SharedStatistics>,
    metatable: TableId,
    vectors: Vectors,
) -> Result<(), BindingError> {
    for (name, operation) in [("__add", 0), ("__sub", 1), ("__mul", 2), ("__div", 3)] {
        field(lua, statistics, metatable, name, move |vm, args| {
            let left = vm.arg(args, 0);
            let right = vm.arg(args, 1);
            let unpack = |vm: &mut Vm, value| match value {
                Value::Number(n) => Ok([n; 3]),
                _ => read(vm, value),
            };
            let (a, b) = match operation {
                0 | 1 => (read(vm, left)?, read(vm, right)?),
                2 => (unpack(vm, left)?, unpack(vm, right)?),
                _ => (read(vm, left)?, unpack(vm, right)?),
            };
            let value = std::array::from_fn(|i| match operation {
                0 => a[i] + b[i],
                1 => a[i] - b[i],
                2 => a[i] * b[i],
                _ => a[i] / b[i],
            });
            let value = vectors.value(vm, value)?;
            vm.results(&[value])
        })?;
    }
    Ok(())
}

fn install_unary_methods(
    lua: &mut Lua,
    statistics: Option<&SharedStatistics>,
    metatable: TableId,
    vectors: Vectors,
) -> Result<(), BindingError> {
    field(lua, statistics, metatable, "__unm", move |vm, args| {
        let a = read(vm, vm.arg(args, 0))?;
        let value = vectors.value(vm, a.map(|n| -n))?;
        vm.results(&[value])
    })?;
    field(lua, statistics, metatable, "__len", |vm, args| {
        use crate::math::hypot;
        let a = read(vm, vm.arg(args, 0))?;
        vm.results(&[Value::Number(hypot(hypot(a[0], a[1]), a[2]))])
    })?;
    field(lua, statistics, metatable, "__eq", |vm, args| {
        let a = read(vm, vm.arg(args, 0))?;
        let b = read(vm, vm.arg(args, 1))?;
        vm.results(&[Value::Boolean(a == b)])
    })?;
    field(lua, statistics, metatable, "__tostring", |vm, args| {
        let [x, y, z] = read(vm, vm.arg(args, 0))?;
        let value = vm.new_string(format!("Vector [{x} {y} {z}]").as_bytes())?;
        vm.results(&[value])
    })?;
    Ok(())
}

fn install_vector_methods(
    lua: &mut Lua,
    statistics: Option<&SharedStatistics>,
    methods: TableId,
    vectors: Vectors,
) -> Result<(), BindingError> {
    for (name, operation) in [
        ("Length", 0),
        ("Length2D", 1),
        ("Normalized", 2),
        ("Dot", 3),
        ("Cross", 4),
        ("Lerp", 5),
    ] {
        field(lua, statistics, methods, name, move |vm, args| {
            vector_method(vm, args, vectors, operation)
        })?;
    }
    Ok(())
}

fn vector_method(
    vm: &mut Vm,
    args: Args,
    vectors: Vectors,
    operation: u8,
) -> Result<usize, LuaError> {
    use crate::math::hypot;

    let a = read(vm, vm.arg(args, 0))?;
    let value = match operation {
        0 => Value::Number(hypot(hypot(a[0], a[1]), a[2])),
        1 => Value::Number(hypot(a[0], a[1])),
        2 => {
            let scale = a.into_iter().map(f64::abs).fold(0.0, f64::max);
            let normalized = if scale == 0.0 {
                [0.0; 3]
            } else {
                let scaled = a.map(|number| number / scale);
                let length = hypot(hypot(scaled[0], scaled[1]), scaled[2]);
                scaled.map(|number| number / length)
            };
            vectors.value(vm, normalized)?
        }
        _ => {
            let b = read(vm, vm.arg(args, 1))?;
            match operation {
                3 => Value::Number(a[0] * b[0] + a[1] * b[1] + a[2] * b[2]),
                4 => vectors.value(
                    vm,
                    [
                        a[1] * b[2] - a[2] * b[1],
                        a[2] * b[0] - a[0] * b[2],
                        a[0] * b[1] - a[1] * b[0],
                    ],
                )?,
                _ => {
                    let t = float(vm, args, 2)?;
                    vectors.value(vm, std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t))?
                }
            }
        }
    };
    vm.results(&[value])
}
