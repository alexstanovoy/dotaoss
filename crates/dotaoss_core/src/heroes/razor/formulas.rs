//! Pure functions of Razor's abilities, shared between server and clients.

use super::numbers::{
    PLASMA_FIELD_DAMAGE_MAX, PLASMA_FIELD_DAMAGE_MIN, PLASMA_FIELD_GROWTH_TICKS,
    PLASMA_FIELD_RING_WIDTH, PLASMA_FIELD_SLOW_MAX, PLASMA_FIELD_SLOW_MIN,
    PLASMA_FIELD_TOTAL_TICKS, UNSTABLE_CURRENT_MOVE_PCT_PER_LEVEL,
};

/// Unstable Current innate movement speed bonus percent at `hero_level` (1-based).
pub const fn unstable_current_move_pct(hero_level: u8) -> i32 {
    (hero_level as i32) * UNSTABLE_CURRENT_MOVE_PCT_PER_LEVEL
}

/// Plasma Field current ring radius at `elapsed_ticks` (`0..=PLASMA_FIELD_TOTAL_TICKS`)
/// for a ring expanding half its width past `max_radius` and contracting back to 0.
pub const fn plasma_field_radius_at(elapsed_ticks: u16, max_radius: i32) -> i32 {
    let half = PLASMA_FIELD_TOTAL_TICKS / 2;
    if max_radius <= 0 {
        return 0;
    }
    let step = if elapsed_ticks <= half {
        elapsed_ticks
    } else {
        PLASMA_FIELD_TOTAL_TICKS.saturating_sub(elapsed_ticks)
    };
    let radius = ((max_radius as i64) * (step as i64) / (PLASMA_FIELD_GROWTH_TICKS as i64)) as i32;
    let furthest = max_radius + PLASMA_FIELD_RING_WIDTH / 2;
    if radius < furthest { radius } else { furthest }
}

/// Plasma Field Magical damage for `level` (0-based) with the ring `distance` out of
/// `max_radius`, scaled by `scale_pct` (`100` for primary ring, `70` for L25 second ring).
pub fn plasma_field_damage(level: usize, distance: i32, max_radius: i32, scale_pct: u8) -> i32 {
    let min = crate::ability_rank_value(&PLASMA_FIELD_DAMAGE_MIN, level);
    let max = crate::ability_rank_value(&PLASMA_FIELD_DAMAGE_MAX, level);
    let clamped = if distance < 0 {
        0
    } else if distance > max_radius {
        max_radius
    } else {
        distance
    };
    let base = if max_radius > 0 {
        min + (((max - min) as i64) * (clamped as i64) / (max_radius as i64)) as i32
    } else {
        min
    };
    (base * (scale_pct as i32)) / 100
}

/// Plasma Field movement speed slow percent for `level` (0-based) with the ring `distance` out
/// of `max_radius`.
pub fn plasma_field_slow_pct(level: usize, distance: i32, max_radius: i32) -> i32 {
    let min = PLASMA_FIELD_SLOW_MIN;
    let max = crate::ability_rank_value(&PLASMA_FIELD_SLOW_MAX, level);
    let clamped = if distance < 0 {
        0
    } else if distance > max_radius {
        max_radius
    } else {
        distance
    };
    if max_radius > 0 {
        min + (((max - min) as i64) * (clamped as i64) / (max_radius as i64)) as i32
    } else {
        min
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{HEROES, RAZOR, RAZOR_TALENTS, Talent};
    use dotaoss_proto::{Attribute, Fixed, HeroId};

    #[test]
    fn razor_body_stats_match_dota_742() {
        assert_eq!(HEROES[HeroId::RAZOR.0 as usize].id, HeroId::RAZOR);
        assert_eq!(RAZOR.primary, Some(Attribute::Agility));
        assert_eq!(RAZOR.attributes.strength, Fixed::from_int(22));
        assert_eq!(RAZOR.attributes.agility, Fixed::from_int(24));
        assert_eq!(RAZOR.attributes.intelligence, Fixed::from_int(21));
        assert_eq!(RAZOR.armor, 0);
        assert_eq!(RAZOR.magic_resist_pct, 25);
        assert_eq!(RAZOR.damage, 20);
        assert_eq!(RAZOR.damage_spread, 12);
        assert_eq!(RAZOR.attack_time, 1700);
        assert_eq!(RAZOR.attack_speed, 110);
        assert_eq!(RAZOR.attack_point, 300);
        assert_eq!(RAZOR.attack_range, 475);
        assert_eq!(RAZOR.acquisition, 800);
        assert_eq!(RAZOR.projectile_speed, Some(2000));
        assert_eq!(RAZOR.move_speed, 280);
        assert_eq!(RAZOR.day_vision, 1800);
        assert_eq!(RAZOR.night_vision, 800);
        assert_eq!(RAZOR_TALENTS[0], Talent::Armor4);
        assert_eq!(RAZOR_TALENTS[7], Talent::PlasmaFieldSecondRing);
    }

    #[test]
    fn razor_formulas_match_exact_742_scaling() {
        assert_eq!(unstable_current_move_pct(1), 1);
        assert_eq!(unstable_current_move_pct(15), 15);
        assert_eq!(unstable_current_move_pct(30), 30);

        assert_eq!(plasma_field_radius_at(0, 700), 0);
        assert_eq!(plasma_field_radius_at(33, 700), 700);
        assert_eq!(plasma_field_radius_at(38, 700), 800);
        assert_eq!(plasma_field_radius_at(76, 700), 0);

        assert_eq!(plasma_field_damage(0, 0, 700, 100), 35);
        assert_eq!(plasma_field_damage(0, 700, 700, 100), 80);
        assert_eq!(plasma_field_damage(0, 900, 700, 100), 80);
        assert_eq!(plasma_field_damage(3, 0, 700, 100), 50);
        assert_eq!(plasma_field_damage(3, 700, 700, 100), 185);
        assert_eq!(plasma_field_damage(3, 900, 700, 100), 185);
        assert_eq!(plasma_field_damage(3, 700, 700, 70), 129);

        assert_eq!(plasma_field_slow_pct(0, 0, 700), 5);
        assert_eq!(plasma_field_slow_pct(0, 700, 700), 25);
        assert_eq!(plasma_field_slow_pct(3, 700, 700), 40);
        assert_eq!(plasma_field_slow_pct(3, 900, 700), 40);
    }
}
