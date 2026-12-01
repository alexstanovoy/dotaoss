use std::{cell::RefCell, rc::Rc};

use bota_client_core::bot_actions::BotActionMode;
use bota_proto::{Order, Target, Team};
use luagee::{Args, Lua, LuaError, Value, Vm};

use crate::{
    BindingError,
    state::State,
    vector::{self, Vectors},
};

#[cfg(test)]
mod added_fuel_tests;
#[cfg(test)]
mod compat_tests;
#[cfg(test)]
mod fuel_tests;
#[cfg(test)]
mod guard_tests;

pub(crate) mod abilities;
mod ability_extras;
mod ability_metadata;
mod ability_stage3;
mod activities;
mod additional_actions;
mod bot_controller;
mod buyback;
mod catalogue_queries;
pub(crate) mod chat;
mod constants;
pub(crate) mod context;
mod damage_history;
mod direction_stability;
mod distances;
mod environment;
mod estimates;
mod geometry;
mod globals;
mod glyph;
mod item_queries;
mod lane_desires;
mod lane_front;
pub(crate) mod match_metadata;
mod math_queries;
mod modifiers;
mod patterns;
pub(crate) mod players;
mod projectiles;
mod queries;
pub(crate) mod runes;
pub(crate) mod shop;
#[cfg(test)]
mod stage3_tests;
mod structures;
pub(crate) mod trees;
pub(crate) mod undefined_reads;
mod unit_data;
mod unit_lists;
mod unit_names;
mod unit_queries;
mod unit_state;
mod unit_statistics;
mod workshop_compat;
mod workshop_queries;
mod workshop_stage3;
#[cfg(test)]
mod workshop_tests;

pub(crate) type Shared = Rc<RefCell<State>>;

// Fixed-work queries charge explicitly; families with scan/read charges keep their own cost model.
const CALL_FUEL: u64 = 8;

pub(crate) fn install(lua: &mut Lua, state: Shared, vectors: Vectors) -> Result<(), BindingError> {
    let methods = lua.vm().new_table()?;
    lua.pin(Value::Table(methods))?;
    {
        let mut borrowed = state.borrow_mut();
        borrowed.unit_methods = Some(methods);
        borrowed.vectors = Some(vectors);
    }
    lua.set_global("CDOTA_Bot_Script", Value::Table(methods))?;
    let context = context::ApiContext::new(state, vectors);
    context::register_globals(
        lua,
        &context,
        &[
            ("GetTeam", get_team),
            ("GetScriptDirectory", get_script_directory),
        ],
    )?;
    install_queries(lua, &context)?;
    abilities::install(lua, &context)?;
    ability_extras::install(lua, &context)?;
    ability_metadata::install(lua, &context)?;
    workshop_queries::install(lua, &context)?;
    workshop_compat::install(lua, &context)?;
    runes::install(lua, &context)?;
    shop::install(lua, &context)?;
    item_queries::install(lua, &context)?;
    glyph::install(lua, &context)?;
    buyback::install(lua, &context)?;
    install_unit_reads(lua, &context)?;
    install_bot_state(lua, &context)?;
    install_actions(lua, &context)?;
    constants::install(lua)?;
    Ok(())
}

fn get_team(context: &context::ApiContext, vm: &mut Vm, _: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(CALL_FUEL)?;
    vm.results(&[Value::Number(team_number(context.state.borrow().team))])
}

fn get_script_directory(
    _context: &context::ApiContext,
    vm: &mut Vm,
    _: Args,
) -> Result<usize, LuaError> {
    vm.charge_fuel(CALL_FUEL)?;
    let value = vm.new_string(b"bots")?;
    vm.results(&[value])
}

pub(crate) fn install_workshop_extensions(
    lua: &mut Lua,
    state: Shared,
) -> Result<(), BindingError> {
    let vectors = state.borrow().vectors.expect("vectors");
    let context = context::ApiContext::new(state, vectors);
    constants::install_workshop_extensions(lua)?;
    ability_stage3::install(lua, &context)?;
    workshop_stage3::install(lua, &context)?;
    context::register_named_units(
        lua,
        &context,
        &[
            "ActionQueue_AttackMove",
            "ActionPush_UseAbility",
            "ActionPush_UseAbilityOnEntity",
            "ActionPush_UseAbilityOnLocation",
            "ActionPush_UseAbilityOnTree",
        ],
        run_action,
    )
}

fn install_queries(lua: &mut Lua, context: &context::ApiContext) -> Result<(), BindingError> {
    patterns::install(lua, context)?;
    environment::install(lua, context)?;
    bot_controller::install(lua, context)?;
    direction_stability::install(lua, context)?;
    catalogue_queries::install(lua, context)?;
    chat::install(lua, context)?;
    additional_actions::install(lua, context)?;
    trees::install(lua, context)?;
    distances::install(lua, context)?;
    damage_history::install(lua, context)?;
    estimates::install(lua, context)?;
    activities::install(lua, context)?;
    projectiles::install(lua, context)?;
    globals::install(lua, context)?;
    lane_desires::install(lua, context)?;
    lane_front::install(lua, context)?;
    match_metadata::install(lua, context)?;
    math_queries::install(lua, context)?;
    structures::install(lua, context)?;
    players::install(lua, context)?;
    unit_lists::install(lua, context)?;
    unit_statistics::install(lua, context)?;
    unit_state::install(lua, context)?;
    unit_queries::install(lua, context)?;
    modifiers::install(lua, context)?;
    queries::install(lua, context)
}

fn team_number(team: Team) -> f64 {
    match team {
        Team::Radiant => 2.0,
        Team::Dire => 3.0,
        Team::Neutral => 4.0,
    }
}

/// A unit's health pool. A dead hero keeps its own, as its seat last knew it, so its health
/// over its pool is zero.
fn max_health(state: &State, id: bota_proto::EntityId, unit: Option<&bota_proto::UnitView>) -> i32 {
    unit.map(|unit| unit.max_hp)
        .or_else(|| state.player(id)?.statistics.map(|known| known.max_hp))
        .unwrap_or(0)
}

fn install_unit_reads(lua: &mut Lua, context: &context::ApiContext) -> Result<(), BindingError> {
    context::register_named_units(
        lua,
        context,
        &[
            "IsNull",
            "IsAlive",
            "GetMaxHealth",
            "GetUnitName",
            "GetTeam",
            "CanBeSeen",
            "GetLevel",
            "IsInvulnerable",
            "IsMagicImmune",
            "IsChanneling",
            "IsUsingAbility",
            "HasScepter",
        ],
        unit_read,
    )
}

fn unit_read(
    context: &context::ApiContext,
    vm: &mut Vm,
    args: Args,
    name: &'static str,
) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let state = context.state.borrow();
    let unit = state.unit(id);
    let dead = state.is_dead_hero(id);
    let value = match name {
        "HasScepter" => Value::Boolean(
            state
                .player(id)
                .and_then(|player| player.scepter_active)
                .unwrap_or_else(|| {
                    unit.is_some_and(|unit| {
                        bota_client_core::AbilityEvalContext::from_unit(unit).scepter
                    })
                }),
        ),
        "IsInvulnerable" | "IsMagicImmune" | "IsChanneling" | "IsUsingAbility" => {
            let flag = match name {
                "IsInvulnerable" => bota_proto::StatusFlags::INVULNERABLE,
                "IsMagicImmune" => bota_proto::StatusFlags::MAGIC_IMMUNE,
                "IsChanneling" => bota_proto::StatusFlags::CHANNELLING,
                _ => bota_proto::StatusFlags::CASTING,
            };
            Value::Boolean(unit.is_some_and(|unit| unit.statuses.bits & flag != 0))
        }
        "IsNull" => Value::Boolean(if state.workshop_layout {
            !state.askable(id)
        } else {
            unit.is_none() && state.player(id).is_none()
        }),
        "IsAlive" => Value::Boolean(if state.workshop_layout {
            !dead
                && state
                    .visible_unit(id)
                    .is_some_and(|known| known.unit.hp > 0)
        } else {
            !dead && unit.is_some_and(|unit| unit.hp > 0)
        }),
        "GetMaxHealth" => Value::Number(f64::from(max_health(&state, id, unit))),
        "GetLevel" => Value::Number(state.player(id).map_or_else(
            || unit.map_or(0.0, |unit| f64::from(unit.level)),
            |player| f64::from(player.level),
        )),
        "GetTeam" => Value::Number(state.player(id).map_or_else(
            || unit.map_or(4.0, |unit| team_number(unit.team)),
            |player| team_number(player.team),
        )),
        "CanBeSeen" => Value::Boolean(state.visible_unit(id).is_some()),
        "GetUnitName" => {
            vm.charge_fuel(32)?;
            let key = unit_names::key(&state, id).unwrap_or_default();
            vm.new_string(key.as_bytes())?
        }
        _ => unreachable!("registered unit read"),
    };
    vm.results(&[value])
}

fn install_actions(lua: &mut Lua, context: &context::ApiContext) -> Result<(), BindingError> {
    context::register_named_units(
        lua,
        context,
        &[
            "Action_AttackMove",
            "Action_AttackUnit",
            "Action_ClearActions",
            "Action_UseAbility",
            "Action_UseAbilityOnEntity",
            "Action_UseAbilityOnLocation",
            "Action_UseAbilityOnTree",
            "ActionQueue_UseAbility",
            "ActionQueue_UseAbilityOnEntity",
            "ActionQueue_UseAbilityOnLocation",
            "ActionQueue_UseAbilityOnTree",
        ],
        run_action,
    )
}

fn run_action(
    context: &context::ApiContext,
    vm: &mut Vm,
    args: Args,
    full_name: &'static str,
) -> Result<usize, LuaError> {
    let (prefix, name) = full_name.split_once('_').expect("action prefix");
    let mode = match prefix {
        "ActionQueue" => BotActionMode::Queue,
        "ActionPush" => BotActionMode::Push,
        _ => BotActionMode::Replace,
    };
    let id = context.receiver(vm, args)?;
    let mut state = context.state.borrow_mut();
    // The hero and the minions it drives take every action; in Workshop packs couriers cannot
    // attack (matching Dota 2), while legacy non-Workshop embeddings allow courier attack/clear.
    let allow_courier = if state.workshop_layout {
        name == "ClearActions"
    } else {
        matches!(name, "AttackMove" | "AttackUnit" | "ClearActions")
    };
    let allowed = match state.controller_body(id) {
        Some(1) => allow_courier,
        Some(_) => true,
        None => false,
    };
    if !allowed {
        return Err(vm.error("action requires the active bot"));
    }
    if name == "ClearActions" {
        let stop = globals::optional_boolean(vm, args, 1)?;
        state.clear_actions(vm, id, stop)?;
        return Ok(0);
    }
    let once = name == "AttackUnit" && globals::optional_boolean(vm, args, 2)?;
    let order = match name {
        "AttackMove" => Order::Attack {
            target: Target::Pos(vector::position(vm, vm.arg(args, 1))?),
        },
        "AttackUnit" => {
            let target = state
                .id(vm.arg(args, 1))
                .ok_or_else(|| vm.arg_error(args, 1, "unit handle expected"))?;
            Order::Attack {
                target: Target::Unit(target),
            }
        }
        _ => {
            let Some(order) = cast_order(vm, args, &state, id, name)? else {
                return Ok(0);
            };
            order
        }
    };
    let Some(unit) = state.unit(id) else {
        if state.workshop_layout {
            return Ok(0);
        }
        return Err(vm.error("unit is no longer known"));
    };
    let mut action = bota_client_core::bot_actions::BotAction::ordinary(order, unit)
        .ok_or_else(|| vm.error("unsupported controller order"))?;
    action.once = once;
    state.request_action(vm, id, action, mode)?;
    Ok(0)
}

fn cast_order(
    vm: &mut Vm,
    args: Args,
    state: &State,
    id: bota_proto::EntityId,
    name: &str,
) -> Result<Option<Order>, LuaError> {
    let scans = state
        .snapshot
        .as_ref()
        .map_or(0, |snapshot| snapshot.units.len() + snapshot.players.len());
    vm.charge_fuel(crate::state::HANDLE_FUEL + scans as u64)?;
    let ability = abilities::identity(state, vm.arg(args, 1))
        .ok_or_else(|| vm.error("ability handle expected"))?;
    if !abilities::valid(state, ability) {
        if state.workshop_layout && ability.owner() == id {
            return Ok(None);
        }
        return Err(vm.error("stale ability handle"));
    }
    if ability.owner() != id {
        return Err(vm.error("ability belongs to another unit"));
    }
    let target = ability_action_target(vm, state, args, name, ability)?;
    ability
        .order_in(state, target)
        .map(Some)
        .ok_or_else(|| vm.error("ability has no cast slot"))
}

fn ability_action_target(
    vm: &mut Vm,
    state: &State,
    args: Args,
    name: &str,
    ability: abilities::Identity,
) -> Result<Target, LuaError> {
    let target = match name {
        "UseAbilityOnEntity" => Target::Unit(
            state
                .id(vm.arg(args, 2))
                .ok_or_else(|| vm.error("unit handle expected"))?,
        ),
        "UseAbilityOnTree" => {
            let tree = globals::exact_integer(vm, args, 2)?;
            let point = usize::try_from(tree)
                .ok()
                .and_then(|tree| trees::position(state, tree))
                .ok_or_else(|| vm.error("unknown tree identity"))?;
            Target::Pos(point)
        }
        "UseAbilityOnLocation" => Target::Pos(vector::position(vm, vm.arg(args, 2))?),
        _ => Target::None,
    };
    let endpoint = vm.arg(args, 3);
    if matches!(endpoint, Value::Nil)
        || !matches!(ability, abilities::Identity::Ability { id, .. } | abilities::Identity::SubAbility { id, .. }
            if bota_core::ability_def(id).is_some_and(|def| def.aim == bota_proto::Aim::Vector))
    {
        return Ok(target);
    }
    match target {
        Target::Pos(start) if name == "UseAbilityOnLocation" => Ok(Target::Vector {
            start,
            end: vector::position(vm, endpoint)?,
        }),
        Target::Unit(unit) => Ok(Target::VectorUnit {
            unit,
            end: vector::position(vm, endpoint)?,
        }),
        _ => Ok(target),
    }
}

fn install_bot_state(lua: &mut Lua, context: &context::ApiContext) -> Result<(), BindingError> {
    context::register_named_units(
        lua,
        context,
        &[
            "GetGold",
            "GetRespawnTime",
            "GetActiveMode",
            "GetActiveModeDesire",
            "SetTarget",
            "GetTarget",
            "SetNextItemPurchaseValue",
            "GetNextItemPurchaseValue",
            "IsHero",
        ],
        bot_state,
    )
}

fn bot_state(
    context: &context::ApiContext,
    vm: &mut Vm,
    args: Args,
    name: &'static str,
) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let mut state = context.state.borrow_mut();
    let active = state.bot_index();
    let index = state.owner_slot(id).and_then(|slot| state.seat_index(slot));
    let value = match name {
        "GetGold" | "GetRespawnTime" => Value::Number(state.player(id).map_or(0.0, |player| {
            if name == "GetGold" {
                f64::from(
                    state
                        .purchases
                        .as_ref()
                        .and_then(|projection| projection.gold(player.slot))
                        .or(player.gold)
                        .unwrap_or(0),
                )
            } else {
                globals::seconds(player.respawn_left)
            }
        })),
        "GetActiveMode" => Value::Number(index.map_or(0.0, |index| {
            f64::from(crate::team::engine_mode(state.bots[index].mode))
        })),
        "GetActiveModeDesire" => Value::Number(index.map_or(0.0, |index| state.bots[index].desire)),
        "GetNextItemPurchaseValue" => {
            Value::Number(index.map_or(0.0, |index| f64::from(state.bots[index].next_purchase)))
        }
        "GetTarget" => {
            let target = index.and_then(|index| state.bots[index].target);
            state.handle(vm, target)?
        }
        "SetTarget" => {
            if Some(id) != state.own_id() {
                return Err(vm.error("mutation requires the active bot"));
            }
            let target = vm.arg(args, 1);
            state.bots[active].target = if target == Value::Nil {
                None
            } else {
                Some(
                    state
                        .id(target)
                        .ok_or_else(|| vm.error("unit handle expected"))?,
                )
            };
            return Ok(0);
        }
        "SetNextItemPurchaseValue" => {
            if Some(id) != state.own_id() {
                return Err(vm.error("mutation requires the active bot"));
            }
            let value = globals::integer(vm, args, 1)?;
            state.bots[active].next_purchase = i32::try_from(value)
                .map_err(|_| vm.error("purchase value is outside integer range"))?;
            return Ok(0);
        }
        "IsHero" => Value::Boolean(
            state.player(id).is_some()
                || state
                    .unit(id)
                    .is_some_and(|unit| unit.kind == bota_proto::UnitKind::Hero),
        ),
        _ => unreachable!("registered bot state"),
    };
    vm.results(&[value])
}
