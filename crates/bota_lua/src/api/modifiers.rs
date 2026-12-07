//! Conditions and modifier metadata from received unit observations only.

use super::{
    context::{ApiContext, register_named_units},
    globals::{bounded_integer, seconds, string},
    *,
};
use bota_proto::{EffectId, StatusFlags, UnitKind, UnitView};

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_named_units(
        lua,
        context,
        &[
            "HasModifier",
            "NumModifiers",
            "GetModifierByName",
            "GetModifierName",
            "GetModifierRemainingDuration",
            "GetModifierStackCount",
            "IsIllusion",
            "IsStunned",
            "IsInvisible",
            "IsCastingAbility",
            "IsCreep",
            "IsTower",
        ],
        read,
    )
}

fn named_index(vm: &mut Vm, args: Args, unit: &UnitView) -> Result<Option<usize>, LuaError> {
    if !matches!(vm.arg(args, 1), Value::String(_)) {
        return Err(vm.arg_error(args, 1, "modifier name expected"));
    }
    let key = string(vm, args, 1)?;
    Ok(unit.effects.iter().position(|effect| {
        bota_core::effect_def(effect.id).is_some_and(|definition| definition.key.as_bytes() == key)
    }))
}

fn read(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    name: &'static str,
) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let state = context.state.borrow();
    if name == "GetModifierStackCount" {
        let index = bounded_integer(vm, args, 1, i32::MIN, i32::MAX)?;
        let snapshot = state.snapshot(vm)?;
        vm.charge_fuel(16 + 2 * snapshot.units.len() as u64 + snapshot.players.len() as u64)?;
        if !state.askable(id) {
            state.decline("GetModifierStackCount_cannot_be_seen");
            return vm.results(&[Value::Number(-1.0)]);
        }
        let count = state.unit(id).map_or(-1, |unit| {
            bota_client_core::unit_state::modifier_stack_count(unit, index)
        });
        return vm.results(&[Value::Number(count as f64)]);
    }
    let Some(unit) = state.unit(id) else {
        return read_dead_ally(vm, args, &state, id, name);
    };
    vm.charge_fuel(16 + unit.effects.len() as u64 * 8)?;
    let value = match name {
        "HasModifier" => Value::Boolean(named_index(vm, args, unit)?.is_some()),
        "GetModifierByName" => {
            Value::Number(named_index(vm, args, unit)?.map_or(-1.0, |index| index as f64))
        }
        "NumModifiers" => Value::Number(unit.effects.len() as f64),
        "IsIllusion" => Value::Boolean(
            unit.effects
                .iter()
                .any(|effect| effect.id == EffectId::ILLUSION),
        ),
        "IsStunned" => Value::Boolean(unit.statuses.bits & StatusFlags::STUNNED != 0),
        "IsInvisible" => Value::Boolean(unit.statuses.bits & StatusFlags::INVISIBLE != 0),
        "IsCastingAbility" => Value::Boolean(unit.statuses.bits & StatusFlags::CASTING != 0),
        "IsCreep" => Value::Boolean(bota_core::kind_def(unit.kind).creep),
        "IsTower" => Value::Boolean(unit.kind == UnitKind::Tower),
        "GetModifierName" | "GetModifierRemainingDuration" => {
            let index = if state.workshop_layout {
                bounded_integer(vm, args, 1, i32::MIN, i32::MAX)?
            } else {
                bounded_integer(vm, args, 1, 0, bota_proto::MAX_EFFECTS_PER_UNIT as i32 - 1)?
            };
            let effect = usize::try_from(index)
                .ok()
                .and_then(|index| unit.effects.get(index));
            let Some(effect) = effect else {
                let empty = if name == "GetModifierName" {
                    vm.new_string(b"")?
                } else if state.workshop_layout {
                    Value::Number(-1.0)
                } else {
                    Value::Number(0.0)
                };
                return vm.results(&[empty]);
            };
            if name == "GetModifierName" {
                let definition = bota_core::effect_def(effect.id)
                    .ok_or_else(|| vm.error("modifier definition is not known"))?;
                vm.new_string(definition.key.as_bytes())?
            } else {
                Value::Number(effect.ticks_left.map_or(-1.0, seconds))
            }
        }
        _ => return Err(vm.error("unknown modifier query")),
    };
    vm.results(&[value])
}

fn read_dead_ally(
    vm: &mut Vm,
    args: Args,
    state: &State,
    id: bota_proto::EntityId,
    name: &str,
) -> Result<usize, LuaError> {
    let dead_ally = state.is_dead_ally(id);
    state.or_stale_unit(vm, dead_ally.then_some(()), ())?;
    vm.charge_fuel(16)?;
    let value = match name {
        "HasModifier" | "GetModifierByName" => {
            if !matches!(vm.arg(args, 1), Value::String(_)) {
                return Err(vm.arg_error(args, 1, "modifier name expected"));
            }
            let _ = string(vm, args, 1)?;
            if name == "HasModifier" {
                Value::Boolean(false)
            } else {
                Value::Number(-1.0)
            }
        }
        "NumModifiers" => Value::Number(0.0),
        "IsIllusion" | "IsStunned" | "IsInvisible" | "IsCastingAbility" | "IsCreep" | "IsTower" => {
            Value::Boolean(false)
        }
        "GetModifierName" | "GetModifierRemainingDuration" => {
            if state.workshop_layout {
                let _ = bounded_integer(vm, args, 1, i32::MIN, i32::MAX)?;
                if name == "GetModifierName" {
                    vm.new_string(b"")?
                } else {
                    Value::Number(-1.0)
                }
            } else {
                let _ =
                    bounded_integer(vm, args, 1, 0, bota_proto::MAX_EFFECTS_PER_UNIT as i32 - 1)?;
                return Err(vm.error("modifier index is not present"));
            }
        }
        _ => return Err(vm.error("unknown modifier query")),
    };
    vm.results(&[value])
}
