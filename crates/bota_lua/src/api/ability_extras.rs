//! Name conventions over shared visible cast and catalogue channel queries.
use super::{
    abilities::{self, Identity},
    context::{ApiContext, register_named_abilities},
    globals::millis_f64,
    *,
};
use bota_proto::{Attribute, ItemId};
pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_named_abilities(
        lua,
        context,
        &["GetChannelTime", "IsInAbilityPhase", "GetPowerTreadsStat"],
        read,
    )
}
fn read(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    name: &'static str,
) -> Result<usize, LuaError> {
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    let unit_lookup = 1 + u64::from(snapshot.units.len().max(1).ilog2());
    vm.charge_fuel(16 + crate::state::HANDLE_FUEL + unit_lookup + snapshot.players.len() as u64)?;
    let identity = abilities::identity(&state, vm.arg(args, 0))
        .ok_or_else(|| vm.arg_error(args, 0, "ability or item handle expected"))?;
    let value = match name {
        "GetChannelTime" => channel(&state, identity),
        "IsInAbilityPhase" => phase(&state, identity),
        "GetPowerTreadsStat" => treads(&state, identity),
        _ => unreachable!(),
    };
    vm.results(&[value])
}
fn channel(state: &State, identity: Identity) -> Value {
    let time = match identity {
        Identity::Ability { unit, slot, id } => bota_core::ability_channel_time(
            id,
            state
                .ability_book(unit)
                .and_then(|book| {
                    book.get(usize::from(slot.0))
                        .filter(|entry| entry.id == id)
                        .or_else(|| book.iter().find(|entry| entry.id == id))
                })
                .map_or(0, |ability| ability.level),
        ),
        Identity::SubAbility { unit, id } => bota_core::ability_channel_time(
            id,
            state
                .ability_book(unit)
                .and_then(|book| book.iter().find(|entry| entry.id == id))
                .map_or(0, |ability| ability.level),
        ),
        Identity::Innate { id, .. } => bota_core::ability_channel_time(id, 1),
        Identity::Item { id, .. } | Identity::GroundItem { item: id, .. } => {
            bota_core::item_channel_time(id)
        }
        Identity::Talent { .. } => Some(bota_core::Ms(0)),
    };
    time.map_or(Value::Nil, |time| Value::Number(millis_f64(time.0)))
}
fn phase(state: &State, identity: Identity) -> Value {
    if matches!(identity, Identity::GroundItem { .. }) || state.is_dead_hero(identity.owner()) {
        return Value::Boolean(false);
    }
    let known = state.visible_unit(identity.owner());
    let phase = known.and_then(|known| match identity {
        Identity::Ability { id, .. }
        | Identity::SubAbility { id, .. }
        | Identity::Innate { id, .. } => {
            Some(bota_client_core::spell_in_cast_point(&known.unit, id))
        }
        Identity::Item { .. } => bota_client_core::item_in_cast_point(&known.unit),
        Identity::Talent { .. } | Identity::GroundItem { .. } => Some(false),
    });
    phase.map_or(Value::Nil, Value::Boolean)
}
fn treads(state: &State, identity: Identity) -> Value {
    let Identity::Item { unit, slot, id } = identity else {
        return Value::Number(-1.0);
    };
    if id != ItemId::POWER_TREADS {
        return Value::Number(-1.0);
    }
    let observed = state.askable(unit);
    if !observed {
        state.decline("GetPowerTreadsStat_item_not_seen");
        return Value::Number(-1.0);
    }
    let mode = state
        .item(unit, slot)
        .filter(|item| item.id == id)
        .and_then(|item| item.mode);
    let Some(mode) = mode else {
        state.decline("GetPowerTreadsStat_mode_not_received");
        return Value::Nil;
    };
    Value::Number(f64::from(match mode {
        Attribute::Strength => 0,
        Attribute::Agility => 1,
        Attribute::Intelligence => 2,
    }))
}
