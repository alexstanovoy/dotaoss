//! Orders the base action surface lacked: the Push forms of the attack and movement actions, the Queue forms of
//! the movement actions, the item combine lock and the delay.

use crate::engine::{Args, Lua, LuaError, Value, Vm};
use dotaoss_bot_sdk::bot_actions::{BotAction, BotActionMode, BotActionType};
use dotaoss_proto::{ItemSlot, NavTarget, Order};

use crate::{
    BindingError,
    api::{
        CALL_FUEL,
        abilities::{self, Identity},
        actions::{delay, drop_item, path_actions, pickup_item, run_action},
        context::{
            ApiContext, register_named_units, register_tagged_units, register_unit, register_units,
        },
        globals::boolean,
        null_handles::unit_or_null,
        runes::pick_up_rune,
    },
    vector,
};

#[derive(Clone, Copy)]
enum Move {
    ToLocation,
    Directly,
    ToUnit,
    Path,
}

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_named_units(
        lua,
        context,
        &["ActionPush_AttackMove", "ActionPush_AttackUnit"],
        run_action,
    )?;
    register_tagged_units(
        lua,
        context,
        &[
            (
                "ActionPush_MoveToLocation",
                (Move::ToLocation, BotActionMode::Push),
            ),
            (
                "ActionPush_MoveDirectly",
                (Move::Directly, BotActionMode::Push),
            ),
            ("ActionPush_MoveToUnit", (Move::ToUnit, BotActionMode::Push)),
            ("ActionPush_MovePath", (Move::Path, BotActionMode::Push)),
            (
                "ActionQueue_MoveDirectly",
                (Move::Directly, BotActionMode::Queue),
            ),
            (
                "ActionQueue_MoveToUnit",
                (Move::ToUnit, BotActionMode::Queue),
            ),
            ("ActionQueue_MovePath", (Move::Path, BotActionMode::Queue)),
        ],
        movement,
    )?;
    register_tagged_units(
        lua,
        context,
        &[("ActionPush_PickUpItem", BotActionMode::Push)],
        pickup_item,
    )?;
    register_tagged_units(
        lua,
        context,
        &[
            ("ActionPush_PickUpRune", BotActionMode::Push),
            ("ActionQueue_PickUpRune", BotActionMode::Queue),
        ],
        pick_up_rune,
    )?;
    register_tagged_units(
        lua,
        context,
        &[
            ("ActionPush_DropItem", BotActionMode::Push),
            ("ActionQueue_DropItem", BotActionMode::Queue),
        ],
        drop_item,
    )?;
    register_tagged_units(
        lua,
        context,
        &[
            ("Action_Delay", BotActionMode::Replace),
            ("ActionPush_Delay", BotActionMode::Push),
        ],
        delay,
    )?;
    register_units(
        lua,
        context,
        &[
            ("Action_UseShrine", use_shrine),
            ("ActionPush_UseShrine", use_shrine),
            ("ActionQueue_UseShrine", use_shrine),
        ],
    )?;
    register_unit(
        lua,
        context,
        "ActionImmediate_SetItemCombineLock",
        set_combine_lock,
    )
}

/// `Action_UseShrine(shrine)` and its Push and Queue forms. The map has no shrine to walk to, so the call is
/// checked and has no effect.
fn use_shrine(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let _ = context.receiver(vm, args)?;
    let _ = unit_or_null(context, vm, args, 1)?;
    vm.charge_fuel(CALL_FUEL)?;
    Ok(0)
}

fn movement(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    (kind, mode): (Move, BotActionMode),
) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let (action_type, order) = match kind {
        Move::Path => {
            let actions = path_actions(vm, args)?;
            let mut state = context.state.borrow_mut();
            state.require_own(vm, id)?;
            state.request_actions(vm, id, &actions, mode)?;
            return Ok(0);
        }
        Move::ToUnit => {
            let Some(target) = unit_or_null(context, vm, args, 1)? else {
                return Ok(0);
            };
            (
                BotActionType::MoveTo,
                Order::Move {
                    target: NavTarget::Unit(target),
                },
            )
        }
        Move::ToLocation | Move::Directly => {
            let Some(pos) = vector::action_position(vm, vm.arg(args, 1))? else {
                return Ok(0);
            };
            (
                if matches!(kind, Move::Directly) {
                    BotActionType::MoveDirectly
                } else {
                    BotActionType::MoveTo
                },
                Order::Move {
                    target: NavTarget::Pos(pos),
                },
            )
        }
    };
    context.state.borrow_mut().request_action(
        vm,
        id,
        BotAction {
            kind: action_type,
            order,
            once: false,
            effect: None,
        },
        mode,
    )?;
    Ok(0)
}

fn set_combine_lock(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let locked = boolean(vm, args, 2)?;
    let slot = {
        let state = context.state.borrow();
        vm.charge_fuel(16 + crate::state::HANDLE_FUEL)?;
        if state.workshop_layout && vm.arg(args, 1) == Value::Nil {
            return Ok(0);
        }
        let identity = abilities::resolve_owned_handle(
            &state,
            vm,
            vm.arg(args, 1),
            |vm| vm.arg_error(args, 1, "item handle expected"),
            |identity| matches!(identity, Identity::Item { unit, .. } if unit == id),
            "item belongs to another unit",
        )?;
        identity.and_then(|identity| match identity {
            Identity::Item { slot, .. } => ItemSlot::new(slot),
            _ => None,
        })
    };
    if let Some(slot) = slot {
        context.issue_hero(vm, id, Order::SetCombineLock { slot, locked })?;
    }
    Ok(0)
}
