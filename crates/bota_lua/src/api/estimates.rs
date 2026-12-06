//! Position-independent damage projections from observed stats and core spell data.

#![allow(
    clippy::float_arithmetic,
    reason = "the API projects damage over a finite fractional duration"
)]

use bota_client_core::{AbilityEvalContext, AbilityObservation, DamageCadence, OwnerUpgrades};
use bota_core::{ITEM_DEBUFF_IMMUNITY_EFFECT, UseSpec, rules};
use bota_proto::{DamageKind, EntityId, StatusFlags, UnitKind, UnitView};

use super::{
    abilities::{self, Identity},
    context::{ApiContext, register_abilities, register_unit},
    *,
};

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
    let damage = if seconds == 0.0 || target.statuses.bits & StatusFlags::INVULNERABLE != 0 {
        0.0
    } else {
        let available = available && actor.team == state.team;
        let attacks = if mask & 1 != 0 {
            attack_damage(vm, actor, target, seconds)?
        } else {
            0.0
        };
        let upgrades =
            AbilityEvalContext::from_unit(actor).with_owner(owner_upgrades(snapshot, actor));
        let (spells, mana) = spell_damage(
            AbilityObservation {
                actor,
                target,
                clock: snapshot.game_tick,
                schedule: rules::Schedule::of(snapshot.horn),
            },
            &upgrades,
            seconds,
            mask,
            available,
        );
        attacks + spells + item_damage(actor, target, seconds, mask, available, mana)
    };
    if !damage.is_finite() {
        return Err(vm.error("damage estimate is not finite"));
    }
    vm.results(&[Value::Number(
        damage.clamp(0.0, f64::from(i32::MAX)).trunc(),
    )])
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
    let upgrades = AbilityEvalContext::from_unit(&lone).with_owner(owner_upgrades(snapshot, &lone));
    let (spells, mana) = spell_damage(
        AbilityObservation {
            actor: &lone,
            target,
            clock: snapshot.game_tick,
            schedule: rules::Schedule::of(snapshot.horn),
        },
        &upgrades,
        seconds,
        mask,
        false,
    );
    let damage = spells + item_damage(&lone, target, seconds, mask, false, mana);
    if !damage.is_finite() {
        return Err(vm.error("damage estimate is not finite"));
    }
    vm.results(&[Value::Number(
        damage.clamp(0.0, f64::from(i32::MAX)).trunc(),
    )])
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

fn attack_damage(
    vm: &mut Vm,
    actor: &UnitView,
    target: &UnitView,
    seconds: f64,
) -> Result<f64, LuaError> {
    let class = bota_core::attack_class_pct(actor.kind, target.kind);
    let amount = (i64::from(actor.attack_damage.max(0)) * i64::from(class) / 100)
        .min(i64::from(i32::MAX)) as i32;
    let hit = bota_client_core::observed_physical_damage(amount, target.armor)
        .ok_or_else(|| vm.error("received attack statistics exceed projection range"))?;
    let evasion = f64::from(target.evasion.raw).clamp(0.0, 65536.0) / 65536.0;
    Ok(f64::from(hit) * (1.0 - evasion) * seconds * 1000.0 / f64::from(actor.attack_time.max(1)))
}

fn accepts(mask: i64, kind: DamageKind) -> bool {
    let bit = match kind {
        DamageKind::Physical => 1,
        DamageKind::Magical => 2,
        DamageKind::Pure => 4,
    };
    mask & bit != 0
}

fn magic_reaches(target: &UnitView) -> bool {
    // The status also covers Debuff Immunity whose effect is hidden. The received
    // resistance already includes the bonus. Couriers have innate spell immunity.
    target.statuses.bits & StatusFlags::MAGIC_IMMUNE == 0
        || target
            .effects
            .iter()
            .any(|effect| effect.id == ITEM_DEBUFF_IMMUNITY_EFFECT)
        || target.kind != UnitKind::Courier
}

fn spell_reaches(
    definition: &bota_core::AbilityDef,
    target: &UnitView,
    kind: DamageKind,
    magic_reaches: bool,
) -> bool {
    target.statuses.bits & StatusFlags::MAGIC_IMMUNE == 0
        || (kind == DamageKind::Magical && magic_reaches)
        || definition.pierces.reaches(Some(target.kind))
}

fn mitigated(amount: f64, kind: DamageKind, target: &UnitView) -> f64 {
    let reference = bota_core::mitigate(
        1_000_000,
        kind,
        target.armor,
        bota_core::magic_resist_bp(target.magic_resist),
    );
    amount * f64::from(reference) / 1_000_000.0
}

/// What the script's side is told of the upgrades and talents of the hero `actor` is: its own
/// side's consumed Shard and active Scepter, every side's learned talents.
fn owner_upgrades(snapshot: &crate::state::Snapshot, actor: &UnitView) -> OwnerUpgrades {
    actor
        .owner
        .and_then(|owner| {
            snapshot
                .players
                .iter()
                .find(|player| player.slot == owner && actor.hero == Some(player.hero))
        })
        .map_or_else(OwnerUpgrades::default, |player| {
            player.owner_upgrades(&snapshot.talents)
        })
}

fn spell_damage(
    observation: AbilityObservation<'_>,
    upgrades: &AbilityEvalContext<'_>,
    seconds: f64,
    mask: i64,
    available: bool,
) -> (f64, i32) {
    let actor = observation.actor;
    let target = observation.target;
    let mut damage = 0.0;
    let magic_reaches = magic_reaches(target);
    let mut mana = actor.mana.max(0);
    for ability in &actor.abilities {
        let (Some(level @ 1..), Some(mana_cost)) = (ability.level, ability.mana_cost) else {
            continue;
        };
        let Some(definition) = bota_core::ability_def(ability.id) else {
            continue;
        };
        if !bota_core::kind_def(target.kind).struck_by_area_spells {
            continue;
        }
        let duration = (seconds - globals::millis_f64(definition.point)).max(0.0);
        if duration == 0.0 {
            continue;
        }
        let Some(projection) = bota_client_core::ability_damage_projection_with(
            ability.id,
            level,
            duration,
            observation,
            upgrades,
        ) else {
            continue;
        };
        if !accepts(mask, projection.kind)
            || projection.cadence != DamageCadence::Attack
                && !spell_reaches(definition, target, projection.kind, magic_reaches)
        {
            continue;
        }
        if available
            && projection.cadence != DamageCadence::Attack
            && !definition.passive
            && (!super::abilities::fully_castable(
                bota_client_core::order_legality::ability_readiness(actor, ability),
            ) || !budget_readiness(actor, mana, mana_cost).is_legal())
        {
            continue;
        }
        let casts = match projection.cadence {
            DamageCadence::Cast => {
                cast_count(ability.id, level, mana_cost, duration, available, mana)
            }
            DamageCadence::Continuous => 1.0,
            DamageCadence::Attack => duration * 1000.0 / f64::from(actor.attack_time.max(1)),
        };
        if available {
            mana = mana.saturating_sub(
                (casts * f64::from(mana_cost.max(0))).min(f64::from(i32::MAX)) as i32,
            );
        }
        damage += mitigated(projection.amount * casts, projection.kind, target);
    }
    (damage, mana)
}

// Reservations are integer lower bounds, not new wire observations: a remainder of
// one from a larger pool does not acquire the wire's fractional-one ambiguity.
fn budget_readiness(
    actor: &UnitView,
    remaining: i32,
    cost: i32,
) -> bota_client_core::order_legality::Verdict {
    let reserved = actor.mana.saturating_sub(remaining).max(0);
    bota_client_core::order_legality::mana_affordability(actor.mana, reserved.saturating_add(cost))
}

fn cast_count(
    id: bota_proto::AbilityId,
    level: u8,
    mana_cost: i32,
    duration: f64,
    available: bool,
    mana: i32,
) -> f64 {
    let cooldown =
        f64::from(bota_core::ability_cooldown(id, level)) / f64::from(rules::TICKS_PER_SECOND);
    let casts = if cooldown > 0.0 {
        1.0 + (duration / cooldown).floor()
    } else {
        1.0
    };
    if available && mana_cost > 0 {
        casts.min(f64::from(mana / mana_cost))
    } else {
        casts
    }
}

fn item_damage(
    actor: &UnitView,
    target: &UnitView,
    seconds: f64,
    mask: i64,
    available: bool,
    mut mana: i32,
) -> f64 {
    if !accepts(mask, DamageKind::Magical)
        || !magic_reaches(target)
        || !bota_core::kind_def(target.kind).struck_by_area_spells
    {
        return 0.0;
    }
    actor
        .items
        .iter()
        .take(bota_proto::limits::INVENTORY_SLOTS)
        .enumerate()
        .filter_map(|(slot, item)| {
            let item = item.as_ref()?;
            if available
                && (!super::abilities::fully_castable(
                    bota_client_core::order_legality::item_readiness(
                        actor,
                        bota_proto::ItemSlot(slot as u8),
                        item,
                    ),
                ) || !budget_readiness(actor, mana, item.mana_cost).is_legal())
            {
                return None;
            }
            let definition = bota_core::item_def(item.id)?;
            let UseSpec::Grenade(grenade) = definition.effect else {
                return None;
            };
            let duration = seconds - globals::millis_f64(definition.point);
            if duration <= 0.0 || item.charges == Some(0) {
                return None;
            }
            if available {
                mana = mana.saturating_sub(item.mana_cost.max(0));
            }
            let burn = duration.min(globals::seconds(grenade.debuff_ticks)).floor();
            Some(mitigated(
                f64::from(grenade.impact_damage) + f64::from(grenade.damage_per_second) * burn,
                DamageKind::Magical,
                target,
            ))
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support as support;
    use bota_proto::AbilityId;

    fn project(id: AbilityId, kind: bota_proto::UnitKind, immune: bool) -> f64 {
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
        let (_, sessions) = support::local(&[bota_proto::Team::Radiant, bota_proto::Team::Dire]);
        let mut target = sessions[0].own_hero().unwrap().clone();
        let definition = bota_core::ability_def(AbilityId::RAZE_NEAR).unwrap();
        target.statuses.bits = StatusFlags::MAGIC_IMMUNE;
        target.effects.push(bota_proto::EffectView {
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
        target.magic_resist = bota_proto::Fixed::from_ratio(6000, rules::NOMINAL_BP);
        assert!((mitigated(100.0, DamageKind::Magical, &target) - 40.0).abs() < 1e-3);
    }

    #[test]
    fn observed_debuff_immunity_without_an_effect_still_allows_magic_damage() {
        let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
        let mut target = sessions[0].own_hero().unwrap().clone();
        let definition = bota_core::ability_def(AbilityId::RAZE_NEAR).unwrap();
        target.statuses.bits = StatusFlags::MAGIC_IMMUNE;
        target.effects.clear();
        target.magic_resist = bota_proto::Fixed::from_ratio(6000, rules::NOMINAL_BP);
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
        let through_immunity = project(AbilityId::DISMEMBER, bota_proto::UnitKind::Hero, true);
        assert!(through_immunity > 0.0);
        assert_eq!(
            through_immunity,
            project(AbilityId::DISMEMBER, bota_proto::UnitKind::Hero, false),
            "Dismember pierces debuff immunity"
        );
    }

    #[test]
    fn hook_estimates_exclude_couriers() {
        assert_eq!(
            project(AbilityId::MEAT_HOOK, bota_proto::UnitKind::Courier, true),
            0.0
        );
        // 7.42a COUR-14: Couriers are ancient and excluded from area/hook spell hits.
        assert_eq!(
            project(AbilityId::MEAT_HOOK, bota_proto::UnitKind::Courier, false),
            0.0
        );
    }
}
