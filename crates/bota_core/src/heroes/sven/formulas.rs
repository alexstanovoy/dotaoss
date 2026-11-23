//! Pure functions of Sven's abilities, shared between server and clients.

use bota_proto::Fixed;

use super::numbers::{
    STORM_BOLT_RANGE, STORM_BOLT_SCEPTER_RANGE_PCT, STORM_BOLT_SCEPTER_SPEED_PCT, STORM_BOLT_SPEED,
    WRATH_OF_GOD_BASE_MILLI, WRATH_OF_GOD_INTERVAL, WRATH_OF_GOD_STEP_MILLI,
};

/// Effective cast range of Storm Hammer, in world units (`+30%` with Aghanim's Scepter).
pub const fn storm_bolt_range(scepter: bool) -> i32 {
    if scepter {
        STORM_BOLT_RANGE + STORM_BOLT_RANGE * STORM_BOLT_SCEPTER_RANGE_PCT / 100
    } else {
        STORM_BOLT_RANGE
    }
}

/// Effective travel speed of Storm Hammer, in world units per second (`+30%` with Aghanim's Scepter).
pub const fn storm_bolt_speed(scepter: bool) -> i32 {
    if scepter {
        STORM_BOLT_SPEED + STORM_BOLT_SPEED * STORM_BOLT_SCEPTER_SPEED_PCT / 100
    } else {
        STORM_BOLT_SPEED
    }
}

/// Wrath of God's bonus attack damage per point of Strength at `hero_level` (1-based), in thousandths.
pub const fn wrath_of_god_per_strength_milli(hero_level: u8) -> i32 {
    assert!(hero_level >= 1);
    let steps = (hero_level / WRATH_OF_GOD_INTERVAL) as i32;
    WRATH_OF_GOD_BASE_MILLI + WRATH_OF_GOD_STEP_MILLI * steps
}

/// Flat (green) bonus attack damage granted by Wrath of God for `strength` at `hero_level`.
pub const fn wrath_of_god_damage(strength: Fixed, hero_level: u8) -> i32 {
    if strength.raw <= 0 {
        return 0;
    }
    let per_str_milli = wrath_of_god_per_strength_milli(hero_level);
    let scaled = (strength.raw as i64) * (per_str_milli as i64);
    (scaled / (1000 * (1i64 << Fixed::FRAC_BITS))) as i32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{HEROES, SVEN, SVEN_TALENTS, Talent};
    use bota_proto::{Attribute, HeroId};

    #[test]
    fn sven_body_stats_match_dota_742() {
        assert_eq!(HEROES[HeroId::SVEN.0 as usize].id, HeroId::SVEN);
        assert_eq!(SVEN.primary, Some(Attribute::Strength));
        assert_eq!(SVEN.attack_speed, 110);
        assert_eq!(SVEN.attack_time, 1900);
        assert_eq!(SVEN.attack_point, 400);
        assert_eq!(SVEN.attack_range, 150);
        assert_eq!(SVEN.acquisition, 600);
        assert_eq!(SVEN.damage, 37);
        assert_eq!(SVEN.damage_spread, 2);
        assert_eq!(SVEN.armor, 0);
        assert_eq!(SVEN.move_speed, 325);
        assert_eq!(SVEN.day_vision, 1800);
        assert_eq!(SVEN.night_vision, 800);
        assert_eq!(SVEN.attributes.strength, Fixed::from_int(24));
        assert_eq!(SVEN.attributes.agility, Fixed::from_int(18));
        assert_eq!(SVEN.attributes.intelligence, Fixed::from_int(16));
    }

    #[test]
    fn sven_storm_bolt_scepter_scaling_and_wrath_of_god_levels() {
        assert_eq!(storm_bolt_range(false), 600);
        assert_eq!(storm_bolt_range(true), 780);
        assert_eq!(storm_bolt_speed(false), 1000);
        assert_eq!(storm_bolt_speed(true), 1300);

        // Level 1: (0.08 + 0.02 * 1) = 0.10/STR -> 0.10 * 24 = 2.4 -> 2
        assert_eq!(wrath_of_god_per_strength_milli(1), 100);
        assert_eq!(wrath_of_god_damage(Fixed::from_int(24), 1), 2);
        // Level 2: 0.12/STR -> 0.12 * 27.5 = 3.3 -> 3
        assert_eq!(wrath_of_god_per_strength_milli(2), 120);
        assert_eq!(wrath_of_god_damage(Fixed::from_ratio(275, 10), 2), 3);
        // Level 6: 0.20/STR -> 0.20 * 41.5 = 8.3 -> 8
        assert_eq!(wrath_of_god_per_strength_milli(6), 200);
        assert_eq!(wrath_of_god_damage(Fixed::from_ratio(415, 10), 6), 8);
        // Level 25: (0.08 + 0.02 * 25) = 0.58/STR -> 108 * 0.58 = 62.64 -> 62
        assert_eq!(wrath_of_god_per_strength_milli(25), 580);
        assert_eq!(wrath_of_god_damage(Fixed::from_int(108), 25), 62);

        assert_eq!(SVEN_TALENTS[0], Talent::GodsStrengthSlowResist);
        assert_eq!(SVEN_TALENTS[7], Talent::GodsStrengthDamage);
    }
}
