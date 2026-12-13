//! Pure functions of Lion's abilities, shared between server and clients.

use super::numbers::EARTH_SPIKE_LENGTH_BUFFER;

/// Total ground travel distance of Earth Spike for a given effective `cast_range`.
pub const fn earth_spike_travel_distance(cast_range: i32) -> i32 {
    cast_range + EARTH_SPIKE_LENGTH_BUFFER
}

/// Raw magical damage of Finger of Death given base damage, kill stacks, and damage per kill.
pub const fn finger_of_death_damage(base: i32, stacks: u32, per_kill: i32) -> i32 {
    let extra = (stacks as i64).saturating_mul(per_kill as i64);
    let total = (base as i64).saturating_add(extra);
    if total > i32::MAX as i64 {
        i32::MAX
    } else if total < 0 {
        0
    } else {
        total as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{HEROES, LION, LION_TALENTS, Talent};
    use dotaoss_proto::{Attribute, Fixed, HeroId};

    #[test]
    fn lion_body_stats_match_dota_742() {
        assert_eq!(HEROES[HeroId::LION.0 as usize].id, HeroId::LION);
        assert_eq!(LION.primary, Some(Attribute::Intelligence));
        assert_eq!(LION.attack_speed, 115);
        assert_eq!(LION.attack_time, 1700);
        assert_eq!(LION.attack_point, 430);
        assert_eq!(LION.attack_range, 600);
        assert_eq!(LION.acquisition, 800);
        assert_eq!(LION.projectile_speed, Some(900));
        assert_eq!(LION.damage, 29);
        assert_eq!(LION.damage_spread, 6);
        assert_eq!(LION.armor, 0);
        assert_eq!(LION.move_speed, 290);
        assert_eq!(LION.day_vision, 1800);
        assert_eq!(LION.night_vision, 800);
        assert_eq!(LION.attributes.strength, Fixed::from_int(18));
        assert_eq!(LION.attributes.agility, Fixed::from_int(18));
        assert_eq!(LION.attributes.intelligence, Fixed::from_int(19));
    }

    #[test]
    fn lion_formulas_and_talents_match_dota_742() {
        assert_eq!(earth_spike_travel_distance(650), 925);
        assert_eq!(earth_spike_travel_distance(1250), 1525);
        assert_eq!(finger_of_death_damage(570, 0, 20), 570);
        assert_eq!(finger_of_death_damage(800, 3, 20), 860);
        assert_eq!(finger_of_death_damage(900, 5, 40), 1100);
        assert_eq!(LION_TALENTS[0], Talent::MoveSpeed20);
        assert_eq!(LION_TALENTS[7], Talent::HexAoe);
    }
}
