//! Incoming homing missiles and linear projectiles from the current filtered snapshot.

use bota_proto::{EntityId, Inflictor, ItemSlot, ProjectileView};
use luagee::{Args, Lua, LuaError, TableId, Value, Vm};

use super::{
    abilities,
    context::{ApiContext, register_global, register_unit},
    players,
};
use crate::{BindingError, state::State};

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_unit(lua, context, "GetIncomingTrackingProjectiles", incoming)
}

pub(super) fn install_workshop_extensions(
    lua: &mut Lua,
    context: &ApiContext,
) -> Result<(), BindingError> {
    register_global(lua, context, "GetLinearProjectiles", linear_projectiles)
}

fn incoming(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let mut state = context.state.borrow_mut();
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel(
        16 + 2 * snapshot.units.len() as u64
            + 2 * snapshot.players.len() as u64
            + 2 * snapshot.projectiles.len() as u64,
    )?;
    if !state.or_stale_unit(vm, state.tracked(id).then_some(true), false)? {
        let table = vm.new_table()?;
        return vm.results(&[Value::Table(table)]);
    }
    if state.visible_unit(id).is_none() {
        return vm.results(&[Value::Nil]);
    }
    // Copy only filtered records after charging the bounded scan. No remembered missiles.
    let missiles: Vec<_> = snapshot
        .projectiles
        .iter()
        .filter(|missile| missile.target == Some(id))
        .copied()
        .collect();
    let table = vm.new_table()?;
    for (index, missile) in missiles.into_iter().enumerate() {
        let row = row(context, vm, &mut state, missile)?;
        vm.raw_set(table, Value::Number((index + 1) as f64), Value::Table(row))?;
    }
    vm.results(&[Value::Table(table)])
}

fn row(
    context: &ApiContext,
    vm: &mut Vm,
    state: &mut State,
    missile: ProjectileView,
) -> Result<TableId, LuaError> {
    let snapshot = state.snapshot.as_ref().expect("checked current view");
    let searches = match missile.inflictor {
        Some(Inflictor::Item(_)) => 36,
        Some(Inflictor::Ability(_)) => 12,
        Some(Inflictor::MapRule(_)) | None => 2,
    };
    vm.charge_fuel(24 + searches * (snapshot.units.len() + snapshot.players.len()) as u64)?;
    let table = vm.new_table()?;
    let location = context.vectors.location(vm, missile.pos)?;
    vm.raw_set_field(table, b"location", location)?;
    let caster = state.handle(vm, missile.source)?;
    vm.raw_set_field(table, b"caster", caster)?;
    let slot = missile.source.and_then(|id| state.owner_slot(id));
    let player = slot
        .and_then(|slot| players::engine_id(state.snapshot.as_ref().expect("checked view"), slot))
        .unwrap_or(-1);
    vm.raw_set_field(table, b"playerid", Value::Number(f64::from(player)))?;
    let identity = match missile.source.zip(missile.inflictor) {
        Some((source, inflictor)) => inflictor_identity(vm, state, source, inflictor)?,
        None => None,
    };
    let ability = abilities::handle(vm, state, identity)?;
    vm.raw_set_field(table, b"ability", ability)?;
    let attack = missile.inflictor.is_none();
    vm.raw_set_field(table, b"is_attack", Value::Boolean(attack))?;
    vm.raw_set_field(table, b"is_dodgeable", Value::Boolean(missile.disjointable))?;
    Ok(table)
}

fn inflictor_identity(
    vm: &mut Vm,
    state: &State,
    source: EntityId,
    inflictor: Inflictor,
) -> Result<Option<abilities::Identity>, LuaError> {
    match inflictor {
        Inflictor::Ability(id) => {
            let Some(definition) = bota_core::ability_def(id) else {
                return Ok(None);
            };
            abilities::lookup_ability(vm, state, source, |_| definition.key.as_bytes())
        }
        Inflictor::Item(id) => Ok((0..=ItemSlot::NEUTRAL.0).find_map(|slot| {
            let slot = ItemSlot(slot);
            (state.item(source, slot)?.id == id).then_some(abilities::Identity::Item {
                unit: source,
                slot,
                id,
            })
        })),
        Inflictor::MapRule(_) => Ok(None),
    }
}

fn linear_projectiles(context: &ApiContext, vm: &mut Vm, _: Args) -> Result<usize, LuaError> {
    let mut state = context.state.borrow_mut();
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel(16 + snapshot.projectiles.len() as u64)?;
    let rows: Vec<_> = snapshot
        .projectiles
        .iter()
        // A missile that homes on a unit the side cannot see has no target in the view, yet is no linear projectile.
        .filter(|proj| !proj.homing)
        .copied()
        .collect();
    let table = vm.new_table()?;
    if rows.is_empty() {
        return vm.results(&[Value::Table(table)]);
    }
    let loc_key = vm.new_string(b"location")?;
    let vel_key = vm.new_string(b"velocity")?;
    let rad_key = vm.new_string(b"radius")?;
    let caster_key = vm.new_string(b"caster")?;
    let pid_key = vm.new_string(b"playerid")?;
    let ability_key = vm.new_string(b"ability")?;
    for (index, proj) in rows.into_iter().enumerate() {
        let snapshot = state.snapshot.as_ref().expect("checked current view");
        let searches = match proj.inflictor {
            Some(Inflictor::Item(_)) => 36,
            Some(Inflictor::Ability(_)) => 12,
            Some(Inflictor::MapRule(_)) | None => 2,
        };
        vm.charge_fuel(24 + searches * (snapshot.units.len() + snapshot.players.len()) as u64)?;
        let entry = vm.new_table()?;
        let loc = context.vectors.location(vm, proj.pos)?;
        let vel = context.vectors.value(vm, [0.0; 3])?;
        let caster = state.handle(vm, proj.source)?;
        let slot = proj.source.and_then(|id| state.owner_slot(id));
        let player = slot
            .and_then(|slot| {
                players::engine_id(state.snapshot.as_ref().expect("checked view"), slot)
            })
            .unwrap_or(-1);
        let identity = match proj.source.zip(proj.inflictor) {
            Some((source, inflictor)) => inflictor_identity(vm, &state, source, inflictor)?,
            None => None,
        };
        let ability = abilities::handle(vm, &mut state, identity)?;
        vm.raw_set(entry, loc_key, loc)?;
        vm.raw_set(entry, vel_key, vel)?;
        vm.raw_set(entry, rad_key, Value::Number(100.0))?;
        vm.raw_set(entry, caster_key, caster)?;
        vm.raw_set(entry, pid_key, Value::Number(f64::from(player)))?;
        vm.raw_set(entry, ability_key, ability)?;
        vm.raw_set(
            table,
            Value::Number((index + 1) as f64),
            Value::Table(entry),
        )?;
    }
    vm.results(&[Value::Table(table)])
}
