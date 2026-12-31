//! Shared bounds for projected [`dotaoss_proto::ForcedView`] states.
//!
//! Both the server's forced-movement producers and the client session validator
//! read their heights and disable requirements from here.

use dotaoss_proto::{AbilityId, EffectId, Fixed, ForcedPhase, Inflictor, ItemId, Vec2};

use crate::{Act, NeutralAbility, Spell, clamp_to_map, heroes, isqrt64, rules};

/// Legacy replay-synthesis fallback height for Cyclone lift.
pub const CYCLONE_FORCED_HEIGHT: i32 = 250;
/// Peak visual arc height for Eul's Scepter / Wind Waker / Tornado Cyclone.
pub const CYCLONE_PEAK_HEIGHT: i32 = dotaoss_data::measured::CYCLONE_FORCED_HEIGHT;
/// Peak visual arc height for Earthshaker Aghanim's Scepter Enchant Totem leap.
pub const ENCHANT_TOTEM_FORCED_HEIGHT: i32 =
    dotaoss_data::measured::ENCHANT_TOTEM_FLIGHT_PEAK.to_int();
/// Total airborne tick span for Earthshaker Aghanim's Scepter Enchant Totem leap.
pub const ENCHANT_TOTEM_LEAP_TOTAL_TICKS: u32 = rules::ENCHANT_TOTEM_SCEPTER_LEAP_TICKS
    + dotaoss_data::measured::ENCHANT_TOTEM_LEAP_EXTRA_TICKS;
/// Peak visual arc height for Slark Pounce.
pub const POUNCE_FORCED_HEIGHT: i32 = dotaoss_data::measured::POUNCE_FLIGHT_PEAK.to_int();
/// Client wire upper bound for Crystal Maiden Crystal Clone hop.
pub const CRYSTAL_CLONE_FORCED_HEIGHT: i32 = 50;
/// Client wire upper bound for Marci Dispose and Rebound arcs.
pub const MARCI_FORCED_HEIGHT: i32 = 250;
/// Peak visual arc height for Marci Dispose.
pub const MARCI_DISPOSE_FORCED_HEIGHT: i32 = dotaoss_data::measured::MARCI_DISPOSE_FORCED_HEIGHT;
/// Peak visual arc height for Marci Rebound.
pub const MARCI_REBOUND_FORCED_HEIGHT: i32 = dotaoss_data::measured::MARCI_REBOUND_FORCED_HEIGHT;
/// Maximum visual arc height for Monkey King leap arcs (Primal Spring / Boundless Strike).
pub const MONKEY_KING_LEAP_HEIGHT: i32 = 192;
/// Maximum visual arc height for Monkey King Tree Dance leaps.
pub const TREE_DANCE_FORCED_HEIGHT: i32 = dotaoss_data::measured::TREE_DANCE_FLIGHT_MAX_HEIGHT;
/// Peak visual arc height for Zeus Heavenly Jump, from imported ability data.
pub const HEAVENLY_JUMP_FORCED_HEIGHT: i32 = heroes::zeus::data::ZUUS_HEAVENLY_JUMP_V
    .hop_height
    .first()
    .int();
/// Peak visual arc height for Centaur Hitch a Ride mount toss, from imported ability data.
pub const CENTAUR_MOUNT_FORCED_HEIGHT: i32 = heroes::centaur::data::CENTAUR_MOUNT_V
    .air_height
    .first()
    .int();
/// Peak visual arc height for Enchantress Sproink, from imported ability data.
pub const SPROINK_FORCED_HEIGHT: i32 = heroes::enchantress::data::ENCHANTRESS_BUNNY_HOP_V
    .hop_height
    .first()
    .int();
/// Peak visual arc height for Mirana Leap.
pub const MIRANA_LEAP_FORCED_HEIGHT: i32 = dotaoss_data::measured::LEAP_FLIGHT_PEAK.to_int();
/// Peak visual arc height for Techies Blast Off!.
pub const BLAST_OFF_FORCED_HEIGHT: i32 = dotaoss_data::measured::BLAST_OFF_FLIGHT_PEAK.to_int();
/// Peak visual arc height for Tiny Toss.
pub const TINY_TOSS_FORCED_HEIGHT: i32 = dotaoss_data::measured::TINY_TOSS_FLIGHT_PEAK.to_int();
/// Peak visual arc height for Pangolier Shield Crash on foot.
pub const SHIELD_CRASH_FORCED_HEIGHT: i32 =
    dotaoss_data::measured::SHIELD_CRASH_FLIGHT_PEAK.to_int();
/// Peak visual arc height for Pangolier Shield Crash in Rolling Thunder, from imported data.
pub const SHIELD_CRASH_BALL_FORCED_HEIGHT: i32 = heroes::pangolier::data::PANGOLIER_SHIELD_CRASH_V
    .jump_height_gyroshell
    .first()
    .int();
/// Peak vertical knockup height for Kunkka Torrent.
pub const TORRENT_FORCED_HEIGHT: i32 = dotaoss_data::measured::TORRENT_FORCED_HEIGHT;
/// Peak vertical knockup height for Lion Earth Spike and Nyx Assassin Impale.
pub const IMPALE_FORCED_HEIGHT: i32 = dotaoss_data::measured::IMPALE_FORCED_HEIGHT;
/// Peak vertical knockup height for Tusk Walrus Punch.
pub const WALRUS_PUNCH_FORCED_HEIGHT: i32 = dotaoss_data::measured::WALRUS_PUNCH_FORCED_HEIGHT;
/// Peak vertical knockup height for Magnus Horn Toss.
pub const HORN_TOSS_FORCED_HEIGHT: i32 = dotaoss_data::measured::HORN_TOSS_FORCED_HEIGHT;
/// Peak vertical knockup height for Tidehunter Ravage.
pub const RAVAGE_FORCED_HEIGHT: i32 = dotaoss_data::measured::RAVAGE_FORCED_HEIGHT;
/// Peak visual arc height for Tusk Walrus Kick.
pub const WALRUS_KICK_FORCED_HEIGHT: i32 = dotaoss_data::measured::WALRUS_KICK_FORCED_HEIGHT;
/// Peak visual arc height for Dawnbreaker Solar Guardian airborne flight.
pub const SOLAR_GUARDIAN_FORCED_HEIGHT: i32 = dotaoss_data::measured::SOLAR_GUARDIAN_FORCED_HEIGHT;
/// Peak vertical knockup height for Dawnbreaker Starbreaker smash.
pub const STARBREAKER_SMASH_FORCED_HEIGHT: i32 =
    dotaoss_data::measured::STARBREAKER_SMASH_FORCED_HEIGHT;
/// Peak visual flight height for Viper Nose Dive.
pub const NOSE_DIVE_FORCED_HEIGHT: i32 = dotaoss_data::measured::NOSE_DIVE_FORCED_HEIGHT;
/// Peak vertical lift height for Rubick Telekinesis.
pub const TELEKINESIS_FORCED_HEIGHT: i32 = dotaoss_data::measured::TELEKINESIS_FORCED_HEIGHT;
/// Peak visual arc height for Snapfire Firesnap Cookie, from imported ability data.
pub const FIRESNAP_COOKIE_FORCED_HEIGHT: i32 = heroes::snapfire::data::SNAPFIRE_FIRESNAP_COOKIE_V
    .jump_height
    .first()
    .int();
/// Peak vertical knockup height for Sand King Burrowstrike.
pub const BURROWSTRIKE_FORCED_HEIGHT: i32 = dotaoss_data::measured::BURROWSTRIKE_FORCED_HEIGHT;
/// Peak visual arc height for Snapfire Spit Out passenger flight.
pub const SPIT_CREEP_FORCED_HEIGHT: i32 = dotaoss_data::measured::SPIT_CREEP_FORCED_HEIGHT;
/// Peak visual arc height for Tumbler's Toy hop.
pub const POGO_STICK_FORCED_HEIGHT: i32 = dotaoss_data::measured::POGO_STICK_FORCED_HEIGHT;
/// Peak visual arc height for Ogre Seal Flop leaps, derived kinematically from the script's
/// ballistic parameters (`z_peak = leap_acceleration * (leap_distance / leap_speed)^2 / 8 = 39`).
pub const OGRE_SEAL_FLOP_FORCED_HEIGHT: i32 = {
    let d = crate::neutral_data::OGRE_SEAL_FLOP
        .first("leap_distance")
        .int() as i64;
    let v = crate::neutral_data::OGRE_SEAL_FLOP
        .first("leap_speed")
        .int() as i64;
    let a = crate::neutral_data::OGRE_SEAL_FLOP
        .first("leap_acceleration")
        .int() as i64;
    ((a * d * d) / (8 * v * v)) as i32
};
/// Item ID for Tumbler's Toy (`item_pogo_stick`).
pub const POGO_STICK_ITEM: ItemId = ItemId(175);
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
/// its lift is told as `AbilityId(0)` [`ForcedPhase::Airborne`] up to [`CYCLONE_PEAK_HEIGHT`].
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

/// Returns the valid height upper bound and stun requirement for a projected forced movement
/// keyed by its full [`Inflictor`], covering airborne item leaps alongside hero and neutral spells.
pub fn forced_movement_bounds_for(
    inflictor: Option<Inflictor>,
    phase: ForcedPhase,
    has_cyclone_effect: bool,
) -> Option<ForcedMovementBounds> {
    if phase == ForcedPhase::Pushed {
        return Some(ForcedMovementBounds::free(0));
    }
    if let Some(Inflictor::Item(item)) = inflictor {
        if phase == ForcedPhase::Airborne {
            if item == POGO_STICK_ITEM {
                return Some(ForcedMovementBounds::free(POGO_STICK_FORCED_HEIGHT));
            }
            if has_cyclone_effect {
                return Some(ForcedMovementBounds::free(CYCLONE_PEAK_HEIGHT));
            }
        }
        return None;
    }
    let ability = match inflictor {
        Some(Inflictor::Ability(ability)) => ability,
        _ => AbilityId(0),
    };
    forced_movement_bounds(ability, phase, has_cyclone_effect)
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
        AbilityId(0) if has_cyclone_effect => Some(ForcedMovementBounds::free(CYCLONE_PEAK_HEIGHT)),
        AbilityId::POUNCE => Some(ForcedMovementBounds::free(POUNCE_FORCED_HEIGHT)),
        AbilityId::CRYSTAL_CLONE => Some(ForcedMovementBounds::free(CRYSTAL_CLONE_FORCED_HEIGHT)),
        AbilityId::HEAVENLY_JUMP => Some(ForcedMovementBounds::free(HEAVENLY_JUMP_FORCED_HEIGHT)),
        AbilityId::LEAP => Some(ForcedMovementBounds::free(MIRANA_LEAP_FORCED_HEIGHT)),
        AbilityId::BLAST_OFF => Some(ForcedMovementBounds::free(BLAST_OFF_FORCED_HEIGHT)),
        AbilityId::SHIELD_CRASH => {
            Some(ForcedMovementBounds::free(SHIELD_CRASH_BALL_FORCED_HEIGHT))
        }
        AbilityId::WHOOPEE_CUSHION => Some(ForcedMovementBounds::free(
            dotaoss_data::measured::WHOOPEE_CUSHION_LEAP_HEIGHT,
        )),
        AbilityId::FLAMEBREAK => Some(ForcedMovementBounds::free(FLAMEBREAK_KNOCKBACK_HEIGHT)),
        AbilityId::CENTAUR_MOUNT => Some(ForcedMovementBounds::free(CENTAUR_MOUNT_FORCED_HEIGHT)),
        AbilityId::SOLAR_GUARDIAN => Some(ForcedMovementBounds::free(SOLAR_GUARDIAN_FORCED_HEIGHT)),
        AbilityId::NOSE_DIVE => Some(ForcedMovementBounds::free(NOSE_DIVE_FORCED_HEIGHT)),
        AbilityId::TELEKINESIS => Some(ForcedMovementBounds::free(TELEKINESIS_FORCED_HEIGHT)),
        AbilityId::FIRESNAP_COOKIE => {
            Some(ForcedMovementBounds::free(FIRESNAP_COOKIE_FORCED_HEIGHT))
        }
        AbilityId::SPIT_CREEP => Some(ForcedMovementBounds::free(SPIT_CREEP_FORCED_HEIGHT)),
        AbilityId::BURROWSTRIKE => Some(ForcedMovementBounds::stunned(BURROWSTRIKE_FORCED_HEIGHT)),
        AbilityId::STARBREAKER => Some(ForcedMovementBounds::stunned(
            STARBREAKER_SMASH_FORCED_HEIGHT,
        )),
        AbilityId::BUNNY_HOP => Some(ForcedMovementBounds::free(SPROINK_FORCED_HEIGHT)),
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
        AbilityId::TREE_DANCE => Some(ForcedMovementBounds::stunned(TREE_DANCE_FORCED_HEIGHT)),
        AbilityId::BOUNDLESS_STRIKE | AbilityId::PRIMAL_SPRING => {
            Some(ForcedMovementBounds::stunned(MONKEY_KING_LEAP_HEIGHT))
        }
        AbilityId::TORRENT => Some(ForcedMovementBounds::stunned(TORRENT_FORCED_HEIGHT)),
        AbilityId::EARTH_SPIKE | AbilityId::NYX_IMPALE => {
            Some(ForcedMovementBounds::stunned(IMPALE_FORCED_HEIGHT))
        }
        AbilityId::WALRUS_PUNCH => Some(ForcedMovementBounds::stunned(WALRUS_PUNCH_FORCED_HEIGHT)),
        AbilityId::HORN_TOSS => Some(ForcedMovementBounds::stunned(HORN_TOSS_FORCED_HEIGHT)),
        AbilityId::RAVAGE => Some(ForcedMovementBounds::stunned(RAVAGE_FORCED_HEIGHT)),
        AbilityId::TINY_TOSS => Some(ForcedMovementBounds::stunned(TINY_TOSS_FORCED_HEIGHT)),
        AbilityId::WALRUS_KICK => Some(ForcedMovementBounds::stunned(WALRUS_KICK_FORCED_HEIGHT)),
        AbilityId::BEX_ENGORGE => Some(ForcedMovementBounds::stunned(
            crate::heroes::bex::data::BEX_ENGORGE_V
                .knockback_enemy_height
                .first()
                .int(),
        )),
        // Timed displacements told flat: the victim is carried, and stunned, with no arc.
        AbilityId::PRIMAL_ROAR
        | AbilityId::DEPLOY_TURRETS
        | AbilityId::CATCHY_LICK
        | AbilityId::CINDER_DASH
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
        ) => Some(ForcedMovementBounds::stunned(OGRE_SEAL_FLOP_FORCED_HEIGHT)),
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
            Some(ForcedMovementBounds::free(CYCLONE_PEAK_HEIGHT))
        );
        assert_eq!(
            forced_movement_bounds(AbilityId(0), ForcedPhase::Airborne, false),
            None
        );
        for (ability, max_height) in [
            (AbilityId::POUNCE, POUNCE_FORCED_HEIGHT),
            (AbilityId::CRYSTAL_CLONE, CRYSTAL_CLONE_FORCED_HEIGHT),
            (AbilityId::HEAVENLY_JUMP, HEAVENLY_JUMP_FORCED_HEIGHT),
            (AbilityId::LEAP, MIRANA_LEAP_FORCED_HEIGHT),
            (AbilityId::BLAST_OFF, BLAST_OFF_FORCED_HEIGHT),
            (AbilityId::SHIELD_CRASH, SHIELD_CRASH_BALL_FORCED_HEIGHT),
            (AbilityId::FLAMEBREAK, FLAMEBREAK_KNOCKBACK_HEIGHT),
            (AbilityId::CENTAUR_MOUNT, CENTAUR_MOUNT_FORCED_HEIGHT),
            (AbilityId::SOLAR_GUARDIAN, SOLAR_GUARDIAN_FORCED_HEIGHT),
            (AbilityId::NOSE_DIVE, NOSE_DIVE_FORCED_HEIGHT),
            (AbilityId::TELEKINESIS, TELEKINESIS_FORCED_HEIGHT),
            (AbilityId::FIRESNAP_COOKIE, FIRESNAP_COOKIE_FORCED_HEIGHT),
            (AbilityId::SPIT_CREEP, SPIT_CREEP_FORCED_HEIGHT),
            (AbilityId::BUNNY_HOP, SPROINK_FORCED_HEIGHT),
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
            (AbilityId::TREE_DANCE, TREE_DANCE_FORCED_HEIGHT),
            (AbilityId::PRIMAL_SPRING, MONKEY_KING_LEAP_HEIGHT),
            (AbilityId::TORRENT, TORRENT_FORCED_HEIGHT),
            (AbilityId::EARTH_SPIKE, IMPALE_FORCED_HEIGHT),
            (AbilityId::NYX_IMPALE, IMPALE_FORCED_HEIGHT),
            (AbilityId::WALRUS_PUNCH, WALRUS_PUNCH_FORCED_HEIGHT),
            (AbilityId::HORN_TOSS, HORN_TOSS_FORCED_HEIGHT),
            (AbilityId::RAVAGE, RAVAGE_FORCED_HEIGHT),
            (AbilityId::TINY_TOSS, TINY_TOSS_FORCED_HEIGHT),
            (AbilityId::WALRUS_KICK, WALRUS_KICK_FORCED_HEIGHT),
            (AbilityId::STARBREAKER, STARBREAKER_SMASH_FORCED_HEIGHT),
            (AbilityId::BURROWSTRIKE, BURROWSTRIKE_FORCED_HEIGHT),
            (AbilityId::PRIMAL_ROAR, 0),
            (AbilityId::DEPLOY_TURRETS, 0),
            (AbilityId::CATCHY_LICK, 0),
            (AbilityId::CINDER_DASH, 0),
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
