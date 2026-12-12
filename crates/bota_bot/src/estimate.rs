//! Position-independent damage projections from observed stats and core spell data.

#![allow(
    clippy::float_arithmetic,
    reason = "the API projects damage over a finite fractional duration"
)]

use bota_client_core::{AbilityEvalContext, AbilityObservation, DamageCadence, OwnerUpgrades};
use bota_core::{ITEM_DEBUFF_IMMUNITY_EFFECT, UseSpec, rules};
use bota_proto::{DamageKind, StatusFlags, UnitKind, UnitView};

use crate::memory::Snapshot;
pub use crate::tactics::effective_hp;
use bota_client_core::order_legality::{UnknownReason, Verdict};

// This targetless boolean is a readiness hint. Unexposed body controls do not
// permanently disable every handle capable of such a control; unproven resource
// budgets, unlike body controls, cannot establish that an ability is fully ready.
pub fn fully_castable(verdict: Verdict) -> bool {
    matches!(
        verdict,
        Verdict::Legal | Verdict::Unknown(UnknownReason::HiddenState | UnknownReason::RootState)
    )
}

/// Workshop damage over a finite duration, after mitigation and shared mana reservations.
/// A single ability or item passes a kit filtered to that source and excludes plain attacks.
pub fn damage_to(
    snapshot: &Snapshot, actor: &UnitView, target: &UnitView, seconds: f64,
    mask: i64, available: bool, attacks: bool,
) -> Result<i32, &'static str> {
    let damage = if seconds == 0.0 || target.statuses.bits & StatusFlags::INVULNERABLE != 0 {
        0.0
    } else {
        let available = available && actor.team == snapshot.team;
        let attacks = if attacks && mask & 1 != 0 {
            attack_damage( actor, target, seconds)?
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
        return Err("damage estimate is not finite");
    }
    Ok(damage.clamp(0.0, f64::from(i32::MAX)) as i32)
}

fn attack_damage(
    actor: &UnitView,
    target: &UnitView,
    seconds: f64,
) -> Result<f64, &'static str> {
    let class = bota_core::attack_class_pct(actor.kind, target.kind);
    let amount = (i64::from(actor.attack_damage.max(0)) * i64::from(class) / 100)
        .min(i64::from(i32::MAX)) as i32;
    let hit = bota_client_core::observed_physical_damage(amount, target.armor)
        .ok_or("received attack statistics exceed projection range")?;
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

pub fn magic_reaches(target: &UnitView) -> bool {
    // The status also covers Debuff Immunity whose effect is hidden. The received
    // resistance already includes the bonus. Couriers have innate spell immunity.
    target.statuses.bits & StatusFlags::MAGIC_IMMUNE == 0
        || target
            .effects
            .iter()
            .any(|effect| effect.id == ITEM_DEBUFF_IMMUNITY_EFFECT)
        || target.kind != UnitKind::Courier
}

pub fn spell_reaches(
    definition: &bota_core::AbilityDef,
    target: &UnitView,
    kind: DamageKind,
    magic_reaches: bool,
) -> bool {
    target.statuses.bits & StatusFlags::MAGIC_IMMUNE == 0
        || (kind == DamageKind::Magical && magic_reaches)
        || definition.pierces.reaches(Some(target.kind))
}

pub fn mitigated(amount: f64, kind: DamageKind, target: &UnitView) -> f64 {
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
fn owner_upgrades(snapshot: &Snapshot, actor: &UnitView) -> OwnerUpgrades {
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

pub fn spell_damage(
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
        let duration = (seconds - (f64::from(definition.point) / 1000.0)).max(0.0);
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
            && (!fully_castable(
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
                && (!fully_castable(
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
            let duration = seconds - (f64::from(definition.point) / 1000.0);
            if duration <= 0.0 || item.charges == Some(0) {
                return None;
            }
            if available {
                mana = mana.saturating_sub(item.mana_cost.max(0));
            }
            let burn = duration.min(f64::from(grenade.debuff_ticks) / f64::from(rules::TICKS_PER_SECOND)).floor();
            Some(mitigated(
                f64::from(grenade.impact_damage) + f64::from(grenade.damage_per_second) * burn,
                DamageKind::Magical,
                target,
            ))
        })
        .sum()
}
