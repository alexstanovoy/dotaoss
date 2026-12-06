use super::{COMMAND_RETRY_TICKS, is_blocked, supported};
use crate::{api::Shared, state::NativeCourierCommand};
use bota_client_core::IssuedOrder;
use bota_proto::{AbilityId, AbilitySlot, Fixed, Order, Target, UnitKind};
use luagee::{LuaError, Vm};

pub(super) fn run(vm: &mut Vm, shared: &Shared) -> Result<usize, LuaError> {
    let mut state = shared.borrow_mut();
    let workshop = super::workshop_full_map(&state);
    let Some(snapshot) = state
        .snapshot
        .as_ref()
        .filter(|snapshot| workshop || supported(snapshot))
    else {
        return Ok(0);
    };
    vm.charge_fuel(16 + snapshot.units.len() as u64 * 4)?;
    let Some(slot) = state.current_slot else {
        return Ok(0);
    };
    let Some(player) = snapshot.players.iter().find(|player| player.slot == slot) else {
        return Ok(0);
    };
    let Some(courier_known) = snapshot
        .units
        .iter()
        .filter(|known| {
            known.visible
                && known.unit.hp > 0
                && known.unit.kind == UnitKind::Courier
                && known.unit.team == state.team
                && known.unit.owner == Some(slot)
        })
        .min_by_key(|known| known.unit.id)
    else {
        let index = state.bot_index();
        state.bots[index].native_courier = None;
        return Ok(0);
    };
    let courier = &courier_known.unit;
    if is_blocked(courier) {
        return Ok(0);
    }
    if state
        .orders
        .iter()
        .any(|order| order.unit == Some(courier.id))
    {
        return Ok(0);
    }
    let hero = player
        .unit
        .and_then(|id| state.unit(id))
        .filter(|unit| unit.hp > 0 && player.respawn_left == 0);
    let space = hero.is_some_and(|unit| unit.items.iter().any(Option::is_none));
    let carrying = courier.items.iter().any(Option::is_some);
    let stash = player
        .stash
        .as_ref()
        .is_some_and(|items| items.iter().any(Option::is_some));
    let stash_space = player
        .stash
        .as_ref()
        .is_some_and(|items| items.iter().any(Option::is_none));
    let home = bota_core::fountain_pos(snapshot.map, state.team);
    let home_range = Fixed::from_int(bota_core::rules::COURIER_STASH_RANGE);
    let fountain_range = Fixed::from_int(bota_core::rules::fountain_heal_radius(state.team));
    let at_home = courier.pos.within(home, home_range)
        || (courier.pos.within(home, fountain_range)
            && bota_core::reaches_stash(snapshot.statics.as_ref(), courier.pos, courier.bound));
    if at_home
        && ((!carrying && (!stash || !space || hero.is_none()))
            || (carrying && (!space || hero.is_none()) && !stash_space))
    {
        let index = state.bot_index();
        state.bots[index].native_courier = None;
        return Ok(0);
    }
    let action = if hero.is_none() || !space {
        AbilityId::RETURN_ITEMS
    } else if carrying {
        AbilityId::DELIVER
    } else if stash {
        AbilityId::TAKE_STASH
    } else {
        AbilityId::RETURN_ITEMS
    };
    let index = state.bot_index();
    let prior = state.bots[index].native_courier;
    let moving = courier_known
        .velocity
        .is_some_and(|velocity| velocity.delta != bota_proto::Vec2::from_ints(0, 0));
    // A bounded lease also recovers after a death/respawn wholly between received snapshots,
    // while avoiding redundant casts whenever the courier is already actively moving on the order.
    let fresh = prior.is_some_and(|command| {
        command.unit == courier.id
            && command.ability == action
            && (snapshot.tick.saturating_sub(command.issued_at) < COMMAND_RETRY_TICKS || moving)
    });
    let ready = |id| {
        courier
            .abilities
            .iter()
            .enumerate()
            .find(|(_, ability)| {
                ability.id == id
                    && ability.level.is_some_and(|level| level > 0)
                    && ability.cooldown_left == 0
                    && ability.mana_cost.unwrap_or(i32::MAX).max(0) <= courier.mana
            })
            .and_then(|(slot, _)| u8::try_from(slot).ok())
            .map(|slot| Order::Cast {
                slot: AbilitySlot(slot),
                target: Target::None,
            })
    };
    let primary = if fresh { None } else { ready(action) };
    if !fresh && primary.is_none() {
        return Ok(0);
    }
    let threatened = snapshot.units.iter().any(|known| {
        known.visible
            && known.unit.team != state.team
            && known.unit.kind == UnitKind::Hero
            && known.unit.hp > 0
            && courier.pos.within(known.unit.pos, Fixed::from_int(1000))
    });
    let travelling = if action == AbilityId::DELIVER {
        hero.is_some_and(|hero| {
            !courier.pos.within(
                hero.pos,
                Fixed::from_int(bota_core::rules::COURIER_HANDOFF_RANGE),
            )
        })
    } else {
        !at_home
    };
    let boost = if travelling {
        ready(AbilityId::BURST)
    } else {
        None
    };
    let shield = if threatened {
        ready(AbilityId::SHIELD)
    } else {
        None
    };
    let unit = courier.id;
    let issued_at = if primary.is_some() {
        snapshot.tick
    } else {
        prior.map_or(snapshot.tick, |command| command.issued_at)
    };
    let command = NativeCourierCommand {
        unit,
        ability: action,
        issued_at,
    };
    for order in [primary, boost, shield].into_iter().flatten() {
        state.order(vm, IssuedOrder::courier(unit, order))?;
    }
    state.bots[index].native_courier = Some(command);
    Ok(0)
}
