//! Avoidance zones and path requests: the names Dota's bot API gives, answered as it answered the audit.
//!
//! A zone is a number: the lowest one not in use, counting from `0` (Dota issued `0` again once zone `0` was removed).
//! The host forgets what the zone was: no query reads a script's own zones back (`GetAvoidanceZones` lists the
//! engine's, from abilities in sight, and the host has none to list). A path request is a number the same way,
//! issued in turn; the host has no navigation to answer one with and calls no completion function.

use std::sync::Arc;

use luagee::{Args, Lua, LuaError, TableId, Value, Vm};

use crate::{
    BindingError,
    api::{CALL_FUEL, context::ApiContext, globals::integer},
    vector,
};

/// Zones a script may hold at once.
const ZONE_LIMIT: u32 = 256;
/// Path requests a script may issue: far past what a match can ask for.
const PATH_LIMIT: u32 = 1_000_000;
/// Where the next path request number is kept in the pinned table; zones are keyed by their own number.
const PATH_COUNTER_KEY: &[u8] = b"next_path";

pub(super) fn install(lua: &mut Lua, _context: &ApiContext) -> Result<(), BindingError> {
    let table = lua.vm().new_table()?;
    lua.pin(Value::Table(table))?;
    for (name, call) in [
        ("AddAvoidanceZone", Call::Zone),
        ("AddConditionalAvoidanceZone", Call::ConditionalZone),
        ("RemoveAvoidanceZone", Call::Remove),
        ("GetAvoidanceZones", Call::List),
        ("GeneratePath", Call::Path),
    ] {
        let function = lua.function(
            name,
            Arc::new(move |vm: &mut Vm, args: Args| run(vm, args, table, call)),
        )?;
        lua.set_global(name, function)?;
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum Call {
    Zone,
    ConditionalZone,
    Remove,
    List,
    Path,
}

fn run(vm: &mut Vm, args: Args, table: TableId, call: Call) -> Result<usize, LuaError> {
    vm.charge_fuel(CALL_FUEL)?;
    match call {
        Call::Zone => {
            location_and_radius(vm, args, 0)?;
            let _ = vector::number(vm, args, 1)?;
            issue_zone(vm, table)
        }
        Call::ConditionalZone => {
            location_and_radius(vm, args, 0)?;
            if !matches!(vm.arg(args, 1), Value::Function(_)) {
                return Err(vm.arg_error(args, 1, "function expected"));
            }
            issue_zone(vm, table)
        }
        Call::Remove => {
            let zone = integer(vm, args, 0)?;
            if let Ok(zone) = u32::try_from(zone) {
                vm.raw_set(table, Value::Number(f64::from(zone)), Value::Nil)?;
            }
            Ok(0)
        }
        Call::List => {
            let table = vm.new_table()?;
            vm.results(&[Value::Table(table)])
        }
        Call::Path => {
            vector::read(vm, vm.arg(args, 0))?;
            vector::read(vm, vm.arg(args, 1))?;
            if !matches!(vm.arg(args, 2), Value::Table(_) | Value::Nil) {
                return Err(vm.arg_error(args, 2, "table of avoidance zones expected"));
            }
            if !matches!(vm.arg(args, 3), Value::Function(_)) {
                return Err(vm.arg_error(args, 3, "function expected"));
            }
            issue_path(vm, table)
        }
    }
}

fn location_and_radius(vm: &mut Vm, args: Args, index: usize) -> Result<(), LuaError> {
    vector::read(vm, vm.arg(args, index)).map(|_| ())
}

/// The lowest zone number not in use.
fn issue_zone(vm: &mut Vm, table: TableId) -> Result<usize, LuaError> {
    vm.charge_fuel(u64::from(ZONE_LIMIT) / 8)?;
    for zone in 0..ZONE_LIMIT {
        let key = Value::Number(f64::from(zone));
        if vm.raw_get(table, key)? == Value::Nil {
            vm.raw_set(table, key, Value::Boolean(true))?;
            return vm.results(&[key]);
        }
    }
    Err(vm.error("too many avoidance zones"))
}

/// The next path request number, from `0`.
fn issue_path(vm: &mut Vm, table: TableId) -> Result<usize, LuaError> {
    let key = vm.new_string(PATH_COUNTER_KEY)?;
    let next = match vm.raw_get(table, key)? {
        // Only this function writes the counter, and always a whole number below the limit.
        Value::Number(next) => next as u32,
        _ => 0,
    };
    if next >= PATH_LIMIT {
        return Err(vm.error("too many path requests"));
    }
    vm.raw_set(table, key, Value::Number(f64::from(next.saturating_add(1))))?;
    vm.results(&[Value::Number(f64::from(next))])
}
