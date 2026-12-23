//! Pure formulas for Death Prophet's abilities and innate.

use crate::rules;

/// Witchcraft movement speed bonus in basis points (`50` bp = `+0.5%` per hero level).
#[inline]
pub const fn witchcraft_move_speed_bp(hero_level: u8) -> i32 {
    (hero_level as i32) * rules::WITCHCRAFT_MS_BP_PER_LEVEL
}

/// Witchcraft spirit attack damage percentage (`15 + hero_level`%).
#[inline]
pub const fn witchcraft_attack_damage_pct(hero_level: u8) -> i32 {
    rules::WITCHCRAFT_BASE_ATTACK_PCT + (hero_level as i32)
}

/// Spirit Siphon damage and unmitigated heal per `0.25s` beat.
#[inline]
pub const fn spirit_siphon_beat_damage(dps: i32, max_hp_pct: u8, target_max_hp: i32) -> i32 {
    let base_beat = dps / rules::SPIRIT_SIPHON_BEATS_PER_SECOND as i32;
    let pct_beat = ((target_max_hp as i64) * (max_hp_pct as i64)
        / (100 * rules::SPIRIT_SIPHON_BEATS_PER_SECOND as i64)) as i32;
    base_beat + pct_beat
}

/// Exorcism end-of-duration heal (`25%` of total damage dealt by spirits).
#[inline]
pub const fn exorcism_end_heal(damage_dealt: i32) -> i32 {
    ((damage_dealt as i64) * (rules::EXORCISM_HEAL_PCT as i64) / 100) as i32
}

#[cfg(test)]
mod tests {
    use dotaoss_proto::{Attributes, Fixed};

    use super::*;
    use crate::heroes::death_prophet::DEATH_PROPHET;
    use crate::{base_damage_least, primary_damage, white_damage_least};

    #[test]
    fn universal_primary_damage_scales_with_all_three_attributes() {
        assert_eq!(DEATH_PROPHET.primary, None);
        // Level 1: STR 21 + AGI 17 + INT 24 = 62 -> 62 * 0.45 = 27.9 -> 27; base 18 -> 45.
        assert_eq!(base_damage_least(&DEATH_PROPHET, 1), 18 + 27);
        // Exact 0.45 * 100 = 45 (no fixed-point truncation drift).
        let exact_100 = Attributes {
            strength: Fixed::from_int(40),
            agility: Fixed::from_int(30),
            intelligence: Fixed::from_int(30),
        };
        assert_eq!(primary_damage(exact_100, None), 45);
        // Adding +20 to any single attribute adds 20 * 0.45 = 9 damage.
        let base_l1 = white_damage_least(&DEATH_PROPHET, 1, DEATH_PROPHET.attributes);
        let plus_str = Attributes {
            strength: DEATH_PROPHET.attributes.strength + Fixed::from_int(20),
            ..DEATH_PROPHET.attributes
        };
        let plus_agi = Attributes {
            agility: DEATH_PROPHET.attributes.agility + Fixed::from_int(20),
            ..DEATH_PROPHET.attributes
        };
        let plus_int = Attributes {
            intelligence: DEATH_PROPHET.attributes.intelligence + Fixed::from_int(20),
            ..DEATH_PROPHET.attributes
        };
        assert_eq!(white_damage_least(&DEATH_PROPHET, 1, plus_str) - base_l1, 9);
        assert_eq!(white_damage_least(&DEATH_PROPHET, 1, plus_agi) - base_l1, 9);
        assert_eq!(white_damage_least(&DEATH_PROPHET, 1, plus_int) - base_l1, 9);
        // Non-hero with zero attributes gets 0 damage.
        assert_eq!(primary_damage(Attributes::ZERO, None), 0);
        // Attributes sum with their fractions, and the whole points of the sum pay 0.45 each (live
        // 7.42a): 21.9 + 17.9 + 24.9 = 64.7 -> floor(64 * 0.45) = floor(28.8) = 28.
        let frac = Attributes {
            strength: Fixed::from_ratio(219, 10),
            agility: Fixed::from_ratio(179, 10),
            intelligence: Fixed::from_ratio(249, 10),
        };
        assert_eq!(primary_damage(frac, None), 28);
    }

    #[test]
    fn death_prophet_formulas_match_742() {
        assert_eq!(witchcraft_move_speed_bp(1), 50);
        assert_eq!(witchcraft_move_speed_bp(30), 1500);
        assert_eq!(witchcraft_attack_damage_pct(1), 16);
        assert_eq!(witchcraft_attack_damage_pct(25), 40);
        assert_eq!(spirit_siphon_beat_damage(100, 0, 2000), 25);
        assert_eq!(spirit_siphon_beat_damage(100, 2, 2000), 35);
        assert_eq!(exorcism_end_heal(1000), 250);
    }
}
