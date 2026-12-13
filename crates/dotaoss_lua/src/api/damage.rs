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
    let damage =
        dotaoss_bot::estimate::damage_to(snapshot, actor, target, seconds, mask, available, true)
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
        dotaoss_bot::estimate::damage_to(snapshot, &lone, target, seconds, mask, false, false)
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

#[cfg(test)]
mod tests {
    #![allow(clippy::float_arithmetic, reason = "fractional mitigation")]
    use super::*;
    use crate::test_support as support;
    use dotaoss_bot::estimate::{magic_reaches, mitigated, spell_damage, spell_reaches};
    use dotaoss_client::{AbilityEvalContext, AbilityObservation};
    use dotaoss_core::{ITEM_DEBUFF_IMMUNITY_EFFECT, rules};
    use dotaoss_proto::AbilityId;
    use dotaoss_proto::DamageKind;

    fn project(id: AbilityId, kind: dotaoss_proto::UnitKind, immune: bool) -> f64 {
        let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
        let mut actor = sessions[0].own_hero().expect("hero").clone();
        let mut ability = actor.abilities[0];
        ability.id = id;
        ability.level = Some(1);
        ability.cooldown_left = 0;
        actor.abilities = vec![ability];
        let mut target = actor.clone();
        target.kind = kind;
        target.statuses.bits = if immune { StatusFlags::MAGIC_IMMUNE } else { 0 };
        spell_damage(
            AbilityObservation {
                actor: &actor,
                target: &target,
                clock: 0,
                schedule: rules::Schedule::of(0),
            },
            &AbilityEvalContext::from_unit(&actor),
            3.0,
            7,
            false,
        )
        .0
    }

    #[test]
    fn nonpiercing_magic_estimates_use_avatar_resistance_without_applying_it_twice() {
        let (_, sessions) =
            support::local(&[dotaoss_proto::Team::Radiant, dotaoss_proto::Team::Dire]);
        let mut target = sessions[0].own_hero().unwrap().clone();
        let definition = dotaoss_core::ability_def(AbilityId::RAZE_NEAR).unwrap();
        target.statuses.bits = StatusFlags::MAGIC_IMMUNE;
        target.effects.push(dotaoss_proto::EffectView {
            effective_controls: 0,
            id: ITEM_DEBUFF_IMMUNITY_EFFECT,
            ticks_left: None,
            stacks: None,
            caster: None,
            inflictor: None,
            ticks_total: None,
        });
        assert!(spell_reaches(
            definition,
            &target,
            DamageKind::Magical,
            magic_reaches(&target)
        ));
        target.magic_resist = dotaoss_proto::Fixed::from_ratio(6000, rules::NOMINAL_BP);
        assert!((mitigated(100.0, DamageKind::Magical, &target) - 40.0).abs() < 1e-3);
    }

    #[test]
    fn observed_debuff_immunity_without_an_effect_still_allows_magic_damage() {
        let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
        let mut target = sessions[0].own_hero().unwrap().clone();
        let definition = dotaoss_core::ability_def(AbilityId::RAZE_NEAR).unwrap();
        target.statuses.bits = StatusFlags::MAGIC_IMMUNE;
        target.effects.clear();
        target.magic_resist = dotaoss_proto::Fixed::from_ratio(6000, rules::NOMINAL_BP);
        assert!(spell_reaches(
            definition,
            &target,
            DamageKind::Magical,
            magic_reaches(&target)
        ));
        assert!(!spell_reaches(
            definition,
            &target,
            DamageKind::Pure,
            magic_reaches(&target)
        ));
        assert!((mitigated(100.0, DamageKind::Magical, &target) - 40.0).abs() < 1e-3);
    }

    #[test]
    fn dismember_estimates_piercing_damage_through_magic_immunity() {
        let through_immunity = project(AbilityId::DISMEMBER, dotaoss_proto::UnitKind::Hero, true);
        assert!(through_immunity > 0.0);
        assert_eq!(
            through_immunity,
            project(AbilityId::DISMEMBER, dotaoss_proto::UnitKind::Hero, false),
            "Dismember pierces debuff immunity"
        );
    }

    #[test]
    fn hook_estimates_exclude_couriers() {
        assert_eq!(
            project(AbilityId::MEAT_HOOK, dotaoss_proto::UnitKind::Courier, true),
            0.0
        );
        // 7.42a COUR-14: Couriers are ancient and excluded from area/hook spell hits.
        assert_eq!(
            project(
                AbilityId::MEAT_HOOK,
                dotaoss_proto::UnitKind::Courier,
                false
            ),
            0.0
        );
    }
}
