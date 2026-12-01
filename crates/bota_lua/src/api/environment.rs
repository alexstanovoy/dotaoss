//! Public map locations and the receiving team's courier roster.
use super::{
    context::{ApiContext, register_global, register_unit},
    globals::{bounded_integer, integer, string},
};
use crate::BindingError;
use bota_client_core::IssuedOrder;
use bota_proto::{AbilityId, AbilitySlot, Order, Target, UnitKind};
use luagee::{Args, Lua, LuaError, Value, Vm};
pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    for (name, value) in [
        ("SHOP_HOME", 0),
        ("SHOP_SIDE", 1),
        ("SHOP_SECRET", 2),
        ("SHOP_SIDE2", 4),
        ("SHOP_SECRET2", 5),
        ("GAME_STATE_HERO_SELECTION", 2),
        ("GAME_STATE_PRE_GAME", 4),
        ("GAME_STATE_GAME_IN_PROGRESS", 5),
        ("GAME_STATE_POST_GAME", 6),
    ] {
        lua.set_global(name, Value::Number(f64::from(value)))?;
    }
    register_global(lua, context, "GetShopLocation", shop_location)?;
    register_unit(lua, context, "DistanceFromSideShop", side_distance)?;
    register_global(lua, context, "GetNumCouriers", courier_count)?;
    register_global(lua, context, "GetCourier", courier)?;
    register_global(lua, context, "GetCourierForPlayer", courier_for_player)?;
    register_unit(lua, context, "ActionImmediate_Courier", courier_action)?;
    register_global(lua, context, "GetGameState", game_state)?;
    register_global(lua, context, "IsItemPurchasedFromSideShop", side_item)
}
fn courier_action(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(args.len().saturating_sub(3) as u64)?;
    if args.len() < 3 || (3..args.len()).any(|index| vm.arg(args, index) != Value::Nil) {
        return Err(vm.error("ActionImmediate_Courier expects a courier and an action"));
    }
    let hero = context.receiver(vm, args)?;
    if vm.arg(args, 1) == Value::Nil {
        let _ = bounded_integer(vm, args, 2, 0, i32::MAX)?;
        let state = context.state.borrow();
        if let Some(snapshot) = &state.snapshot {
            vm.charge_fuel(32 + 5 * (snapshot.units.len() + snapshot.players.len()) as u64)?;
        }
        return vm.results(&[Value::Boolean(false)]);
    }
    let courier = context.unit_id(vm, args, 1)?;
    let action = bounded_integer(vm, args, 2, 0, i32::MAX)?;
    let mut state = context.state.borrow_mut();
    let Some(snapshot) = &state.snapshot else {
        return vm.results(&[Value::Boolean(false)]);
    };
    let tick = snapshot.tick;
    vm.charge_fuel(32 + 5 * (snapshot.units.len() + snapshot.players.len()) as u64)?;
    if state.own_id() != Some(hero) {
        return vm.results(&[Value::Boolean(false)]);
    }
    let courier = if state.controller_body(courier) == Some(1) {
        courier
    } else if state.workshop_layout
        && team_courier(snapshot, state.team, 0) == Some(courier)
        && let Some(own_courier) = own_living_courier(&state, snapshot)
    {
        // Legacy pre-7.23 packs pass GetCourier(0) from every seat; route strictly to this seat's own courier.
        own_courier
    } else {
        return vm.results(&[Value::Boolean(false)]);
    };
    let Some(order) = resolve_courier_order(&state, snapshot, courier, action) else {
        return vm.results(&[Value::Boolean(false)]);
    };
    state.order(vm, IssuedOrder::courier(courier, order))?;
    if action != 5 {
        let bot = state.bot_index();
        state.bots[bot].courier_command = Some((action as u8, tick));
    }
    vm.results(&[Value::Boolean(true)])
}

fn resolve_courier_order(
    state: &crate::state::State,
    snapshot: &crate::state::Snapshot,
    courier: bota_proto::EntityId,
    action: i32,
) -> Option<Order> {
    match action {
        0 => Some(Order::Move {
            target: Target::Pos(bota_core::fountain_pos(snapshot.map, state.team)),
        }),
        1 | 7 => {
            let side = if action == 1 {
                state.team
            } else {
                state.team.enemy()
            };
            let anchor = bota_core::fountain_pos(snapshot.map, side);
            let Some(shop) = snapshot
                .map
                .secret_shops
                .iter()
                .min_by_key(|shop| shop.pos.distance_squared(anchor))
            else {
                state.decline("ActionImmediate_Courier_action_unavailable");
                return None;
            };
            Some(Order::Move {
                target: Target::Pos(shop.pos),
            })
        }
        2..=6 => {
            let ability = match action {
                2 => AbilityId::RETURN_ITEMS,
                3 | 6 => AbilityId::TAKE_STASH,
                4 => AbilityId::DELIVER,
                _ => AbilityId::BURST,
            };
            let slot = state.ability_book(courier)?.iter().position(|entry| {
                entry.id == ability
                    && (ability != AbilityId::BURST
                        || (entry.level > 0 && entry.cooldown_left == 0))
            })?;
            Some(Order::Cast {
                slot: AbilitySlot(slot as u8),
                target: Target::None,
            })
        }
        _ => {
            state.decline("ActionImmediate_Courier_action_unavailable");
            None
        }
    }
}
fn shop_location(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    let team = bounded_integer(vm, args, 0, 2, 3)?;
    let shop = bounded_integer(vm, args, 1, 0, 5)?;
    let state = context.state.borrow();
    let snapshot = state
        .snapshot
        .as_ref()
        .ok_or_else(|| vm.error("a current view is required"))?;
    let position = match shop {
        0 => Some(snapshot.map.fountains[usize::from(team == 3)]),
        // Live Dota 7.42a: SHOP_SECRET (2) is the East/Dire secret shop (+4886, -1208) and
        // SHOP_SECRET2 (5) is the West/Radiant secret shop (-5080, +1948), while map_data stores
        // Radiant-side at index 0 and Dire-side at index 1.
        2 => snapshot
            .map
            .secret_shops
            .get(1)
            .or_else(|| snapshot.map.secret_shops.first())
            .map(|shop| shop.pos),
        5 => snapshot.map.secret_shops.first().map(|shop| shop.pos),
        _ => None,
    };
    let value = if let Some(position) = position {
        context.vectors.location(vm, position)?
    } else {
        context.vectors.value(vm, [0.0; 3])?
    };
    vm.results(&[value])
}
fn side_distance(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    vm.charge_fuel(super::CALL_FUEL)?;
    let state = context.state.borrow();
    if state.position(id).is_none() && !state.workshop_layout {
        return Err(vm.error("unit is no longer known"));
    }
    // An absent shop's integer distance.
    vm.results(&[Value::Number(f64::from(i32::MIN))])
}
fn courier_count(context: &ApiContext, vm: &mut Vm, _args: Args) -> Result<usize, LuaError> {
    let state = context.state.borrow();
    let snapshot = state
        .snapshot
        .as_ref()
        .ok_or_else(|| vm.error("a current view is required"))?;
    vm.charge_fuel(super::CALL_FUEL + snapshot.units.len() as u64)?;
    let count = team_courier_list(snapshot, state.team).len();
    vm.results(&[Value::Number(count as f64)])
}
fn courier(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let index = integer(vm, args, 0)?;
    let mut state = context.state.borrow_mut();
    let snapshot = state
        .snapshot
        .as_ref()
        .ok_or_else(|| vm.error("a current view is required"))?;
    vm.charge_fuel(super::CALL_FUEL + snapshot.units.len() as u64)?;
    // Live Dota 7.42a returns team couriers strictly at 0..GetNumCouriers()-1 and nil for 5..9
    // on both Radiant and Dire (player-ID lookup uses GetCourierForPlayer).
    let id = usize::try_from(index)
        .ok()
        .and_then(|at| team_courier(snapshot, state.team, at));
    let value = state.handle(vm, id)?;
    vm.results(&[value])
}

fn courier_for_player(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let player_id = integer(vm, args, 0)?;
    let mut state = context.state.borrow_mut();
    let snapshot = state
        .snapshot
        .as_ref()
        .ok_or_else(|| vm.error("a current view is required"))?;
    vm.charge_fuel(super::CALL_FUEL + snapshot.units.len() as u64 + snapshot.players.len() as u64)?;
    let id = i32::try_from(player_id).ok().and_then(|engine| {
        let owner = snapshot.players.iter().find_map(|player| {
            (player.team == state.team
                && super::players::engine_id(snapshot, player.slot) == Some(engine))
            .then_some(player.slot)
        })?;
        snapshot
            .units
            .iter()
            .find(|known| {
                known.unit.kind == UnitKind::Courier
                    && known.unit.team == state.team
                    && known.unit.owner == Some(owner)
            })
            .map(|known| known.unit.id)
    });
    let value = state.handle(vm, id)?;
    vm.results(&[value])
}

/// Own-side couriers in stable team roster slot order, including fallen bodies so indices do not shift.
fn team_courier_list(
    snapshot: &crate::state::Snapshot,
    team: bota_proto::Team,
) -> Vec<(u8, bota_proto::EntityId)> {
    let mut couriers: Vec<(u8, bota_proto::EntityId)> = snapshot
        .units
        .iter()
        .filter(|known| known.unit.kind == UnitKind::Courier && known.unit.team == team)
        .map(|known| {
            let slot_key = known.unit.owner.map_or(u8::MAX, |slot| slot.0);
            (slot_key, known.unit.id)
        })
        .collect();
    couriers.sort_unstable();
    couriers
}

fn team_courier(
    snapshot: &crate::state::Snapshot,
    team: bota_proto::Team,
    index: usize,
) -> Option<bota_proto::EntityId> {
    team_courier_list(snapshot, team)
        .get(index)
        .map(|&(_, id)| id)
}

fn own_living_courier(
    state: &crate::state::State,
    snapshot: &crate::state::Snapshot,
) -> Option<bota_proto::EntityId> {
    snapshot
        .units
        .iter()
        .find(|known| {
            known.visible
                && known.unit.hp > 0
                && known.unit.kind == UnitKind::Courier
                && known.unit.team == state.team
                && known.unit.owner == Some(state.current_slot)
                && state.controller_body(known.unit.id) == Some(1)
        })
        .map(|known| known.unit.id)
}
fn game_state(context: &ApiContext, vm: &mut Vm, _args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    let state = context.state.borrow();
    let value = if let Some(snapshot) = &state.snapshot {
        match snapshot.ended {
            Some(bota_client_core::SessionEnd::Completed) => 6,
            Some(bota_client_core::SessionEnd::Aborted) => 7,
            None => {
                if snapshot.game_tick < snapshot.horn {
                    4
                } else {
                    5
                }
            }
        }
    } else if state.selecting {
        2
    } else if state.selection_finished {
        3
    } else {
        0
    };
    vm.results(&[Value::Number(f64::from(value))])
}
fn side_item(_context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    let _key = string(vm, args, 0)?;
    vm.results(&[Value::Boolean(false)])
}
