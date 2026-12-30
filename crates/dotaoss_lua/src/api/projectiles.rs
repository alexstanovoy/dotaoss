//! Incoming homing missiles and linear projectiles from the current filtered snapshot.

use crate::engine::{Args, Lua, LuaError, TableId, Value, Vm};
use dotaoss_proto::{EntityId, Inflictor, ItemSlot, ProjectileView};

use super::{
    CALL_FUEL, abilities,
    context::{ApiContext, register_global, register_unit},
    globals::exact_integer,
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
        if state.workshop_layout && state.is_dead_ally(id) {
            let table = vm.new_table()?;
            return vm.results(&[Value::Table(table)]);
        }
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
    let attack = match missile.inflictor {
        None => true,
        Some(Inflictor::Ability(id)) => dotaoss_core::ability_def(id)
            .is_some_and(|def| def.behavior.has(dotaoss_core::Behavior::ATTACK)),
        Some(Inflictor::Item(_) | Inflictor::MapRule(_)) => false,
    };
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
            let Some(definition) = dotaoss_core::ability_def(id) else {
                return Ok(None);
            };
            abilities::lookup_ability(
                vm,
                state,
                source,
                abilities::AbilityKey::Bytes(definition.dota_key().as_bytes()),
            )
        }
        Inflictor::Item(id) => Ok((0..=ItemSlot::NEUTRAL.index()).find_map(|slot| {
            (state.item(source, slot)?.id == id).then_some(abilities::Identity::Item {
                unit: source,
                slot,
                id,
            })
        })),
        Inflictor::MapRule(_) => Ok(None),
    }
}

/// Lossless deterministic integer handle for a live linear projectile (fits in f64's exact
/// 53-bit integer range: 32 bits of `idx` plus 21 bits of `generation`).
fn linear_handle(id: EntityId) -> i64 {
    (((u64::from(id.generation()) & 0x001F_FFFF) << 32) | u64::from(id.index())) as i64
}

fn projectile_level_idx(state: &State, proj: ProjectileView) -> usize {
    dotaoss_core::tactics::projectile_level_idx(
        proj.inflictor,
        proj.source.and_then(|src| state.ability_book(src)),
    )
}

#[expect(
    clippy::float_arithmetic,
    reason = "linear projectile velocity is exposed in floating world units per second"
)]
fn linear_velocity(state: &State, proj: ProjectileView) -> [f64; 3] {
    if let Some(snapshot) = state.snapshot.as_ref()
        && let Ok(at) = snapshot
            .linear_velocities
            .binary_search_by_key(&proj.id, |&(id, _)| id)
    {
        let [vx, vy] = snapshot.linear_velocities[at].1;
        return [vx, vy, 0.0];
    }
    let delta = dotaoss_core::tactics::linear_projectile_static_velocity(
        proj.inflictor,
        projectile_level_idx(state, proj),
        proj.facing,
    );
    [
        f64::from(delta.x.raw) / 65536.0,
        f64::from(delta.y.raw) / 65536.0,
        0.0,
    ]
}

#[expect(
    clippy::float_arithmetic,
    reason = "AbilityData values are stored in thousandths and Lua expects world-unit floats"
)]
fn linear_radius(state: &State, proj: ProjectileView) -> f64 {
    let dec = dotaoss_core::tactics::linear_projectile_radius_dec_at(
        proj.inflictor,
        projectile_level_idx(state, proj),
    );
    f64::from(dec.0) / 1000.0
}

fn linear_row(
    context: &ApiContext,
    vm: &mut Vm,
    state: &mut State,
    proj: ProjectileView,
) -> Result<TableId, LuaError> {
    let snapshot = state.snapshot.as_ref().expect("checked current view");
    let searches = match proj.inflictor {
        Some(Inflictor::Item(_)) => 36,
        Some(Inflictor::Ability(_)) => 12,
        Some(Inflictor::MapRule(_)) | None => 2,
    };
    vm.charge_fuel(24 + searches * (snapshot.units.len() + snapshot.players.len()) as u64)?;
    let entry = vm.new_table()?;
    let loc = context.vectors.location(vm, proj.pos)?;
    let vel = context.vectors.value(vm, linear_velocity(state, proj))?;
    let radius = linear_radius(state, proj);
    let handle = linear_handle(proj.id) as f64;
    let caster = state.handle(vm, proj.source)?;
    let slot = proj.source.and_then(|id| state.owner_slot(id));
    let player = slot
        .and_then(|slot| players::engine_id(state.snapshot.as_ref().expect("checked view"), slot))
        .unwrap_or(-1);
    let identity = match proj.source.zip(proj.inflictor) {
        Some((source, inflictor)) => inflictor_identity(vm, state, source, inflictor)?,
        None => None,
    };
    let ability = abilities::handle(vm, state, identity)?;
    vm.raw_set_field(entry, b"location", loc)?;
    vm.raw_set_field(entry, b"velocity", vel)?;
    vm.raw_set_field(entry, b"radius", Value::Number(radius))?;
    vm.raw_set_field(entry, b"handle", Value::Number(handle))?;
    vm.raw_set_field(entry, b"caster", caster)?;
    vm.raw_set_field(entry, b"playerid", Value::Number(f64::from(player)))?;
    vm.raw_set_field(entry, b"ability", ability)?;
    Ok(entry)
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
    for (index, proj) in rows.into_iter().enumerate() {
        let entry = linear_row(context, vm, &mut state, proj)?;
        vm.raw_set(
            table,
            Value::Number((index + 1) as f64),
            Value::Table(entry),
        )?;
    }
    vm.results(&[Value::Table(table)])
}

pub(super) fn linear_projectile_by_handle(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
) -> Result<usize, LuaError> {
    let handle = exact_integer(vm, args, 0)?;
    let mut state = context.state.borrow_mut();
    let Some(snapshot) = state.snapshot.as_ref() else {
        vm.charge_fuel(CALL_FUEL)?;
        return vm.results(&[Value::Nil]);
    };
    vm.charge_fuel(CALL_FUEL + snapshot.projectiles.len() as u64)?;
    let found = snapshot
        .projectiles
        .iter()
        .find(|proj| !proj.homing && linear_handle(proj.id) == handle)
        .copied();
    let value = match found {
        Some(proj) => Value::Table(linear_row(context, vm, &mut state, proj)?),
        None => Value::Nil,
    };
    vm.results(&[value])
}
