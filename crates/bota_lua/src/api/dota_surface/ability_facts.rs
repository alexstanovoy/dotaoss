//! Ability and item facts the base ability surface lacks.

use luagee::{Args, Lua, LuaError, Value, Vm};

use crate::{
    BindingError,
    api::{
        abilities::{self, Identity},
        context::{ApiContext, register_abilities, register_named_abilities},
    },
};

/// Abilities Dota's `IsStealable` refused in the audit's runs, which the definitions do not mark. The audit read
/// ten heroes' abilities; the flags of the others are unread, and belong in the definitions.
const NOT_STEALABLE: [&str; 4] = [
    "dazzle_through_the_realm",
    "oracle_diviners_deck",
    "viper_poison_attack",
    "zuus_lightning_hands",
];
/// Abilities Dota's `ProcsMagicStick` refused in the audit's runs, which the definitions do not mark.
const NO_MAGIC_STICK: [&str; 3] = [
    "dazzle_nothl_projection_end",
    "dazzle_through_the_realm",
    "witch_doctor_voodoo_restoration",
];

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_named_abilities(
        lua,
        context,
        &[
            "CanBeDisassembled",
            "GetChannelledManaCostPerSecond",
            "GetInitialCharges",
            "GetSecondaryCharges",
            "IsCombineLocked",
            "IsOwnersManaEnough",
            "IsStealable",
            "IsStolen",
            "ProcsMagicStick",
        ],
        read,
    )?;
    register_abilities(lua, context, &[("GetCaster", caster)])
}

fn read(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    name: &'static str,
) -> Result<usize, LuaError> {
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel(
        64 + crate::state::HANDLE_FUEL + (snapshot.units.len() + snapshot.players.len()) as u64,
    )?;
    let identity = abilities::identity(&state, vm.arg(args, 0))
        .ok_or_else(|| vm.arg_error(args, 0, "ability or item handle expected"))?;
    let item = match identity {
        Identity::Item { unit, slot, id } => state.item(unit, slot).filter(|item| item.id == id),
        _ => None,
    };
    let value = match name {
        "CanBeDisassembled" => Value::Boolean(item.is_some_and(|item| item.disassembly.is_some())),
        "IsCombineLocked" => Value::Boolean(item.is_some_and(|item| item.locked == Some(true))),
        "GetInitialCharges" | "GetSecondaryCharges" => {
            Value::Number(charges(identity, name == "GetInitialCharges"))
        }
        "IsOwnersManaEnough" => Value::Boolean(owner_mana_enough(&state, identity)),
        "IsStealable" => Value::Boolean(
            identity
                .ability_id()
                .and_then(bota_core::ability_def)
                // Dota calls an innate stealable, which Spell Steal in the match is not.
                .is_none_or(|def| {
                    (def.stealable || def.innate) && !NOT_STEALABLE.contains(&def.key)
                }),
        ),
        "ProcsMagicStick" => Value::Boolean(match identity {
            Identity::Item { .. } | Identity::GroundItem { .. } => false,
            Identity::Talent { .. } => true,
            _ => identity
                .ability_id()
                .and_then(bota_core::ability_def)
                .is_none_or(|def| def.procs_magic_stick && !NO_MAGIC_STICK.contains(&def.key)),
        }),
        "GetChannelledManaCostPerSecond" => Value::Number(0.0),
        "IsStolen" => Value::Boolean(false),
        _ => unreachable!("registered ability fact"),
    };
    vm.results(&[value])
}

/// What an item holds when bought, then what it holds besides; an ability holds none of either.
fn charges(identity: Identity, initial: bool) -> f64 {
    let Some(def) = identity.item_id().and_then(bota_core::item_def) else {
        return -1.0;
    };
    if initial { f64::from(def.charges) } else { 0.0 }
}

fn owner_mana_enough(state: &crate::state::State, identity: Identity) -> bool {
    let cost = abilities::view(state, identity).map_or(0, |view| view.mana_cost);
    state
        .unit(identity.owner())
        .is_none_or(|unit| unit.mana >= cost)
}

fn caster(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let owner = {
        let state = context.state.borrow();
        vm.charge_fuel(16 + crate::state::HANDLE_FUEL)?;
        abilities::identity(&state, vm.arg(args, 0))
            .ok_or_else(|| vm.arg_error(args, 0, "ability or item handle expected"))?
            .owner()
    };
    let value = context.unit_value(vm, Some(owner))?;
    vm.results(&[value])
}
