//! Incoming homing missiles and linear projectiles from the current filtered snapshot.

use dotaoss_proto::{EntityId, Fixed, Inflictor, ItemSlot, ProjectileView, Vec2};
use luagee::{Args, Lua, LuaError, TableId, Value, Vm};

use super::{
    CALL_FUEL, abilities,
    context::{ApiContext, register_global, register_unit},
    globals::exact_integer,
    players,
};
use crate::{BindingError, state::State};

const DEFAULT_LINEAR_RADIUS: f64 = 100.0;

/// Data keys naming a linear projectile's collision width/radius in priority order.
const LINEAR_RADIUS_KEYS: &[&str] = &[
    "arrow_width",
    "spear_width",
    "hook_width",
    "dragon_slave_width_initial",
    "blast_width_initial",
    "requiem_line_width_start",
    "wave_width",
    "shock_width",
    "dagger_width",
    "axe_width",
    "ghostship_width",
    "crack_width",
    "projectile_width",
    "missile_width",
    "start_width",
    "width",
    "start_radius",
    "radius_start",
    "starting_aoe",
    "collision_radius",
    "latch_radius",
    "dagger_radius",
    "twister_radius",
    "path_radius",
    "radius",
];

/// Data keys naming a linear projectile's travel speed in priority order.
const LINEAR_SPEED_KEYS: &[&str] = &[
    "arrow_speed",
    "spear_speed",
    "hook_speed",
    "dragon_slave_speed",
    "orb_speed",
    "wave_speed",
    "shock_speed",
    "dagger_speed",
    "axe_speed",
    "blast_speed",
    "ghostship_speed",
    "requiem_line_speed",
    "projectile_speed",
    "travel_speed",
    "speed",
];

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
            let Some(definition) = dotaoss_core::ability_def(id) else {
                return Ok(None);
            };
            abilities::lookup_ability(vm, state, source, |_| definition.dota_key().as_bytes())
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

/// Lossless deterministic integer handle for a live linear projectile (fits in f64's exact
/// 53-bit integer range: 32 bits of `idx` plus 21 bits of `generation`).
fn linear_handle(id: EntityId) -> i64 {
    (((u64::from(id.generation) & 0x001F_FFFF) << 32) | u64::from(id.idx)) as i64
}

#[expect(
    clippy::float_arithmetic,
    reason = "AbilityData values are stored in thousandths and Lua expects world-unit floats"
)]
fn ability_value_for(state: &State, proj: ProjectileView, keys: &[&str]) -> Option<f64> {
    let Inflictor::Ability(id) = proj.inflictor? else {
        return None;
    };
    let data = dotaoss_core::ability_data(dotaoss_core::ability_def(id)?.key)?;
    let level_idx = proj
        .source
        .and_then(|src| state.ability_book(src))
        .and_then(|book| book.iter().find(|ab| ab.id == id))
        .map_or(0, |ab| usize::from(ab.level.unwrap_or(0).saturating_sub(1)));
    for &key in keys {
        let Some(entry) = data.find(key) else {
            continue;
        };
        if entry.levels.is_empty() {
            continue;
        }
        let dec = entry.levels[level_idx.min(entry.levels.len() - 1)];
        if dec.0 > 0 {
            return Some(f64::from(dec.0) / 1000.0);
        }
    }
    None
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
    let speed = match proj.inflictor {
        Some(Inflictor::Ability(_)) => ability_value_for(state, proj, LINEAR_SPEED_KEYS),
        Some(Inflictor::Item(id)) => dotaoss_core::item_def(id).and_then(|def| match def.effect {
            dotaoss_core::UseSpec::Grenade(grenade) if grenade.speed > 0 => {
                Some(f64::from(grenade.speed))
            }
            _ => None,
        }),
        _ => None,
    };
    let Some(speed) = speed.filter(|&s| s.is_finite() && s > 0.0) else {
        return [0.0; 3];
    };
    let fixed_speed = Fixed {
        raw: (speed * 65536.0)
            .round_ties_even()
            .clamp(0.0, f64::from(i32::MAX)) as i32,
    };
    let delta = dotaoss_core::point_ahead(Vec2::ZERO, proj.facing, fixed_speed);
    [
        f64::from(delta.x.raw) / 65536.0,
        f64::from(delta.y.raw) / 65536.0,
        0.0,
    ]
}

fn linear_radius(state: &State, proj: ProjectileView) -> f64 {
    match proj.inflictor {
        Some(Inflictor::Ability(_)) => {
            ability_value_for(state, proj, LINEAR_RADIUS_KEYS).unwrap_or(DEFAULT_LINEAR_RADIUS)
        }
        Some(Inflictor::Item(id)) => dotaoss_core::item_def(id)
            .and_then(|def| match def.effect {
                dotaoss_core::UseSpec::Grenade(grenade) if grenade.radius > 0 => {
                    Some(f64::from(grenade.radius))
                }
                _ => None,
            })
            .unwrap_or(DEFAULT_LINEAR_RADIUS),
        _ => DEFAULT_LINEAR_RADIUS,
    }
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
