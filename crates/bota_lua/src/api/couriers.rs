//! Team courier roster, state, value, and immediate courier commands.

use bota_client_core::IssuedOrder;
use bota_proto::{AbilityId, AbilitySlot, EffectId, EntityId, Order, Target, Team, UnitKind};
use luagee::{Args, Lua, LuaError, Value, Vm};

use super::{
    context::{ApiContext, register_globals, register_units},
    globals::{bounded_integer, integer},
    players, unit_reads,
};
use crate::{
    BindingError,
    state::{KnownUnit, Snapshot, State},
};

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_globals(
        lua,
        context,
        &[
            ("GetNumCouriers", courier_count),
            ("GetCourier", courier),
            ("GetCourierForPlayer", courier_for_player),
            ("GetCourierState", courier_state),
        ],
    )?;
    register_units(
        lua,
        context,
        &[
            ("ActionImmediate_Courier", courier_action),
            ("GetCourierValue", courier_value),
        ],
    )
}

pub(super) fn install_workshop_extensions(
    lua: &mut Lua,
    context: &ApiContext,
) -> Result<(), BindingError> {
    register_globals(
        lua,
        context,
        &[
            ("IsCourierAvailable", courier_available),
            ("IsFlyingCourier", flying_courier),
        ],
    )
}

fn courier_count(context: &ApiContext, vm: &mut Vm, _args: Args) -> Result<usize, LuaError> {
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel(super::CALL_FUEL + snapshot.units.len() as u64)?;
    let count = team_courier_list(snapshot, state.team).len();
    vm.results(&[Value::Number(count as f64)])
}

fn courier(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let index = integer(vm, args, 0)?;
    let mut state = context.state.borrow_mut();
    let snapshot = state.snapshot(vm)?;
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
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel(super::CALL_FUEL + snapshot.units.len() as u64 + snapshot.players.len() as u64)?;
    let id = i32::try_from(player_id).ok().and_then(|engine| {
        let owner = snapshot.players.iter().find_map(|player| {
            (player.team == state.team && players::engine_id(snapshot, player.slot) == Some(engine))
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

fn courier_state(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    if vm.arg(args, 0) == Value::Nil {
        vm.charge_fuel(super::CALL_FUEL)?;
        return vm.results(&[Value::Number(5.0)]);
    }
    let id = context.receiver(vm, args)?;
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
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

fn classify_courier_state(state: &State, snapshot: &Snapshot, known: &KnownUnit) -> f64 {
    if known.unit.hp <= 0 {
        return 5.0;
    }
    let moving = known
        .velocity
        .is_some_and(|velocity| velocity.delta != bota_proto::Vec2::from_ints(0, 0));
    let cmd = known
        .unit
        .owner
        .and_then(|slot| state.seat_index(slot))
        .and_then(|seat| state.bots[seat].courier_command);
    let just_ordered = cmd.is_some_and(|(_, tick)| snapshot.tick.saturating_sub(tick) <= 2);
    let at_secret =
        snapshot.map.secret_shops.iter().any(|shop| {
            bota_core::shop_zone_touches(shop.corners, known.unit.pos, known.unit.bound)
        });
    if at_secret && !moving && !just_ordered {
        return 7.0;
    }
    if bota_core::reaches_stash(snapshot.statics.as_ref(), known.unit.pos, known.unit.bound)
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

fn courier_value(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel(super::CALL_FUEL + (snapshot.units.len() + snapshot.players.len()) as u64)?;
    let player = state.player(id).filter(|player| player.team == state.team);
    vm.charge_fuel(snapshot.units.len() as u64)?;
    let items = snapshot
        .units
        .iter()
        .find(|known| {
            known.visible
                && known.unit.kind == UnitKind::Courier
                && (known.unit.id == id
                    || player.is_some_and(|player| {
                        known.unit.owner == Some(player.slot) && known.unit.team == player.team
                    }))
        })
        .map_or(&[][..], |known| &known.unit.items);
    let value = unit_reads::item_value(vm, items)?;
    vm.results(&[Value::Number(f64::from(value))])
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
    state: &State,
    snapshot: &Snapshot,
    courier: EntityId,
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
                        || (entry.level.is_some_and(|level| level > 0) && entry.cooldown_left == 0))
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

fn courier_available(context: &ApiContext, vm: &mut Vm, _: Args) -> Result<usize, LuaError> {
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel(super::CALL_FUEL + snapshot.units.len() as u64)?;
    let available = snapshot.units.iter().any(|known| {
        known.visible
            && known.unit.kind == UnitKind::Courier
            && known.unit.team == state.team
            && known.unit.hp > 0
    });
    vm.results(&[Value::Boolean(available)])
}

fn flying_courier(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    if vm.arg(args, 0) == Value::Nil {
        vm.charge_fuel(super::CALL_FUEL)?;
        return vm.results(&[Value::Boolean(false)]);
    }
    let id = context.receiver(vm, args)?;
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel(super::CALL_FUEL + snapshot.units.len() as u64)?;
    let flying = snapshot
        .units
        .iter()
        .find(|known| {
            known.visible
                && known.unit.id == id
                && known.unit.kind == UnitKind::Courier
                && known.unit.team == state.team
                && known.unit.hp > 0
        })
        .is_some_and(|known| {
            known.unit.level >= bota_core::rules::COURIER_FLYING_LEVEL
                || known
                    .unit
                    .effects
                    .iter()
                    .any(|effect| effect.id == EffectId(63))
        });
    vm.results(&[Value::Boolean(flying)])
}

/// Own-side couriers in stable team roster slot order, including fallen bodies so indices do not shift.
fn team_courier_list(snapshot: &Snapshot, team: Team) -> Vec<(u8, EntityId)> {
    let mut couriers: Vec<(u8, EntityId)> = snapshot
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

fn team_courier(snapshot: &Snapshot, team: Team, index: usize) -> Option<EntityId> {
    team_courier_list(snapshot, team)
        .get(index)
        .map(|&(_, id)| id)
}

fn own_living_courier(state: &State, snapshot: &Snapshot) -> Option<EntityId> {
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
