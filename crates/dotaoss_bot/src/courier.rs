use super::{Budget, NativeCourierCommand, Seat};
use super::{COMMAND_RETRY_TICKS, is_blocked, supported};
use dotaoss_client_sdk::IssuedOrder;
use dotaoss_proto::{AbilityId, AbilitySlot, Fixed, Order, Target, UnitKind};

pub fn run<B: Budget>(meter: &mut B, state: &mut Seat<'_>) -> Result<(), B::Error> {
    let workshop = super::workshop_full_map(state);
    let Some(snapshot) = state
        .snapshot
        .filter(|snapshot| workshop || supported(snapshot))
    else {
        return Ok(());
    };
    meter.charge(16 + snapshot.units.len() as u64 * 4)?;
    let Some(slot) = state.current_slot else {
        return Ok(());
    };
    let Some(player) = snapshot.players.iter().find(|player| player.slot == slot) else {
        return Ok(());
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
        state.bot.native_courier = None;
        return Ok(());
    };
    let courier = &courier_known.unit;
    if is_blocked(courier) {
        return Ok(());
    }
    if state
        .orders
        .iter()
        .any(|order| order.unit_selector() == Some(courier.id))
    {
        return Ok(());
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
    let home = dotaoss_core::fountain_pos(snapshot.map, state.team);
    let home_range = Fixed::from_int(dotaoss_core::rules::COURIER_STASH_RANGE);
    let fountain_range = Fixed::from_int(dotaoss_core::rules::fountain_heal_radius(state.team));
    let at_home = courier.pos.within(home, home_range)
        || (courier.pos.within(home, fountain_range)
            && dotaoss_core::reaches_stash(snapshot.statics.as_ref(), courier.pos, courier.bound));
    if at_home
        && ((!carrying && (!stash || !space || hero.is_none()))
            || (carrying && (!space || hero.is_none()) && !stash_space))
    {
        state.bot.native_courier = None;
        return Ok(());
    }
    let action = if hero.is_none() || !space {
        AbilityId::COURIER_RETURN_STASH
    } else if carrying {
        AbilityId::DELIVER
    } else if stash {
        AbilityId::TAKE_STASH
    } else {
        AbilityId::COURIER_RETURN_STASH
    };
    let prior = state.bot.native_courier;
    let moving = courier_known
        .velocity
        .is_some_and(|velocity| velocity.delta != dotaoss_proto::Vec2::from_ints(0, 0));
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
                    && ability.cooldown_left().is_zero()
                    && ability.mana_cost().unwrap_or(i32::MAX).max(0) <= courier.mana
            })
            .and_then(|(slot, _)| u8::try_from(slot).ok().and_then(AbilitySlot::new))
            .map(|slot| Order::Cast {
                slot,
                target: Target::None,
            })
    };
    let primary = if fresh { None } else { ready(action) };
    if !fresh && primary.is_none() {
        return Ok(());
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
                Fixed::from_int(dotaoss_core::rules::COURIER_HANDOFF_RANGE),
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
        state.order(meter, IssuedOrder::courier(unit, order))?;
    }
    state.bot.native_courier = Some(command);
    Ok(())
}
