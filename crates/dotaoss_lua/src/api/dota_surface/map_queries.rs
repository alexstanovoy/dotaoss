//! Map-wide queries and engine facilities of Dota's bot API: trees, outposts, a tower's target, the game state's clock,
//! handles of the engine's world-state dump and the console.

#![allow(
    clippy::float_arithmetic,
    reason = "the API answers in the engine's floating-point seconds"
)]

use crate::engine::{Args, Lua, LuaError, Value, Vm};
use dotaoss_proto::{Team, UnitKind};

use crate::{
    BindingError,
    api::{
        CALL_FUEL,
        context::{ApiContext, register_globals},
        globals::{bounded_integer, dota_time, exact_integer, integer, string},
        structures::{living_structure, tower_position},
        world::SELECTION_TICKS,
    },
    vector,
};

/// Outposts a map holds: Dota's bot API numbers them from `0`.
const OUTPOST_SPACE: i32 = 8;

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_globals(
        lua,
        context,
        &[
            ("GetAllTrees", all_trees),
            ("GetOutpost", outpost),
            ("GetTowerAttackTarget", tower_attack_target),
            ("GetUnitPotentialValue", potential_value),
            ("GetShrineCooldown", shrine_cooldown),
            ("IsShrineHealing", shrine_healing),
            ("GetGameStateTimeRemaining", state_time_remaining),
            ("GetBotByHandle", by_handle),
            ("GetBotAbilityByHandle", by_handle),
            (
                "GetLinearProjectileByHandle",
                crate::api::projectiles::linear_projectile_by_handle,
            ),
            ("Msg", console),
            ("Warning", console),
        ],
    )
}

/// Every standing tree's location, in the order of the identities `GetTreeLocation` knows them by.
fn all_trees(context: &ApiContext, vm: &mut Vm, _: Args) -> Result<usize, LuaError> {
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    let originals = snapshot.statics.trees();
    vm.charge_fuel(
        CALL_FUEL
            + 4 * (originals.len() + snapshot.felled_trees.len() + snapshot.planted_trees.len())
                as u64,
    )?;
    let table = vm.new_table()?;
    let mut felled = snapshot.felled_trees.clone();
    felled.sort_unstable();
    let standing = originals
        .iter()
        .copied()
        .enumerate()
        .filter(|&(index, _)| {
            u32::try_from(index).is_ok_and(|index| felled.binary_search(&index).is_err())
        })
        .map(|(_, at)| at)
        .chain(snapshot.planted_trees.iter().map(|tree| tree.pos));
    for (index, at) in standing.enumerate() {
        let location = context.vectors.location(vm, at)?;
        vm.raw_set(table, Value::Number((index + 1) as f64), location)?;
    }
    vm.results(&[Value::Table(table)])
}

/// `GetOutpost(index)`: one of the map's outposts, `0` the southern; `nil` past the map's last.
fn outpost(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let index = bounded_integer(vm, args, 0, i32::MIN, i32::MAX)?;
    let mut state = context.state.borrow_mut();
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel(CALL_FUEL + snapshot.units.len() as u64 / 8)?;
    let id = usize::try_from(index)
        .ok()
        .filter(|_| index < OUTPOST_SPACE)
        .and_then(|index| snapshot.map.outposts.get(index))
        .and_then(|spot| {
            snapshot
                .units
                .iter()
                .find(|known| known.unit.kind == UnitKind::Outpost && known.unit.pos == spot.at)
                .map(|known| known.unit.id)
        });
    let value = state.handle(vm, id)?;
    vm.results(&[value])
}

/// What a tower is attacking: its target while that is a body the team may ask about.
fn tower_attack_target(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let team = match integer(vm, args, 0)? {
        2 => Team::Radiant,
        3 => Team::Dire,
        _ => return vm.results(&[Value::Nil]),
    };
    let tower = integer(vm, args, 1)?;
    let mut state = context.state.borrow_mut();
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel(CALL_FUEL + snapshot.units.len() as u64 / 4)?;
    let towers = if team == Team::Radiant {
        snapshot.map.radiant_towers
    } else {
        snapshot.map.dire_towers
    };
    let target = living_structure(
        snapshot,
        UnitKind::Tower,
        team,
        tower_position(towers, tower),
    )
    .and_then(|id| state.known_unit(id))
    .and_then(|known| known.attack_target)
    .filter(|&target| state.askable(target));
    let value = state.handle(vm, target)?;
    vm.results(&[value])
}

/// `GetUnitPotentialValue(unit, location, radius)`: the engine's `0..=255` rating of where a hero would be worth
/// standing. The host keeps no such map, and Dota rated every place `0` in the audit's runs.
fn potential_value(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let _ = context.unit_id(vm, args, 0)?;
    let _ = vector::plane(vm, vm.arg(args, 1))?;
    let _ = vector::number(vm, args, 2)?;
    vm.charge_fuel(CALL_FUEL)?;
    vm.results(&[Value::Number(0.0)])
}

/// `GetShrineCooldown(shrine)`: seconds until a shrine heals again. The map has no shrine to ask about.
fn shrine_cooldown(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    shrine(context, vm, args, Value::Number(0.0))
}

/// `IsShrineHealing(shrine)`: whether a shrine is healing now. The map has no shrine to ask about.
fn shrine_healing(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    shrine(context, vm, args, Value::Boolean(false))
}

fn shrine(context: &ApiContext, vm: &mut Vm, args: Args, answer: Value) -> Result<usize, LuaError> {
    if vm.arg(args, 0) != Value::Nil {
        let _ = context.unit_id(vm, args, 0)?;
    }
    vm.charge_fuel(CALL_FUEL)?;
    vm.results(&[answer])
}

/// Seconds left in the game state the clock counts down: the selection, then the wait for the horn; none in play.
fn state_time_remaining(context: &ApiContext, vm: &mut Vm, _: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(CALL_FUEL)?;
    let state = context.state.borrow();
    let remaining = match &state.snapshot {
        Some(snapshot) if snapshot.ended.is_none() && snapshot.game_tick < snapshot.horn => {
            -dota_time(snapshot.game_tick, snapshot.horn)
        }
        Some(_) => 0.0,
        None if state.selecting => -dota_time(state.selection_tick, SELECTION_TICKS),
        None => 0.0,
    };
    vm.results(&[Value::Number(remaining)])
}

/// The bot/ability handle lookups of the engine's world-state dump. The host writes no such dump,
/// so no handle names anything.
fn by_handle(_: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let _ = exact_integer(vm, args, 0)?;
    vm.charge_fuel(CALL_FUEL)?;
    vm.results(&[Value::Nil])
}

/// `Msg(text)` and `Warning(text)` write to the engine's console. The host keeps none: the text is checked and
/// dropped.
fn console(_: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let length = string(vm, args, 0)?.len();
    vm.charge_fuel(CALL_FUEL + length as u64)?;
    Ok(0)
}
