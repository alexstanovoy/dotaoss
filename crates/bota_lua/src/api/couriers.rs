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
        team_courier_list(snapshot, state.team)
            .into_iter()
            .find_map(|(slot, id)| (slot == owner.0).then_some(id))
    });
    let value = state.handle(vm, id)?;
    vm.results(&[value])
}

fn courier_state(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    if vm.arg(args, 0) == Value::Nil {
        vm.charge_fuel(super::CALL_FUEL)?;
        return vm.results(&[Value::Number(COURIER_STATE_INIT)]);
    }
    let id = context.receiver(vm, args)?;
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel(super::CALL_FUEL + snapshot.units.len() as u64)?;
    let value = own_courier_state(&state, snapshot, id).unwrap_or_else(|| {
        if state.workshop_layout
            && (state.player(id).is_some()
                || state.unit(id).is_some_and(|u| u.kind != UnitKind::Courier))
        {
            COURIER_STATE_INIT
        } else {
            COURIER_STATE_DEAD
        }
    });
    vm.results(&[Value::Number(value)])
}

fn own_courier_state(state: &State, snapshot: &Snapshot, id: EntityId) -> Option<f64> {
    snapshot
        .units
        .iter()
        .find(|known| {
            known.visible
                && known.unit.team == state.team
                && known.unit.id == id
                && known.unit.kind == UnitKind::Courier
        })
        .map(|known| classify_courier_state(state, snapshot, known))
}

/// `COURIER_ACTION_RETURN`: the courier walks home.
const COURIER_ACTION_RETURN: i32 = 0;

/// What a script reads for no courier at all.
const COURIER_STATE_INIT: f64 = -1.0;
const COURIER_STATE_AT_BASE: f64 = 1.0;
const COURIER_STATE_DEAD: f64 = 5.0;
const COURIER_STATE_GOING_TO_SECRET_SHOP: f64 = 6.0;
const COURIER_STATE_AT_SECRET_SHOP: f64 = 7.0;

/// How long after an errand a still courier counts as under way: the view shows it walking a tick or two later.
const ERRAND_START_TICKS: u32 = 2;

fn classify_courier_state(state: &State, snapshot: &Snapshot, known: &KnownUnit) -> f64 {
    if known.unit.hp <= 0 {
        return COURIER_STATE_DEAD;
    }
    let moving = known
        .velocity
        .is_some_and(|velocity| velocity.delta != bota_proto::Vec2::from_ints(0, 0));
    // Dota changes a courier's state on the frame after the errand: the frame that orders it still reads the old one.
    let errand = known
        .unit
        .owner
        .and_then(|slot| state.seat_index(slot))
        .and_then(|seat| state.bots[seat].courier_command)
        .filter(|&(_, tick)| snapshot.tick > tick);
    let just_ordered = errand.is_some_and(|(_, tick)| snapshot.tick - tick <= ERRAND_START_TICKS);
    if matches!(errand, Some((1 | 7, _))) {
        // The whole trip reads as going to the shop, and the courier is at it from the moment it touches the shop's zone.
        let at_shop =
            bota_core::distance_from_secret_shop(snapshot.map, known.unit.pos, known.unit.bound)
                == Some(0);
        if at_shop {
            return COURIER_STATE_AT_SECRET_SHOP;
        }
        if moving || just_ordered {
            return COURIER_STATE_GOING_TO_SECRET_SHOP;
        }
    }
    // Dota 7.42a (probes 4 and 5): a courier that was never ordered reads idle at its spawn, from the first Think on;
    // it reads at base only once an errand has brought it back.
    if errand.is_some()
        && bota_core::reaches_stash(snapshot.statics.as_ref(), known.unit.pos, known.unit.bound)
        && !moving
        && !just_ordered
    {
        return COURIER_STATE_AT_BASE;
    }
    if moving || just_ordered {
        return match errand.map(|(action, _)| action) {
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
    let Some(courier) = controlled_courier(&state, snapshot, courier) else {
        return vm.results(&[Value::Boolean(false)]);
    };
    // Dota 7.42a (probes 11 and 12): a courier bound for or standing at the secret shop refuses a return and stays.
    if action == COURIER_ACTION_RETURN
        && own_courier_state(&state, snapshot, courier).is_some_and(|courier_state| {
            courier_state == COURIER_STATE_GOING_TO_SECRET_SHOP
                || courier_state == COURIER_STATE_AT_SECRET_SHOP
        })
    {
        return vm.results(&[Value::Boolean(false)]);
    }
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

/// Dota 7.42a answers false on every frame, whatever the couriers are doing, and refuses an argument.
fn courier_available(_: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    vm.charge_fuel(super::CALL_FUEL)?;
    if !args.is_empty() {
        return Err(vm.error(format!(
            "IsCourierAvailable called with {} arguments - expected 0",
            args.len()
        )));
    }
    vm.results(&[Value::Boolean(false)])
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

/// Own-side couriers in stable team roster slot order, including fallen bodies so indices do not shift: a courier
/// lying dead is no unit of the view, yet its seat names it until it stands again.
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
    let fallen: Vec<(u8, EntityId)> = snapshot
        .players
        .iter()
        .filter(|player| player.team == team)
        .filter_map(|player| Some((player.slot.0, player.courier?.0)))
        .filter(|(_, id)| couriers.iter().all(|(_, listed)| listed != id))
        .collect();
    couriers.extend(fallen);
    couriers.sort_unstable();
    couriers
}

fn team_courier(snapshot: &Snapshot, team: Team, index: usize) -> Option<EntityId> {
    team_courier_list(snapshot, team)
        .get(index)
        .map(|&(_, id)| id)
}

pub(super) fn controlled_courier(
    state: &State,
    snapshot: &Snapshot,
    courier: EntityId,
) -> Option<EntityId> {
    if state.controller_body(courier) == Some(1) {
        return Some(courier);
    }
    // Legacy pre-7.23 packs pass GetCourier(0) from every seat. They can drive their own courier.
    if state.workshop_layout && team_courier(snapshot, state.team, 0) == Some(courier) {
        return own_living_courier(state, snapshot);
    }
    None
}

fn own_living_courier(state: &State, snapshot: &Snapshot) -> Option<EntityId> {
    let slot = state.current_slot?;
    snapshot
        .units
        .iter()
        .find(|known| {
            known.visible
                && known.unit.hp > 0
                && known.unit.kind == UnitKind::Courier
                && known.unit.team == state.team
                && known.unit.owner == Some(slot)
                && state.controller_body(known.unit.id) == Some(1)
        })
        .map(|known| known.unit.id)
}
