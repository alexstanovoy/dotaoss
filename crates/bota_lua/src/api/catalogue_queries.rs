//! Names and numeric conventions over public catalogue and clock queries.
use super::{
    context::{ApiContext, register_global, register_unit},
    globals::{exact_integer, string},
    *,
};
use bota_core::StorageClass;

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_global(lua, context, "IsLocationVisible", visible)?;
    register_global(lua, context, "GetHeightLevel", height)?;
    register_global(lua, context, "GetTimeOfDay", time_of_day)?;
    register_unit(lua, context, "GetItemSlotType", slot_type)?;
    register_global(lua, context, "GetItemComponents", components)?;
    register_global(lua, context, "GetItemStockCount", stock)
}

fn components(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let length = vm.bytes(vm.arg(args, 0)).map_or(0, |key| key.len());
    vm.charge_fuel(8 + length as u64 + crate::catalogue_keys::ITEM_LOOKUP_FUEL)?;
    let key = string(vm, args, 0)?;
    let catalogue = context
        .state
        .borrow()
        .snapshot
        .as_ref()
        .map_or(bota_core::Catalogue::FULL, |snapshot| snapshot.catalogue);
    let item = crate::catalogue_keys::item_by_key(key).and_then(|id| catalogue.item(id));
    let result = vm.new_table()?;
    let mut index = 0;
    for recipe in item.into_iter().flat_map(bota_core::ItemDef::recipes) {
        vm.charge_fuel(16 + 8 * recipe.parts.len() as u64)?;
        if !recipe
            .parts
            .iter()
            .all(|&part| catalogue.item(part).is_some())
        {
            continue;
        }
        let parts = vm.new_table()?;
        for (part_index, &part) in recipe.parts.iter().enumerate() {
            let name = catalogue.item(part).expect("catalogue component").key;
            let value = vm.new_string(name.as_bytes())?;
            vm.raw_set(parts, Value::Number((part_index + 1) as f64), value)?;
        }
        index += 1;
        vm.raw_set(result, Value::Number(f64::from(index)), Value::Table(parts))?;
    }
    vm.results(&[Value::Table(result)])
}
fn height(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(8)?;
    let position = vector::position(vm, vm.arg(args, 0))?;
    let state = context.state.borrow();
    let snapshot = state
        .snapshot
        .as_ref()
        .ok_or_else(|| vm.error("a current view is required"))?;
    vm.results(&[Value::Number(f64::from(
        snapshot.statics.ground_tier(position),
    ))])
}
#[expect(
    clippy::float_arithmetic,
    reason = "the API's clock is a normalized fraction"
)]
fn time_of_day(context: &ApiContext, vm: &mut Vm, _: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(8)?;
    let state = context.state.borrow();
    let snapshot = state
        .snapshot
        .as_ref()
        .ok_or_else(|| vm.error("a current view is required"))?;
    let (phase, cycle) = bota_core::day_phase(
        snapshot.day_tick,
        bota_core::rules::Schedule::of(snapshot.horn),
    );
    vm.results(&[Value::Number(f64::from((phase as f32) / (cycle as f32)))])
}
fn slot_type(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(8)?;
    let id = context.receiver(vm, args)?;
    let state = context.state.borrow();
    vm.charge_fuel(
        state
            .snapshot
            .as_ref()
            .map_or(0, |snapshot| snapshot.units.len()) as u64,
    )?;
    let inventory =
        state.unit(id).is_some_and(|unit| !unit.items.is_empty()) || state.player(id).is_some();
    let slot = exact_integer(vm, args, 1)?;
    let value = i32::try_from(slot)
        .ok()
        .and_then(bota_core::storage_class)
        .map_or(-1, |class| match class {
            StorageClass::Inventory => 0,
            StorageClass::Backpack => 1,
            StorageClass::Stash => 2,
            StorageClass::Dedicated => -1,
        });
    vm.results(&[Value::Number(f64::from(if inventory { value } else { -1 }))])
}
fn stock(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let length = vm.bytes(vm.arg(args, 0)).map_or(0, |key| key.len());
    vm.charge_fuel(8 + length as u64 + crate::catalogue_keys::ITEM_LOOKUP_FUEL)?;
    let key = string(vm, args, 0)?;
    let item = crate::catalogue_keys::item_by_key(key);
    let state = context.state.borrow();
    let snapshot = state
        .snapshot
        .as_ref()
        .ok_or_else(|| vm.error("a current view is required"))?;
    vm.charge_fuel(snapshot.stock.len() as u64)?;
    let count =
        item.and_then(|item| bota_client_core::item_stock(&snapshot.stock, state.team, item));
    let value = count.map_or(
        if state.workshop_layout {
            Value::Number(0.0)
        } else {
            Value::Nil
        },
        |count| Value::Number(f64::from(count)),
    );
    vm.results(&[value])
}

fn visible(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let at = vector::position(vm, vm.arg(args, 0))?;
    let state = context.state.borrow();
    let snapshot = state
        .snapshot
        .as_ref()
        .ok_or_else(|| vm.error("a current view is required"))?;
    let result = location_visible(vm, &state, snapshot, at)?;
    vm.results(&[Value::Boolean(result)])
}

pub(super) fn location_visible(
    vm: &mut Vm,
    state: &crate::state::State,
    snapshot: &crate::state::Snapshot,
    at: bota_proto::Vec2,
) -> Result<bool, LuaError> {
    if state.sight_prepared && state.sight.is_some() {
        vm.charge_fuel(16)?;
        if let Some(seen) = state.sight_bit_at(snapshot, at) {
            return Ok(seen);
        }
    }
    let grid = bota_core::rules::GRID_CELLS as u64;
    let blockers = bota_core::active_base_blockers(snapshot.map, &snapshot.rules()).len();
    vm.charge_fuel(
        16 + snapshot.felled_trees.len() as u64
            + snapshot.planted_trees.len() as u64
            + (snapshot.units.len() + blockers) as u64 * (grid + 1),
    )?;
    Ok(state
        .sight
        .as_ref()
        .ok_or_else(|| vm.error("visibility grid is unavailable"))?
        .sees_units(
            snapshot
                .units
                .iter()
                .filter(|known| known.visible)
                .map(|known| &known.unit),
            state.team,
            at,
        ))
}
