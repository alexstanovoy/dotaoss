//! Unit action orders, persistent controller queues, and inventory/cast action requests.

use bota_client_core::{
    IssuedOrder,
    bot_actions::{BotAction, BotActionMode, BotActionType},
};
use bota_proto::{EntityId, ItemSlot, Order, Target};
use luagee::{Args, Lua, LuaError, Value, Vm};

use super::{
    abilities::{self, Identity},
    context::{ApiContext, register_named_units, register_tagged_units, register_units},
    globals::{bounded_integer, exact_integer, optional_boolean},
    null_handles::{names_no_unit, unit_or_null},
    trees,
};
use crate::{BindingError, state::State, vector};

#[derive(Clone, Copy)]
enum DirectAction {
    MoveToLocation,
    MoveDirectly,
    QueueMoveToLocation,
    MoveToUnit,
    QueueAttackUnit,
}

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_named_units(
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
    )?;
    // Action_MoveDirectly skips the bot pathfinder, while its ordinary move order still uses it.
    register_tagged_units(
        lua,
        context,
        &[
            ("Action_MoveToLocation", DirectAction::MoveToLocation),
            ("Action_MoveDirectly", DirectAction::MoveDirectly),
            (
                "ActionQueue_MoveToLocation",
                DirectAction::QueueMoveToLocation,
            ),
            ("ActionQueue_AttackUnit", DirectAction::QueueAttackUnit),
        ],
        direct_action,
    )?;
    register_units(
        lua,
        context,
        &[
            ("ActionImmediate_SwapItems", swap),
            ("Action_MovePath", path),
        ],
    )?;
    register_named_units(
        lua,
        context,
        &[
            "GetCurrentActionType",
            "GetQueuedActionType",
            "NumQueuedActions",
        ],
        read_controller,
    )
}

pub(super) fn install_workshop_extensions(
    lua: &mut Lua,
    context: &ApiContext,
) -> Result<(), BindingError> {
    register_named_units(
        lua,
        context,
        &[
            "ActionQueue_AttackMove",
            "ActionPush_UseAbility",
            "ActionPush_UseAbilityOnEntity",
            "ActionPush_UseAbilityOnLocation",
            "ActionPush_UseAbilityOnTree",
        ],
        run_action,
    )?;
    register_tagged_units(
        lua,
        context,
        &[("Action_MoveToUnit", DirectAction::MoveToUnit)],
        direct_action,
    )?;
    register_tagged_units(
        lua,
        context,
        &[
            ("ActionImmediate_SellItem", false),
            ("ActionImmediate_DisassembleItem", true),
        ],
        sell_or_disassemble,
    )?;
    register_tagged_units(
        lua,
        context,
        &[
            ("Action_PickUpItem", false),
            ("ActionQueue_PickUpItem", true),
        ],
        pickup_item,
    )?;
    register_tagged_units(lua, context, &[("Action_DropItem", false)], drop_item)?;
    register_units(lua, context, &[("ActionQueue_Delay", delay)])
}

fn direct_action(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    kind: DirectAction,
) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let (action_type, order, once) = match kind {
        DirectAction::MoveToUnit => {
            let Some(target) = unit_or_null(context, vm, args, 1)? else {
                return Ok(0);
            };
            (
                BotActionType::MoveTo,
                Order::Move {
                    target: Target::Unit(target),
                },
                false,
            )
        }
        DirectAction::QueueAttackUnit => {
            let Some(target) = unit_or_null(context, vm, args, 1)? else {
                return Ok(0);
            };
            let once = optional_boolean(vm, args, 2)?;
            (
                BotActionType::Attack,
                Order::Attack {
                    target: Target::Unit(target),
                },
                once,
            )
        }
        _ => {
            let Some(pos) = vector::action_position(vm, vm.arg(args, 1))? else {
                return Ok(0);
            };
            (
                if matches!(kind, DirectAction::MoveDirectly) {
                    BotActionType::MoveDirectly
                } else {
                    BotActionType::MoveTo
                },
                Order::Move {
                    target: Target::Pos(pos),
                },
                false,
            )
        }
    };
    if matches!(kind, DirectAction::QueueMoveToLocation) {
        vm.charge_fuel(8)?;
    }
    let mode = match kind {
        DirectAction::QueueMoveToLocation | DirectAction::QueueAttackUnit => BotActionMode::Queue,
        _ => BotActionMode::Replace,
    };
    context.state.borrow_mut().request_action(
        vm,
        id,
        BotAction {
            kind: action_type,
            order,
            once,
            effect: None,
        },
        mode,
    )?;
    Ok(0)
}

pub(super) fn run_action(
    context: &ApiContext,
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
        let stop = optional_boolean(vm, args, 1)?;
        state.clear_actions(vm, id, stop)?;
        return Ok(0);
    }
    let once = name == "AttackUnit" && optional_boolean(vm, args, 2)?;
    let order = match name {
        "AttackMove" => {
            let Some(pos) = vector::action_position(vm, vm.arg(args, 1))? else {
                return Ok(0);
            };
            Order::Attack {
                target: Target::Pos(pos),
            }
        }
        "AttackUnit" => {
            if names_no_unit(&state, vm.arg(args, 1)) {
                return Ok(0);
            }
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
    let Some(unit) = state.or_stale_unit(vm, state.unit(id).map(Some), None)? else {
        return Ok(0);
    };
    let mut action =
        BotAction::ordinary(order, unit).ok_or_else(|| vm.error("unsupported controller order"))?;
    action.once = once;
    state.request_action(vm, id, action, mode)?;
    Ok(0)
}

fn cast_order(
    vm: &mut Vm,
    args: Args,
    state: &State,
    id: EntityId,
    name: &str,
) -> Result<Option<Order>, LuaError> {
    let scans = state
        .snapshot
        .as_ref()
        .map_or(0, |snapshot| snapshot.units.len() + snapshot.players.len());
    vm.charge_fuel(crate::state::HANDLE_FUEL + scans as u64)?;
    // Dota ignores a cast of the null ability.
    if state.workshop_layout && vm.arg(args, 1) == Value::Nil {
        return Ok(None);
    }
    let Some(ability) = abilities::resolve_owned_handle(
        state,
        vm,
        vm.arg(args, 1),
        |vm| vm.error("ability handle expected"),
        |ability| ability.owner() == id,
        "ability belongs to another unit",
    )?
    else {
        return Ok(None);
    };
    let Some(target) = ability_action_target(vm, state, args, name, ability)? else {
        return Ok(None);
    };
    ability
        .order_in(state, target)
        .map(Some)
        .ok_or_else(|| vm.error("ability has no cast slot"))
}

/// What the cast aims at; nothing when Dota would ignore the order, as for a nil unit.
fn ability_action_target(
    vm: &mut Vm,
    state: &State,
    args: Args,
    name: &str,
    ability: Identity,
) -> Result<Option<Target>, LuaError> {
    let target = match name {
        "UseAbilityOnEntity" => {
            if names_no_unit(state, vm.arg(args, 2)) {
                return Ok(None);
            }
            Target::Unit(
                state
                    .id(vm.arg(args, 2))
                    .ok_or_else(|| vm.error("unit handle expected"))?,
            )
        }
        "UseAbilityOnTree" => {
            let tree = exact_integer(vm, args, 2)?;
            let point = usize::try_from(tree)
                .ok()
                .and_then(|tree| trees::position(state, tree))
                .ok_or_else(|| vm.error("unknown tree identity"))?;
            Target::Pos(point)
        }
        "UseAbilityOnLocation" => {
            let Some(pos) = vector::action_position(vm, vm.arg(args, 2))? else {
                return Ok(None);
            };
            Target::Pos(pos)
        }
        _ => Target::None,
    };
    let endpoint = vm.arg(args, 3);
    if matches!(endpoint, Value::Nil)
        || !matches!(ability, Identity::Ability { id, .. } | Identity::SubAbility { id, .. }
            if bota_core::ability_def(id).is_some_and(|def| def.aim == bota_proto::Aim::Vector))
    {
        return Ok(Some(target));
    }
    match target {
        Target::Pos(start) if name == "UseAbilityOnLocation" => {
            let Some(end) = vector::action_position(vm, endpoint)? else {
                return Ok(None);
            };
            Ok(Some(Target::Vector { start, end }))
        }
        Target::Unit(unit) => {
            let Some(end) = vector::action_position(vm, endpoint)? else {
                return Ok(None);
            };
            Ok(Some(Target::VectorUnit { unit, end }))
        }
        _ => Ok(Some(target)),
    }
}

fn swap(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let from = bounded_integer(vm, args, 1, 0, i32::from(ItemSlot::TOWN_PORTAL.0))?;
    let to = bounded_integer(vm, args, 2, 0, i32::from(ItemSlot::TOWN_PORTAL.0))?;
    vm.charge_fuel(8)?;
    context.issue_hero(
        vm,
        id,
        Order::Swap {
            from: ItemSlot(from as u8),
            to: ItemSlot(to as u8),
        },
    )?;
    Ok(0)
}

fn path(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let actions = path_actions(vm, args)?;
    let mut state = context.state.borrow_mut();
    state.require_own(vm, id)?;
    state.request_actions(vm, id, &actions, BotActionMode::Replace)?;
    Ok(0)
}

/// The moves of the waypoint table in argument 1, in order.
pub(super) fn path_actions(vm: &mut Vm, args: Args) -> Result<Vec<BotAction>, LuaError> {
    let Value::Table(table) = vm.arg(args, 1) else {
        return Err(vm.arg_error(args, 1, "waypoint table expected"));
    };
    let bound = bota_core::rules::MAX_QUEUED_ORDERS;
    vm.charge_fuel(16 + bound as u64 * 8)?;
    let mut points = Vec::with_capacity(bound);
    let mut ended = false;
    for at in 1..=bound + 1 {
        let value = vm.raw_get(table, Value::Number(at as f64))?;
        if value == Value::Nil {
            ended = true;
            continue;
        }
        if ended {
            return Err(vm.arg_error(args, 1, "waypoint table has a hole"));
        }
        if at > bound {
            return Err(vm.error("movement path exceeds the waypoint limit"));
        }
        if let Some(point) = vector::action_position(vm, value)? {
            points.push(point);
        }
    }
    let orders = bota_client_core::movement_path_orders(&points)
        .ok_or_else(|| vm.error("movement path exceeds the waypoint limit"))?;
    Ok(orders
        .into_iter()
        .map(|issued| BotAction {
            kind: BotActionType::MoveToWaypoint,
            order: issued.order,
            once: false,
            effect: None,
        })
        .collect())
}

fn action_type_number(kind: BotActionType) -> f64 {
    match kind {
        BotActionType::Idle => 1.0,
        BotActionType::MoveTo | BotActionType::MoveToWaypoint => 2.0,
        BotActionType::MoveDirectly => 3.0,
        BotActionType::Attack => 4.0,
        BotActionType::AttackMove => 5.0,
        BotActionType::UseAbility => 6.0,
    }
}

fn read_controller(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    name: &'static str,
) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let state = context.state.borrow();
    vm.charge_fuel(
        8 + state
            .snapshot
            .as_ref()
            .map_or(0, |snapshot| snapshot.units.len()) as u64,
    )?;
    let body = state.controller_body(id);
    let value = if let Some(body) = body {
        let controller = &state.bots[state.bot_index()].actions[body];
        match name {
            "GetCurrentActionType" => action_type_number(controller.current_type()),
            "NumQueuedActions" => controller.queued_len() as f64,
            _ => {
                let at = bounded_integer(vm, args, 1, i32::MIN, i32::MAX)?;
                usize::try_from(at)
                    .ok()
                    .and_then(|at| controller.queued_type(at))
                    .map_or(-1.0, action_type_number)
            }
        }
    } else if name == "GetCurrentActionType" {
        0.0
    } else {
        -1.0
    };
    vm.results(&[Value::Number(value)])
}

fn sell_or_disassemble(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    disassemble: bool,
) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    if let Some(slot) = owned_item_slot(context, vm, args, id, 1)? {
        if !disassemble {
            let state = context.state.borrow();
            state.require_own(vm, id)?;
            // Dota 7.42a: Workshop ActionImmediate_SellItem away from any shop does not mark the
            // item for sell or auto-sell it on shop return. Only issue Order::Sell when the slot
            // can actually sell immediately (stash, universal shop, dead-hero sale, or at a shop).
            if !workshop_can_sell_now(&state, id, slot) {
                return Ok(0);
            }
        }
        let order = if disassemble {
            Order::Disassemble { slot }
        } else {
            Order::Sell { slot }
        };
        context.issue_hero(vm, id, order)?;
    }
    Ok(0)
}

fn workshop_can_sell_now(state: &State, id: EntityId, slot: ItemSlot) -> bool {
    if bota_core::in_stash(usize::from(slot.0)) || state.is_dead_hero(id) {
        return true;
    }
    let Some(snapshot) = state.snapshot.as_ref() else {
        return false;
    };
    let rules = snapshot.rules();
    if rules.universal_shop {
        return true;
    }
    let Some(unit) = state.unit(id) else {
        return false;
    };
    let shop = bota_core::MapShop::new(snapshot.map, &rules);
    bota_core::at_any_shop(&shop, unit.pos, unit.bound)
}

fn owned_item_slot(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    hero: EntityId,
    index: usize,
) -> Result<Option<ItemSlot>, LuaError> {
    let state = context.state.borrow();
    vm.charge_fuel(16 + crate::state::HANDLE_FUEL)?;
    let identity = abilities::resolve_owned_handle(
        &state,
        vm,
        vm.arg(args, index),
        |vm| vm.arg_error(args, index, "item handle expected"),
        |id| matches!(id, Identity::Item { unit, .. } if unit == hero),
        "item belongs to another unit",
    )?;
    Ok(identity.and_then(|id| match id {
        Identity::Item { slot, .. } => Some(slot),
        _ => None,
    }))
}

pub(super) fn pickup_item(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    queue: bool,
) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let mut state = context.state.borrow_mut();
    vm.charge_fuel(16 + crate::state::HANDLE_FUEL)?;
    state.require_own(vm, id)?;
    let Some(identity @ Identity::GroundItem { id: loot_id, .. }) =
        abilities::identity(&state, vm.arg(args, 1))
    else {
        return Ok(0);
    };
    if !abilities::valid(&state, identity) {
        return Ok(0);
    }
    state.order(
        vm,
        IssuedOrder {
            unit: None,
            order: Order::Take {
                target: Target::Unit(loot_id),
            },
            queue,
        },
    )?;
    Ok(0)
}

pub(super) fn drop_item(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    queue: bool,
) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let slot = owned_item_slot(context, vm, args, id, 1)?;
    let Some(pos) = vector::action_position(vm, vm.arg(args, 2))? else {
        return Ok(0);
    };
    let mut state = context.state.borrow_mut();
    state.require_own(vm, id)?;
    let Some(slot) = slot else {
        return Ok(0);
    };
    state.order(
        vm,
        IssuedOrder {
            unit: None,
            order: Order::Put {
                slot,
                target: Target::Pos(pos),
            },
            queue,
        },
    )?;
    Ok(0)
}

pub(super) fn delay(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let _ = vector::number(vm, args, 1)?;
    vm.charge_fuel(super::CALL_FUEL)?;
    let state = context.state.borrow();
    if state.controller_body(id).is_none() {
        return Err(vm.error("action requires the active bot"));
    }
    Ok(0)
}
