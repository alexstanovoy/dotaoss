//! Buyback queries and the buyback action, from what the bot's own side is told.

use dotaoss_client_sdk::IssuedOrder;
use dotaoss_proto::{BuybackView, EntityId, SeatOrder};

use super::{
    CALL_FUEL,
    context::{ApiContext, register_units},
    globals::seconds,
    *,
};
use crate::state::State;

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_units(
        lua,
        context,
        &[
            ("GetBuybackCooldown", cooldown),
            ("GetBuybackCost", cost),
            ("HasBuyback", has),
            ("ActionImmediate_Buyback", buy_back),
        ],
    )
}

/// What a teammate hero's seat tells of its buyback, with the gold it holds after this turn's
/// purchases and whether it may buy back by everything told. Nothing for any other unit: the
/// other side's buyback is never received.
struct Told {
    buyback: BuybackView,
    cost: i32,
    gold: i32,
    tick: u32,
    may: bool,
}

fn told(state: &State, vm: &mut Vm, unit: EntityId) -> Result<Option<Told>, LuaError> {
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel(CALL_FUEL + snapshot.players.len() as u64)?;
    let Some(player) = snapshot
        .players
        .iter()
        .find(|player| player.unit == Some(unit) && player.team == snapshot.team)
    else {
        return Ok(None);
    };
    let (Some(buyback), Some(held), Some(net_worth)) =
        (player.buyback, player.gold, player.net_worth)
    else {
        return Ok(None);
    };
    let cost = dotaoss_core::buyback_cost(net_worth);
    let gold = state
        .purchases
        .as_ref()
        .and_then(|projection| projection.gold(player.slot))
        .unwrap_or(held);
    let reincarnating = player.kit.as_ref().is_some_and(|kit| kit.reincarnating);
    let may = dotaoss_core::buyback_refusal(
        player.respawn_left > 0,
        gold,
        cost,
        snapshot.tick,
        buyback.ready_at.index(),
        reincarnating,
    )
    .is_ok();
    Ok(Some(Told {
        buyback,
        cost,
        gold,
        tick: snapshot.tick,
        may,
    }))
}

/// The game time buyback is available from, as the engine's own getter answers: a time, not
/// the seconds left, and -1 for a unit that is no teammate hero.
fn cooldown(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let unit = context.receiver(vm, args)?;
    let told = told(&context.state.borrow(), vm, unit)?;
    vm.results(&[Value::Number(
        told.map_or(-1.0, |told| seconds(told.buyback.ready_at.index())),
    )])
}

fn cost(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let unit = context.receiver(vm, args)?;
    let told = told(&context.state.borrow(), vm, unit)?;
    vm.results(&[Value::Number(
        told.map_or(-1.0, |told| f64::from(told.cost)),
    )])
}

/// Whether the cooldown has ended and the seat can cover the cost.
/// It asks neither whether the hero lies dead nor whether it is reincarnating.
fn has(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let unit = context.receiver(vm, args)?;
    let told = told(&context.state.borrow(), vm, unit)?;
    vm.results(&[Value::Boolean(told.is_some_and(|told| {
        told.buyback.ready_at.index() <= told.tick && told.gold >= told.cost
    }))])
}

/// Buys the active bot's dead hero back when everything told allows it, and does nothing
/// otherwise, as the engine's buyback checks silently.
fn buy_back(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let unit = context.receiver(vm, args)?;
    let mut state = context.state.borrow_mut();
    state.require_own(vm, unit)?;
    let asked = state
        .orders
        .iter()
        .any(|issued| issued.as_seat() == Some(&SeatOrder::Buyback));
    if told(&state, vm, unit)?.is_some_and(|told| told.may) && !asked {
        state.order(vm, IssuedOrder::seat(SeatOrder::Buyback))?;
    }
    Ok(0)
}
