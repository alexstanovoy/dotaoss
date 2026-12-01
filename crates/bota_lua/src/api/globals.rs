#![allow(
    clippy::float_arithmetic,
    reason = "finite script utilities and conversion from protocol fixed point"
)]

use super::context::{ApiContext, register_named_globals};
use super::*;

pub(super) fn integer(vm: &mut Vm, args: Args, index: usize) -> Result<i64, LuaError> {
    Ok(vector::number(vm, args, index)?.trunc() as i64)
}

/// An integer-valued argument: finite (checked by `number`) and without a fractional part.
pub(super) fn exact_integer(vm: &mut Vm, args: Args, index: usize) -> Result<i64, LuaError> {
    let value = vector::number(vm, args, index)?;
    if value != value.trunc() {
        return Err(vm.arg_error(args, index, "integer expected"));
    }
    Ok(value as i64)
}

pub(crate) fn bounded_integer(
    vm: &mut Vm,
    args: Args,
    index: usize,
    minimum: i32,
    maximum: i32,
) -> Result<i32, LuaError> {
    let value = vector::number(vm, args, index)?;
    if value < f64::from(minimum) || value > f64::from(maximum) || value != value.trunc() {
        return Err(vm.arg_error(args, index, "integer within bounds expected"));
    }
    Ok(value as i32)
}

pub(super) fn boolean(vm: &mut Vm, args: Args, index: usize) -> Result<bool, LuaError> {
    match vm.arg(args, index) {
        Value::Boolean(value) => Ok(value),
        _ => Err(vm.arg_error(args, index, "boolean expected")),
    }
}

pub(super) fn optional_boolean(vm: &mut Vm, args: Args, index: usize) -> Result<bool, LuaError> {
    match vm.arg(args, index) {
        Value::Nil => Ok(false),
        Value::Boolean(value) => Ok(value),
        _ => Err(vm.arg_error(args, index, "boolean expected")),
    }
}

pub(super) fn string(vm: &mut Vm, args: Args, index: usize) -> Result<&[u8], LuaError> {
    let string = string_id(vm, args, index)?;
    Ok(string_bytes(vm, string))
}

pub(super) fn string_id(vm: &mut Vm, args: Args, index: usize) -> Result<luagee::StrId, LuaError> {
    let string = vm.check_string(args, index)?;
    let length = string_bytes(vm, string).len();
    vm.charge_fuel(1 + length as u64 / 16)?;
    Ok(string)
}

pub(super) fn string_bytes(vm: &Vm, string: luagee::StrId) -> &[u8] {
    vm.bytes(Value::String(string))
        .expect("checked string is live")
}

pub(super) fn push_unit_handles(
    vm: &mut Vm,
    state: &mut State,
    ids: impl IntoIterator<Item = bota_proto::EntityId>,
) -> Result<usize, LuaError> {
    let table = vm.new_table()?;
    for (index, id) in ids.into_iter().enumerate() {
        let value = state.handle(vm, Some(id))?;
        vm.raw_set(table, Value::Number((index + 1) as f64), value)?;
    }
    vm.results(&[Value::Table(table)])
}

pub(super) fn fixed_f64(value: bota_proto::Fixed) -> f64 {
    f64::from(value.raw) / 65536.0
}

pub(super) fn millis_f64(millis: impl Into<f64>) -> f64 {
    millis.into() / 1000.0
}

pub(super) fn seconds(ticks: u32) -> f64 {
    f64::from(ticks) / 30.0
}

pub(super) fn dota_time(tick: u32, horn: u32) -> f64 {
    (f64::from(tick) - f64::from(horn)) / 30.0
}

pub(super) fn clamped_radius_fixed(
    vm: &mut Vm,
    args: Args,
    index: usize,
) -> Result<bota_proto::Fixed, LuaError> {
    let radius = vector::number(vm, args, index)?.clamp(0.0, 1600.0);
    Ok(bota_proto::Fixed {
        raw: (radius * 65536.0).floor() as i32,
    })
}

pub(super) fn distance(a: bota_proto::Vec2, b: bota_proto::Vec2) -> f64 {
    bota_core::isqrt64(a.distance_squared(b)) as f64 / 65536.0
}

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_named_globals(
        lua,
        context,
        &[
            "DotaTime",
            "GameTime",
            "RealTime",
            "GetSelectedHeroName",
            "SelectHero",
            "GetTeamMember",
            "GetUnitToUnitDistance",
            "GetItemCost",
        ],
        read_global,
    )?;
    register_named_globals(lua, context, &["Clamp", "RemapValClamped"], utility)
}

fn read_global(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    name: &'static str,
) -> Result<usize, LuaError> {
    if name == "GetItemCost" {
        return item_cost(vm, args);
    }
    let mut state = context.state.borrow_mut();
    let value = match name {
        "DotaTime" | "GameTime" | "RealTime" => {
            vm.charge_fuel(super::CALL_FUEL)?;
            let (tick, horn) = if let Some(snapshot) = &state.snapshot {
                (snapshot.tick, snapshot.horn)
            } else if state.selecting && state.selection_lobby.is_some() {
                (state.selection_tick, super::match_metadata::SELECTION_TICKS)
            } else {
                return Err(vm.error("a current view is required"));
            };
            let offset = if name == "DotaTime" { horn } else { 0 };
            Value::Number(dota_time(tick, offset))
        }
        "GetSelectedHeroName" => {
            let player = bounded_integer(vm, args, 0, 0, 9)?;
            vm.charge_fuel(384)?;
            let hero = super::players::selected_hero(&state, player);
            vm.new_string(
                hero.and_then(bota_core::hero_def)
                    .map_or("", |hero| hero.key)
                    .as_bytes(),
            )?
        }
        "SelectHero" => {
            let player = bounded_integer(vm, args, 0, 0, 9)?;
            vm.charge_fuel(384 + 2 * bota_core::HERO_COUNT as u64)?;
            let name = string(vm, args, 1)?;
            let hero = std::str::from_utf8(name)
                .ok()
                .and_then(bota_core::hero_by_key);
            super::players::select_hero(&mut state, player, hero);
            return Ok(0);
        }
        "GetTeamMember" => team_member(vm, args, &mut state)?,
        "GetUnitToUnitDistance" => {
            vm.charge_fuel(1 + 2 * crate::state::HANDLE_FUEL)?;
            let first_id = state.id(vm.arg(args, 0));
            let second_id = state.id(vm.arg(args, 1));
            let (Some(first_id), Some(second_id)) = (first_id, second_id) else {
                return Err(vm.error("two unit handles expected"));
            };
            let pos = |id| {
                if state.workshop_layout {
                    state.askable(id).then(|| state.position(id)).flatten()
                } else {
                    state.unit(id).map(|unit| unit.pos)
                }
            };
            Value::Number(match (pos(first_id), pos(second_id)) {
                (Some(a), Some(b)) => distance(a, b),
                _ if state.workshop_layout => 0.0,
                _ => return Err(vm.error("two unit handles expected")),
            })
        }
        _ => unreachable!("registered global"),
    };
    vm.results(&[value])
}

fn team_member(vm: &mut Vm, args: Args, state: &mut State) -> Result<Value, LuaError> {
    let index = integer(vm, args, 0)?;
    vm.charge_fuel(
        super::CALL_FUEL
            + state
                .snapshot
                .as_ref()
                .map_or(0, |snapshot| snapshot.players.len()) as u64,
    )?;
    let id = index
        .checked_sub(1)
        .and_then(|index| usize::try_from(index).ok())
        .and_then(|index| {
            state
                .snapshot
                .as_ref()?
                .players
                .iter()
                .filter(|player| player.team == state.team)
                .nth(index)?
                .unit
        });
    state.handle(vm, id)
}

fn item_cost(vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let key = string_id(vm, args, 0)?;
    vm.charge_fuel(crate::catalogue_keys::ITEM_LOOKUP_FUEL)?;
    let cost = crate::catalogue_keys::item_by_key(string_bytes(vm, key))
        .and_then(bota_core::item_def)
        .map_or(0, |item| item.cost);
    vm.results(&[Value::Number(f64::from(cost))])
}

fn utility(
    _context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    name: &'static str,
) -> Result<usize, LuaError> {
    let x = vector::number(vm, args, 0)?;
    let a = vector::number(vm, args, 1)?;
    let b = vector::number(vm, args, 2)?;
    let value = if name == "Clamp" {
        if a > b {
            return Err(vm.error("Clamp minimum exceeds maximum"));
        }
        x.clamp(a, b)
    } else {
        let c = vector::number(vm, args, 3)?;
        let d = vector::number(vm, args, 4)?;
        if a == b {
            if x >= b { d } else { c }
        } else {
            c + ((x - a) / (b - a)).clamp(0.0, 1.0) * (d - c)
        }
    };
    if !value.is_finite() {
        return Err(vm.error("numeric result is not finite"));
    }
    vm.results(&[Value::Number(value)])
}
