//! Shared bounds for projected [`dotaoss_proto::ForcedView`] states.
//!
//! Both the server's forced-movement producers and the client session validator
//! read their heights and disable requirements from here.

use dotaoss_proto::{AbilityId, EffectId, Fixed, ForcedPhase, Vec2};

use crate::{Act, NeutralAbility, Spell, clamp_to_map, heroes, isqrt64, rules};

/// Peak visual arc height for Eul's Scepter / Wind Waker Cyclone.
pub const CYCLONE_FORCED_HEIGHT: i32 = 250;
/// Peak visual arc height for Slark Pounce.
pub const POUNCE_FORCED_HEIGHT: i32 = 125;
/// Peak visual arc height for Crystal Maiden Crystal Clone hop.
pub const CRYSTAL_CLONE_FORCED_HEIGHT: i32 = 50;
/// Peak visual arc height for Marci Dispose and Rebound arcs.
pub const MARCI_FORCED_HEIGHT: i32 = 250;
/// Peak visual arc height for Monkey King leap arcs.
pub const MONKEY_KING_LEAP_HEIGHT: i32 = 192;
const fn max_rank_int(value: &crate::AbilityValue) -> i32 {
    let mut best = 0;
    let mut i = 0;
    while i < value.levels.len() {
        let v = value.levels[i].int();
        if v > best {
            best = v;
        }
        i += 1;
    }
    best
}

/// Peak knockback arc height for Batrider Flamebreak, from imported ability data.
pub const FLAMEBREAK_KNOCKBACK_HEIGHT: i32 =
    max_rank_int(heroes::batrider::data::BATRIDER_FLAMEBREAK.value("knockback_height"));
/// Peak knockback arc height for Ringmaster Wheel of Wonder, from imported ability data.
pub const WHEEL_OF_WONDER_KNOCKBACK_HEIGHT: i32 =
    max_rank_int(heroes::ringmaster::data::RINGMASTER_WHEEL.value("knockback_height"));

const _: () = {
    let fb = heroes::batrider::data::BATRIDER_FLAMEBREAK.value("knockback_height");
    let mut i = 0;
    while i < fb.levels.len() {
        assert!(fb.levels[i].int() <= FLAMEBREAK_KNOCKBACK_HEIGHT);
        i += 1;
    }
    let ww = heroes::ringmaster::data::RINGMASTER_WHEEL.value("knockback_height");
    let mut j = 0;
    while j < ww.levels.len() {
        assert!(ww.levels[j].int() <= WHEEL_OF_WONDER_KNOCKBACK_HEIGHT);
        j += 1;
    }
};

/// Whether a unit wearing `effect` is lifted as Cyclone lifts it: every Cyclone-like modifier
/// (Eul's Scepter, Wind Waker, Brewmaster Storm Cyclone, Invoker Tornado) wears one of these, and
/// its lift is told as `AbilityId(0)` [`ForcedPhase::Airborne`] up to [`CYCLONE_FORCED_HEIGHT`].
pub const fn lifts_as_cyclone(effect: EffectId) -> bool {
    matches!(
        effect,
        EffectId::CYCLONE
            | EffectId::WIND_WAKER
            | EffectId::STORM_CYCLONE
            | EffectId::INVOKER_TORNADO
    )
}

/// Maximum allowed wire height and stun requirement for a [`dotaoss_proto::ForcedView`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ForcedMovementBounds {
    pub max_height: i32,
    pub needs_stun: bool,
}

impl ForcedMovementBounds {
    const fn stunned(max_height: i32) -> Self {
        Self {
            max_height,
            needs_stun: true,
        }
    }

    const fn free(max_height: i32) -> Self {
        Self {
            max_height,
            needs_stun: false,
        }
    }
}

/// Returns the valid height upper bound and stun requirement for a projected forced movement.
pub fn forced_movement_bounds(
    ability: AbilityId,
    phase: ForcedPhase,
    has_cyclone_effect: bool,
) -> Option<ForcedMovementBounds> {
    if phase == ForcedPhase::Pushed {
        return Some(ForcedMovementBounds::free(0));
    }
    if let Some(neutral) = NeutralAbility::of(ability) {
        return neutral_forced_bounds(neutral.spell(), phase);
    }
    if phase != ForcedPhase::Airborne {
        return None;
    }
    match ability {
        AbilityId(0) if has_cyclone_effect => {
            Some(ForcedMovementBounds::free(CYCLONE_FORCED_HEIGHT))
        }
        AbilityId::POUNCE => Some(ForcedMovementBounds::free(POUNCE_FORCED_HEIGHT)),
        AbilityId::CRYSTAL_CLONE => Some(ForcedMovementBounds::free(CRYSTAL_CLONE_FORCED_HEIGHT)),
        AbilityId::FLAMEBREAK => Some(ForcedMovementBounds::free(FLAMEBREAK_KNOCKBACK_HEIGHT)),
        AbilityId::CENTAUR_MOUNT => Some(ForcedMovementBounds::free(
            crate::engine_constants::CENTAUR_CART_PASSENGER_HEIGHT,
        )),
        AbilityId::BUNNY_HOP => Some(ForcedMovementBounds::free(0)),
        AbilityId::ENCHANT_TOTEM => Some(ForcedMovementBounds::stunned(
            rules::ENCHANT_TOTEM_SCEPTER_HEIGHT,
        )),
        AbilityId::CONCUSSIVE_GRENADE => Some(ForcedMovementBounds::stunned(
            rules::CONCUSSIVE_GRENADE_KNOCKBACK_HEIGHT,
        )),
        AbilityId::WHEEL_OF_WONDER => Some(ForcedMovementBounds::stunned(
            WHEEL_OF_WONDER_KNOCKBACK_HEIGHT,
        )),
        AbilityId::MARCI_DISPOSE | AbilityId::MARCI_REBOUND => {
            Some(ForcedMovementBounds::stunned(MARCI_FORCED_HEIGHT))
        }
        AbilityId::BOUNDLESS_STRIKE | AbilityId::TREE_DANCE | AbilityId::PRIMAL_SPRING => {
            Some(ForcedMovementBounds::stunned(MONKEY_KING_LEAP_HEIGHT))
        }
        // Timed displacements told flat: the victim is carried, and stunned, with no arc.
        AbilityId::PRIMAL_ROAR
        | AbilityId::DEPLOY_TURRETS
        | AbilityId::CATCHY_LICK
        | AbilityId::CINDER_DASH
        | AbilityId::WALRUS_KICK
        | AbilityId::INNER_FIRE
        | AbilityId::ARENA_OF_BLOOD
        | AbilityId::SCATTERBLAST => Some(ForcedMovementBounds::stunned(0)),
        _ => None,
    }
}

fn neutral_forced_bounds(spell: &Spell, phase: ForcedPhase) -> Option<ForcedMovementBounds> {
    match (spell, phase) {
        (
            Spell::Cast {
                act: Act::Grab(_), ..
            },
            ForcedPhase::Held,
        ) => Some(ForcedMovementBounds::stunned(0)),
        (
            Spell::Cast {
                act: Act::Grab(spec),
                ..
            },
            ForcedPhase::Airborne,
        ) => Some(ForcedMovementBounds::stunned(spec.height)),
        (
            Spell::Cast {
                act: Act::Leap { .. },
                ..
            },
            ForcedPhase::Airborne,
        ) => Some(ForcedMovementBounds::stunned(0)),
        (
            Spell::Intrinsic {
                moving: Some(spec), ..
            },
            ForcedPhase::Airborne,
        ) => Some(ForcedMovementBounds::stunned(spec.contact.height)),
        _ => None,
    }
}

/// Returns `base + normalize(to - from) * dist`, clamped to the map in exact integer
/// fixed-point arithmetic. When `from == to`, adds zero displacement (matching live Dota's
/// `CDOTA_Modifier_Centaur_Mounted::UpdateHorizontalMotion`, which seats the passenger on the
/// cart position itself).
#[must_use]
pub fn cart_ray_offset(base: Vec2, from: Vec2, to: Vec2, dist: i32) -> Vec2 {
    let dx = i64::from(to.x.raw) - i64::from(from.x.raw);
    let dy = i64::from(to.y.raw) - i64::from(from.y.raw);
    let len = isqrt64(dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy)));
    if len == 0 {
        return clamp_to_map(base);
    }
    let span = i128::from(rules::units(dist).raw);
    let x = i128::from(base.x.raw) + i128::from(dx) * span / i128::from(len);
    let y = i128::from(base.y.raw) + i128::from(dy) * span / i128::from(len);
    clamp_to_map(Vec2 {
        x: Fixed {
            raw: x.clamp(i128::from(i32::MIN), i128::from(i32::MAX)) as i32,
        },
        y: Fixed {
            raw: y.clamp(i128::from(i32::MIN), i128::from(i32::MAX)) as i32,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forced_movement_bounds_cover_all_hero_and_neutral_producers() {
        assert_eq!(
            forced_movement_bounds(AbilityId(0), ForcedPhase::Airborne, true),
            Some(ForcedMovementBounds::free(CYCLONE_FORCED_HEIGHT))
        );
        assert_eq!(
            forced_movement_bounds(AbilityId(0), ForcedPhase::Airborne, false),
            None
        );
        for (ability, max_height) in [
            (AbilityId::POUNCE, POUNCE_FORCED_HEIGHT),
            (AbilityId::CRYSTAL_CLONE, CRYSTAL_CLONE_FORCED_HEIGHT),
            (AbilityId::FLAMEBREAK, FLAMEBREAK_KNOCKBACK_HEIGHT),
            (
                AbilityId::CENTAUR_MOUNT,
                crate::engine_constants::CENTAUR_CART_PASSENGER_HEIGHT,
            ),
            (AbilityId::BUNNY_HOP, 0),
        ] {
            assert_eq!(
                forced_movement_bounds(ability, ForcedPhase::Airborne, false),
                Some(ForcedMovementBounds::free(max_height)),
                "{ability:?}"
            );
            assert_eq!(
                forced_movement_bounds(ability, ForcedPhase::Held, false),
                None,
                "{ability:?} must not allow Held"
            );
        }
        for (ability, max_height) in [
            (
                AbilityId::ENCHANT_TOTEM,
                rules::ENCHANT_TOTEM_SCEPTER_HEIGHT,
            ),
            (
                AbilityId::CONCUSSIVE_GRENADE,
                rules::CONCUSSIVE_GRENADE_KNOCKBACK_HEIGHT,
            ),
            (AbilityId::WHEEL_OF_WONDER, WHEEL_OF_WONDER_KNOCKBACK_HEIGHT),
            (AbilityId::MARCI_DISPOSE, MARCI_FORCED_HEIGHT),
            (AbilityId::MARCI_REBOUND, MARCI_FORCED_HEIGHT),
            (AbilityId::BOUNDLESS_STRIKE, MONKEY_KING_LEAP_HEIGHT),
            (AbilityId::TREE_DANCE, MONKEY_KING_LEAP_HEIGHT),
            (AbilityId::PRIMAL_SPRING, MONKEY_KING_LEAP_HEIGHT),
            (AbilityId::PRIMAL_ROAR, 0),
            (AbilityId::DEPLOY_TURRETS, 0),
            (AbilityId::CATCHY_LICK, 0),
            (AbilityId::CINDER_DASH, 0),
            (AbilityId::WALRUS_KICK, 0),
            (AbilityId::INNER_FIRE, 0),
            (AbilityId::ARENA_OF_BLOOD, 0),
            (AbilityId::SCATTERBLAST, 0),
        ] {
            assert_eq!(
                forced_movement_bounds(ability, ForcedPhase::Airborne, false),
                Some(ForcedMovementBounds::stunned(max_height)),
                "{ability:?}"
            );
            assert_eq!(
                forced_movement_bounds(ability, ForcedPhase::Held, false),
                None,
                "{ability:?} must not allow Held"
            );
        }
        assert_eq!(
            forced_movement_bounds(AbilityId::BERSERKERS_CALL, ForcedPhase::Airborne, false),
            None
        );
        for lift in [
            EffectId::CYCLONE,
            EffectId::WIND_WAKER,
            EffectId::STORM_CYCLONE,
            EffectId::INVOKER_TORNADO,
        ] {
            assert!(lifts_as_cyclone(lift), "{lift:?}");
        }
        assert!(!lifts_as_cyclone(EffectId::SHADOW_DEMON_DISRUPTION));
        // A shove along the ground has no height and no stun to ask of, whoever shoves.
        for ability in [AbilityId(0), AbilityId::MEAT_HOOK, AbilityId::POUNCE] {
            assert_eq!(
                forced_movement_bounds(ability, ForcedPhase::Pushed, false),
                Some(ForcedMovementBounds::free(0)),
                "{ability:?}"
            );
        }
    }

    #[test]
    fn coinciding_driver_and_cart_seat_passenger_on_cart_position() {
        let cart = Vec2::from_ints(5000, 6000);
        assert_eq!(
            cart_ray_offset(
                cart,
                cart,
                cart,
                crate::engine_constants::CENTAUR_CART_PASSENGER_OFFSET
            ),
            cart,
            "when driver stands on cart (dx == 0 && dy == 0), passenger sits on cart itself"
        );

        let driver = Vec2::from_ints(5150, 6000);
        assert_eq!(
            cart_ray_offset(
                cart,
                driver,
                cart,
                crate::engine_constants::CENTAUR_CART_PASSENGER_OFFSET
            ),
            Vec2::from_ints(4910, 6000),
            "when driver is 150u east of cart, passenger sits 90u west of cart"
        );
    }
}
