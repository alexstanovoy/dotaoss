//! Public configuration and common compatibility queries over observed units.

use super::{
    context::{ApiContext, register_global, register_unit},
    globals::{bounded_integer, string},
    *,
};
use bota_proto::{EffectId, UnitKind};

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_global(lua, context, "IsCMBannedHero", banned)?;
    register_global(lua, context, "GetWorldBounds", bounds)?;
    register_global(lua, context, "GetShrine", shrine)?;
    register_global(lua, context, "IsItemPurchasedFromSecretShop", secret_item)?;
    register_global(lua, context, "GetCourierState", courier_state)?;
    register_unit(lua, context, "IsMuted", muted)?;
    register_unit(lua, context, "GetRawOffensivePower", power)?;
    register_unit(lua, context, "IsNightmared", nightmared)?;
    register_unit(lua, context, "IsCourier", is_courier)?;
    register_unit(lua, context, "IsBuilding", is_building)
}

fn banned(_: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    let _ = string(vm, args, 0)?;
    vm.results(&[Value::Boolean(false)])
}

#[expect(
    clippy::float_arithmetic,
    reason = "the world bounds use the Lua map coordinate origin"
)]
fn bounds(context: &ApiContext, vm: &mut Vm, _: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(32)?;
    let state = context.state.borrow();
    let statics = &state
        .snapshot
        .as_ref()
        .ok_or_else(|| vm.error("a current view is required"))?
        .statics;
    let extent = bota_client_core::map_maximum_raw(statics.metadata().terrain_cells);
    let maximum = extent as f64 / 65536.0 - 9216.0;
    let table = vm.new_table()?;
    for (index, value) in [-9216.0, -9216.0, maximum, maximum].into_iter().enumerate() {
        vm.raw_set(
            table,
            Value::Number((index + 1) as f64),
            Value::Number(value),
        )?;
    }
    vm.results(&[Value::Table(table)])
}

fn shrine(_: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    let _ = bounded_integer(vm, args, 0, 2, 3)?;
    let _ = bounded_integer(vm, args, 1, 0, 4)?;
    vm.results(&[Value::Nil])
}

fn secret_item(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let length = vm.bytes(vm.arg(args, 0)).map_or(0, <[u8]>::len);
    vm.charge_fuel(super::CALL_FUEL + length as u64 + bota_core::ITEMS.len() as u64)?;
    let item = std::str::from_utf8(string(vm, args, 0)?)
        .ok()
        .and_then(bota_core::item_by_key);
    let state = context.state.borrow();
    let snapshot = state
        .snapshot
        .as_ref()
        .ok_or_else(|| vm.error("a current view is required"))?;
    let value = !snapshot.map.universal_shop
        && item
            .and_then(bota_core::item_def)
            .is_some_and(|item| item.secret_shop);
    vm.results(&[Value::Boolean(value)])
}

fn courier_state(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    if vm.arg(args, 0) == Value::Nil {
        vm.charge_fuel(super::CALL_FUEL)?;
        return vm.results(&[Value::Number(5.0)]);
    }
    let id = context.receiver(vm, args)?;
    let state = context.state.borrow();
    let snapshot = state
        .snapshot
        .as_ref()
        .ok_or_else(|| vm.error("a current view is required"))?;
    vm.charge_fuel(super::CALL_FUEL + snapshot.units.len() as u64)?;
    let value = snapshot
        .units
        .iter()
        .find(|known| {
            known.visible
                && known.unit.team == state.team
                && known.unit.id == id
                && known.unit.kind == UnitKind::Courier
        })
        .map_or(5.0, |known| classify_courier_state(&state, snapshot, known));
    vm.results(&[Value::Number(value)])
}

fn classify_courier_state(
    state: &State,
    snapshot: &crate::state::Snapshot,
    known: &crate::state::KnownUnit,
) -> f64 {
    if known.unit.hp <= 0 {
        return 5.0;
    }
    let moving = known
        .velocity
        .is_some_and(|velocity| velocity.delta != bota_proto::Vec2::from_ints(0, 0));
    let cmd = known
        .unit
        .owner
        .and_then(|slot| state.seats.iter().position(|seat| seat.slot == slot))
        .and_then(|seat| state.bots[seat].courier_command);
    let just_ordered = cmd.is_some_and(|(_, tick)| snapshot.tick.saturating_sub(tick) <= 2);
    let at_secret =
        snapshot.map.secret_shops.iter().any(|shop| {
            bota_core::shop_zone_touches(shop.corners, known.unit.pos, known.unit.bound)
        });
    if at_secret && !moving && !just_ordered {
        return 7.0;
    }
    if bota_core::reaches_stash(snapshot.map, known.unit.pos, known.unit.bound)
        && !moving
        && !just_ordered
    {
        return 1.0;
    }
    if moving || just_ordered {
        return match cmd.map(|(action, _)| action) {
            Some(1 | 7) => 6.0,
            Some(3 | 4 | 6) => 3.0,
            Some(0 | 2) => 4.0,
            _ if known.unit.items.iter().any(Option::is_some) => 3.0,
            _ => 2.0,
        };
    }
    0.0
}

fn muted(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    unit_check(context, vm, args, |unit| {
        unit.effects.iter().any(|effect| {
            super::workshop_queries::hex_effect(effect.id) || effect.id == EffectId(191)
        })
    })
}

fn nightmared(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    unit_check(context, vm, args, |unit| {
        unit.effects
            .iter()
            .any(|effect| effect.id == EffectId::BANE_NIGHTMARE)
    })
}

fn is_courier(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    unit_check(context, vm, args, |unit| unit.kind == UnitKind::Courier)
}

fn is_building(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    unit_check(context, vm, args, |unit| {
        bota_core::kind_def(unit.kind).structure
    })
}

fn unit_check(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    condition: impl FnOnce(&bota_proto::UnitView) -> bool,
) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let state = context.state.borrow();
    let snapshot = state
        .snapshot
        .as_ref()
        .ok_or_else(|| vm.error("a current view is required"))?;
    vm.charge_fuel(super::CALL_FUEL + snapshot.units.len() as u64)?;
    let known = snapshot
        .units
        .iter()
        .find(|known| known.visible && known.unit.id == id);
    vm.charge_fuel(known.map_or(0, |known| known.unit.effects.len()) as u64)?;
    vm.results(&[Value::Boolean(
        known.is_some_and(|known| condition(&known.unit)),
    )])
}

#[expect(
    clippy::float_arithmetic,
    reason = "estimated attack power is returned in damage per second"
)]
fn power(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let state = context.state.borrow();
    let snapshot = state
        .snapshot
        .as_ref()
        .ok_or_else(|| vm.error("a current view is required"))?;
    vm.charge_fuel(super::CALL_FUEL + snapshot.units.len() as u64)?;
    let rate = snapshot
        .units
        .iter()
        .find(|known| known.visible && known.unit.id == id)
        .map_or(0.0, |known| {
            1000.0 * f64::from(known.unit.attack_damage) / f64::from(known.unit.attack_time.max(1))
        });
    vm.results(&[Value::Number(rate)])
}
