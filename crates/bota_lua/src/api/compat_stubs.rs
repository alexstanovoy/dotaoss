//! Compatibility stubs for Captain's Mode, shrines, teleports, debug draw, and pings.

use luagee::{Args, Lua, LuaError, Value, Vm};

use super::{
    context::{
        ApiContext, register_global, register_globals, register_tagged_globals, register_unit,
    },
    globals::{bounded_integer, seconds, string},
    players,
};
use crate::BindingError;

#[derive(Clone, Copy)]
enum Stub {
    Zero,
    MinusOne,
    Noop,
}

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_globals(
        lua,
        context,
        &[("IsCMBannedHero", banned), ("GetShrine", shrine)],
    )
}

pub(super) fn install_workshop_extensions(
    lua: &mut Lua,
    context: &ApiContext,
) -> Result<(), BindingError> {
    register_global(lua, context, "IsCMPickedHero", cm_picked)?;
    register_global(lua, context, "GetIncomingTeleports", incoming_teleports)?;
    register_tagged_globals(
        lua,
        context,
        &[
            ("GetCMCaptain", Stub::MinusOne),
            ("GetCMPhaseTimeRemaining", Stub::Zero),
            ("DebugDrawCircle", Stub::Noop),
            ("DebugDrawLine", Stub::Noop),
            ("DebugDrawText", Stub::Noop),
        ],
        stub,
    )?;
    register_unit(lua, context, "GetMostRecentPing", most_recent_ping)
}

fn banned(_: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    let _ = string(vm, args, 0)?;
    vm.results(&[Value::Boolean(false)])
}

fn shrine(_: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    let _ = bounded_integer(vm, args, 0, 2, 3)?;
    let _ = bounded_integer(vm, args, 1, 0, 4)?;
    vm.results(&[Value::Nil])
}

fn cm_picked(_: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    let _ = bounded_integer(vm, args, 0, 2, 3)?;
    let _ = string(vm, args, 1)?;
    vm.results(&[Value::Boolean(false)])
}

fn stub(_: &ApiContext, vm: &mut Vm, _: Args, kind: Stub) -> Result<usize, LuaError> {
    match kind {
        Stub::Zero => {
            vm.charge_fuel(super::CALL_FUEL)?;
            vm.results(&[Value::Number(0.0)])
        }
        Stub::MinusOne => {
            vm.charge_fuel(super::CALL_FUEL)?;
            vm.results(&[Value::Number(-1.0)])
        }
        Stub::Noop => {
            vm.charge_fuel(super::CALL_FUEL)?;
            Ok(0)
        }
    }
}

fn incoming_teleports(context: &ApiContext, vm: &mut Vm, _: Args) -> Result<usize, LuaError> {
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel(16 + snapshot.teleports.len() as u64 * 8)?;
    let table = vm.new_table()?;
    let pid_key = vm.new_string(b"playerid")?;
    let loc_key = vm.new_string(b"location")?;
    let rem_key = vm.new_string(b"time_remaining")?;
    for (index, teleport) in snapshot.teleports.iter().enumerate() {
        let entry = vm.new_table()?;
        let player = players::engine_id(snapshot, teleport.slot).unwrap_or(-1);
        let location = context.vectors.location(vm, teleport.destination)?;
        vm.raw_set(entry, pid_key, Value::Number(f64::from(player)))?;
        vm.raw_set(entry, loc_key, location)?;
        vm.raw_set(entry, rem_key, Value::Number(seconds(teleport.ticks_left)))?;
        vm.raw_set(
            table,
            Value::Number((index + 1) as f64),
            Value::Table(entry),
        )?;
    }
    vm.results(&[Value::Table(table)])
}

/// The latest ping the unit's player made that this seat heard. A player who made none, a unit of no teammate and a
/// ping at a unit no longer tracked read the empty ping, as Dota reads a player who never pinged.
fn most_recent_ping(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let unit = context.receiver(vm, args)?;
    let state = context.state.borrow();
    let snapshot = state.snapshot.as_ref();
    vm.charge_fuel(
        16 + snapshot.map_or(0, |snapshot| {
            (snapshot.players.len() + snapshot.pings.len()) as u64
        }),
    )?;
    let heard = snapshot.and_then(|snapshot| {
        let player = snapshot
            .players
            .iter()
            .find(|player| player.unit == Some(unit) && player.team == snapshot.team)?;
        let ping = snapshot
            .pings
            .iter()
            .find(|ping| ping.from == player.slot)?;
        Some((ping, ping.at?, players::engine_id(snapshot, player.slot)?))
    });
    let (location, time, player_id, normal) = match heard {
        Some((ping, at, id)) => (
            context.vectors.location(vm, at)?,
            seconds(ping.tick),
            f64::from(id),
            ping.normal,
        ),
        None => (context.vectors.value(vm, [0.0; 3])?, -1.0, -1.0, false),
    };
    let table = vm.new_table()?;
    for (name, val) in [
        (&b"location"[..], location),
        (b"time", Value::Number(time)),
        (b"player_id", Value::Number(player_id)),
        (b"normal_ping", Value::Boolean(normal)),
    ] {
        vm.raw_set_field(table, name, val)?;
    }
    vm.results(&[Value::Table(table)])
}
