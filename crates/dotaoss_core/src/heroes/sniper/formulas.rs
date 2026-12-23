//! Pure functions of Sniper's abilities, shared between server and clients.

use dotaoss_proto::Fixed;

use super::numbers::{
    HEADSHOT_KNOCKBACK_FALLOFF_PCT, KEEN_SCOPE_BASE_MILLI, KEEN_SCOPE_DISTANCE,
    KEEN_SCOPE_STEP_MILLI,
};

/// Keen Scope's bonus attack damage per 100 world units at `hero_level` (1-based), in thousandths.
pub const fn keen_scope_per_100_milli(hero_level: u8) -> i32 {
    assert!(hero_level >= 1);
    KEEN_SCOPE_BASE_MILLI + KEEN_SCOPE_STEP_MILLI * (hero_level as i32)
}

/// Flat bonus Physical attack damage granted by Keen Scope for `distance` world units at `hero_level`.
pub const fn keen_scope_damage(distance: i32, hero_level: u8) -> i32 {
    if distance <= 0 {
        return 0;
    }
    let per_100 = keen_scope_per_100_milli(hero_level);
    ((distance as i64) * (per_100 as i64) / ((KEEN_SCOPE_DISTANCE as i64) * 1000)) as i32
}

/// Headshot knockback distance: `max_knockback` at point-blank, less by
/// [`HEADSHOT_KNOCKBACK_FALLOFF_PCT`] of it at `attack_range` and evenly between.
pub fn headshot_knockback_distance(
    distance: Fixed,
    attack_range: Fixed,
    max_knockback: i32,
) -> Fixed {
    let most = Fixed::from_int(max_knockback.max(0));
    if attack_range <= Fixed::ZERO {
        return most;
    }
    let away = distance.max(Fixed::ZERO).min(attack_range);
    let whole = 100 * i64::from(attack_range.raw);
    let kept = whole - i64::from(HEADSHOT_KNOCKBACK_FALLOFF_PCT) * i64::from(away.raw);
    // At most `most`, as `kept` is at most the whole.
    Fixed::from_raw((i64::from(most.raw) * kept / whole) as i32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{HEROES, SNIPER, SNIPER_TALENTS, Talent};
    use dotaoss_proto::{Attribute, Fixed, HeroId};

    #[test]
    fn sniper_body_stats_match_dota_742() {
        assert_eq!(HEROES[HeroId::SNIPER.0 as usize].id, HeroId::SNIPER);
        assert_eq!(SNIPER.primary, Some(Attribute::Agility));
        assert_eq!(SNIPER.attack_speed, 100);
        assert_eq!(SNIPER.attack_time, 1700);
        assert_eq!(SNIPER.attack_point, 170);
        assert_eq!(SNIPER.attack_range, 550);
        assert_eq!(SNIPER.acquisition, 950);
        assert_eq!(SNIPER.projectile_speed, Some(3000));
        assert_eq!(SNIPER.damage, 13);
        assert_eq!(SNIPER.damage_spread, 6);
        assert_eq!(SNIPER.armor, 0);
        assert_eq!(SNIPER.move_speed, 285);
        assert_eq!(SNIPER.day_vision, 1800);
        assert_eq!(SNIPER.night_vision, 1400);
        assert_eq!(SNIPER.attributes.strength, Fixed::from_int(19));
        assert_eq!(SNIPER.attributes.agility, Fixed::from_int(27));
        assert_eq!(SNIPER.attributes.intelligence, Fixed::from_int(15));
    }

    #[test]
    fn keen_scope_and_headshot_knockback_formulas() {
        // Level 1: 1.55 per 100 units -> at 1000 range = 15.5 -> 15
        assert_eq!(keen_scope_per_100_milli(1), 1550);
        assert_eq!(keen_scope_damage(1000, 1), 15);
        // Level 20: 1.50 + 0.05 * 20 = 2.50 per 100 units -> at 1000 range = 25
        assert_eq!(keen_scope_per_100_milli(20), 2500);
        assert_eq!(keen_scope_damage(1000, 20), 25);
        // Closer range knocks back further than max range.
        let units = Fixed::from_int;
        let pushed = |away| headshot_knockback_distance(units(away), units(550), 50);
        assert_eq!(pushed(0), units(50));
        assert_eq!(pushed(275), Fixed::from_ratio(55, 2));
        assert_eq!(pushed(550), units(5));
        assert_eq!(pushed(900), units(5));

        assert_eq!(SNIPER_TALENTS[0], Talent::HeadshotDamage);
        assert_eq!(SNIPER_TALENTS[7], Talent::ShrapnelChargeRestore);
    }
}
