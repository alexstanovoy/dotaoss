//! Damage queries on Workshop handles.
use super::{
    abilities::{self, Identity},
    context::{ApiContext, register_abilities, register_unit},
    *,
};
use dotaoss_proto::{EntityId, StatusFlags, UnitView};

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_unit(lua, context, "GetEstimatedDamageToTarget", estimate)?;
    register_abilities(
        lua,
        context,
        &[("GetEstimatedDamageToTarget", ability_estimate)],
    )
}

fn estimate(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let actor_id = context.receiver(vm, args)?;
    let target_id = super::null_handles::unit_or_null(context, vm, args, 2)?;
    let available = globals::boolean(vm, args, 1)?;
    let seconds = vector::number(vm, args, 3)?.max(0.0);
    let mask = super::globals::integer(vm, args, 4)?;
    // A null target takes no damage.
    let Some(target_id) = target_id else {
        return vm.results(&[Value::Number(0.0)]);
    };
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel((4 * (snapshot.units.len() + snapshot.players.len())) as u64)?;
    let actor = estimate_body(&state, vm, actor_id)?;
    let target = estimate_body(&state, vm, target_id)?;
    let Some((actor, target)) = actor.zip(target) else {
        state.decline("GetEstimatedDamageToTarget_unit_not_seen");
        return vm.results(&[Value::Number(0.0)]);
    };
    vm.charge_fuel(
        32 + (actor.abilities.len() + actor.items.len() + actor.effects.len()) as u64 * 16
            + actor.abilities.len() as u64 * actor.effects.len() as u64 * 2
            + 2 * target.effects.len() as u64,
    )?;
    let damage = dotaoss_bot_sdk::estimate::damage_to(
        snapshot, actor, target, seconds, mask, available, true,
    )
    .map_err(|error| vm.error(error))?;
    vm.results(&[Value::Number(f64::from(damage))])
}

/// What this one ability or item would do to the target over the time, as its unit's whole estimate counts
/// it: `ability:GetEstimatedDamageToTarget(target, seconds, damageTypes)`. A null target takes none (Dota's own
/// server crashes on one).
fn ability_estimate(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let target_id = super::null_handles::unit_or_null(context, vm, args, 1)?;
    let seconds = vector::number(vm, args, 2)?.max(0.0);
    let mask = super::globals::integer(vm, args, 3)?;
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel(
        32 + (4 * (snapshot.units.len() + snapshot.players.len())) as u64
            + crate::state::HANDLE_FUEL,
    )?;
    let identity = abilities::identity(&state, vm.arg(args, 0))
        .ok_or_else(|| vm.arg_error(args, 0, "ability or item handle expected"))?;
    let none = |vm: &mut Vm| vm.results(&[Value::Number(0.0)]);
    let Some(target_id) = target_id else {
        return none(vm);
    };
    let actor = estimate_body(&state, vm, identity.owner())?;
    let target = estimate_body(&state, vm, target_id)?;
    let Some((actor, target)) = actor.zip(target) else {
        state.decline("GetEstimatedDamageToTarget_unit_not_seen");
        return none(vm);
    };
    if seconds == 0.0 || target.statuses.bits & StatusFlags::INVULNERABLE != 0 {
        return none(vm);
    }
    let mut lone = actor.clone();
    lone.abilities.clear();
    lone.items.clear();
    match identity {
        Identity::Ability { id, .. } => {
            let Some(view) = actor.abilities.iter().find(|view| view.id == id) else {
                return none(vm);
            };
            lone.abilities.push(*view);
        }
        Identity::Item { slot, id, .. } => {
            let Some(item) = state
                .item(identity.owner(), slot)
                .filter(|item| item.id == id)
            else {
                return none(vm);
            };
            lone.items.push(Some(item));
        }
        _ => return none(vm),
    }
    vm.charge_fuel(
        32 + (lone.abilities.len() + lone.items.len() + lone.effects.len()) as u64 * 16
            + 2 * target.effects.len() as u64,
    )?;
    let damage =
        dotaoss_bot_sdk::estimate::damage_to(snapshot, &lone, target, seconds, mask, false, false)
            .map_err(|error| vm.error(error))?;
    vm.results(&[Value::Number(f64::from(damage))])
}

fn estimate_body<'a>(
    state: &'a State,
    vm: &mut Vm,
    id: EntityId,
) -> Result<Option<&'a UnitView>, LuaError> {
    if state.askable(id) {
        return Ok(state.unit(id));
    }
    state.or_stale_unit(vm, state.tracked(id).then_some(None), None)
}
