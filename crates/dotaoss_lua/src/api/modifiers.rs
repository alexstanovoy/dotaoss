//! Conditions and modifier metadata from received unit observations only.

use super::{
    context::{ApiContext, register_named_units},
    globals::{bounded_integer, seconds, string},
    *,
};
use dotaoss_proto::{EffectId, ForcedPhase, Inflictor, ItemId, StatusFlags, UnitKind, UnitView};

#[derive(Clone, Copy)]
pub(super) struct Modifier {
    pub name: Option<&'static str>,
    prior_name: Option<&'static str>,
    ticks_left: Option<u32>,
    stacks: u32,
}

impl Modifier {
    fn from_state(name: &'static str, ticks_left: Option<u32>) -> Self {
        Self {
            name: Some(name),
            prior_name: None,
            ticks_left,
            stacks: 0,
        }
    }
}

pub(super) fn active_modifiers<'a>(
    state: &State,
    unit: &'a UnitView,
) -> impl Iterator<Item = Modifier> + 'a {
    let workshop = state.workshop_layout;
    let extras = if workshop {
        workshop_modifiers(state, unit)
    } else {
        [None; 8]
    };
    unit.effects
        .iter()
        .map(move |effect| {
            let key = dotaoss_core::effect_def(effect.id).map(|definition| definition.key);
            let name = if workshop && effect.id == EffectId::GUARDED {
                Some("modifier_tower_aura_bonus")
            } else if workshop
                && effect.id == EffectId::GHOST_FORM
                && let Some(Inflictor::Item(item)) = effect.inflictor
                && dotaoss_core::item_def(item)
                    .is_some_and(|definition| definition.key == "item_ethereal_blade")
            {
                Some("modifier_item_ethereal_blade_ethereal")
            } else {
                key
            };
            Modifier {
                name,
                prior_name: key.filter(|&key| Some(key) != name),
                ticks_left: effect.time.map(|time| time.left.count()),
                stacks: effect.stacks.unwrap_or(0),
            }
        })
        .chain(extras.into_iter().flatten())
}

fn workshop_modifiers(state: &State, unit: &UnitView) -> [Option<Modifier>; 8] {
    let player = state.player(unit.id);
    let upgrades = player
        .and_then(|player| player.upgrades)
        .unwrap_or_default();
    let teleports = state
        .snapshot
        .as_ref()
        .map_or(&[][..], |snapshot| &snapshot.teleports);
    let teleport = player.and_then(|player| {
        teleports
            .iter()
            .find(|teleport| teleport.slot == player.slot)
    });
    let structure = dotaoss_core::kind_def(unit.kind).structure;
    let travel = teleports
        .iter()
        .find(|teleport| !structure && teleport.building == unit.id);
    let force_staff = unit.forced.is_some_and(|forced| {
        forced.phase == ForcedPhase::Pushed
            && forced.inflictor == Some(Inflictor::Item(ItemId::FORCE_STAFF))
    });
    let carries = |key| {
        unit.items
            .iter()
            .take(dotaoss_core::rules::INVENTORY_SLOTS)
            .flatten()
            .any(|item| {
                item.mute_left().is_zero()
                    && dotaoss_core::item_def(item.id)
                        .is_some_and(|definition| definition.key == key)
            })
    };
    let scepter = player
        .and_then(|player| player.scepter_active)
        .unwrap_or_else(|| carries("item_ultimate_scepter"));
    [
        teleport.map(|teleport| {
            Modifier::from_state("modifier_teleporting", Some(teleport.ticks_left.count()))
        }),
        travel.map(|teleport| {
            Modifier::from_state(
                "modifier_boots_of_travel_incoming",
                Some(teleport.ticks_left.count()),
            )
        }),
        force_staff.then_some(Modifier::from_state(
            "modifier_item_forcestaff_active",
            None,
        )),
        (structure && unit.statuses.bits & StatusFlags::INVULNERABLE != 0)
            .then_some(Modifier::from_state("modifier_invulnerable", None)),
        (unit.statuses.bits & StatusFlags::INVISIBLE != 0)
            .then_some(Modifier::from_state("modifier_invisible", None)),
        upgrades.moon_shard.then_some(Modifier::from_state(
            "modifier_item_moon_shard_consumed",
            None,
        )),
        if upgrades.scepter_blessing {
            Some(Modifier::from_state(
                "modifier_item_ultimate_scepter_consumed",
                None,
            ))
        } else {
            scepter.then_some(Modifier::from_state("modifier_item_ultimate_scepter", None))
        },
        carries("item_sphere").then_some(Modifier::from_state("modifier_item_sphere", None)),
    ]
}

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

fn named_index(
    vm: &mut Vm,
    args: Args,
    state: &State,
    unit: &UnitView,
) -> Result<Option<usize>, LuaError> {
    if !matches!(vm.arg(args, 1), Value::String(_)) {
        return Err(vm.arg_error(args, 1, "modifier name expected"));
    }
    let key = string(vm, args, 1)?;
    Ok(active_modifiers(state, unit).position(|effect| {
        [effect.name, effect.prior_name]
            .into_iter()
            .flatten()
            .any(|name| name.as_bytes() == key)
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
            if state.workshop_layout {
                usize::try_from(index)
                    .ok()
                    .and_then(|index| active_modifiers(&state, unit).nth(index))
                    .map_or(-1, |modifier| i64::from(modifier.stacks))
            } else {
                dotaoss_client_sdk::unit_state::modifier_stack_count(unit, index)
            }
        });
        return vm.results(&[Value::Number(count as f64)]);
    }
    let Some(unit) = state.unit(id) else {
        return read_dead_ally(vm, args, &state, id, name);
    };
    vm.charge_fuel(16 + unit.effects.len() as u64 * 8)?;
    let value = match name {
        "HasModifier" => Value::Boolean(named_index(vm, args, &state, unit)?.is_some()),
        "GetModifierByName" => {
            Value::Number(named_index(vm, args, &state, unit)?.map_or(-1.0, |index| index as f64))
        }
        "NumModifiers" => Value::Number(active_modifiers(&state, unit).count() as f64),
        "IsIllusion" => Value::Boolean(
            unit.effects
                .iter()
                .any(|effect| effect.id == EffectId::ILLUSION),
        ),
        "IsStunned" => Value::Boolean(unit.statuses.bits & StatusFlags::STUNNED != 0),
        "IsInvisible" => Value::Boolean(unit.statuses.bits & StatusFlags::INVISIBLE != 0),
        "IsCastingAbility" => Value::Boolean(
            unit.action
                .is_some_and(|action| action.phase == dotaoss_proto::ActionPhase::CastPoint),
        ),
        "IsCreep" => Value::Boolean(dotaoss_core::kind_def(unit.kind).creep),
        "IsTower" => Value::Boolean(unit.kind == UnitKind::Tower),
        "GetModifierName" | "GetModifierRemainingDuration" => {
            let index = if state.workshop_layout {
                bounded_integer(vm, args, 1, i32::MIN, i32::MAX)?
            } else {
                bounded_integer(
                    vm,
                    args,
                    1,
                    0,
                    dotaoss_proto::MAX_EFFECTS_PER_UNIT as i32 - 1,
                )?
            };
            let effect = usize::try_from(index)
                .ok()
                .and_then(|index| active_modifiers(&state, unit).nth(index));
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
                let name = effect
                    .name
                    .ok_or_else(|| vm.error("modifier definition is not known"))?;
                vm.new_string(name.as_bytes())?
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
    id: dotaoss_proto::EntityId,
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
                let _ = bounded_integer(
                    vm,
                    args,
                    1,
                    0,
                    dotaoss_proto::MAX_EFFECTS_PER_UNIT as i32 - 1,
                )?;
                return Err(vm.error("modifier index is not present"));
            }
        }
        _ => return Err(vm.error("unknown modifier query")),
    };
    vm.results(&[value])
}
