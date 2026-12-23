//! Pure functions of Riki's abilities, shared between server and clients.

use dotaoss_proto::Fixed;

use super::numbers::{
    BACKSTAB_ALLY_PCT, BACKSTAB_BASE_MILLI, BACKSTAB_BASE_POTENCY_PCT, BACKSTAB_PER_LEVEL_MILLI,
    BACKSTAB_POTENCY_PER_STEP_PCT, BACKSTAB_POTENCY_STEP_LEVELS, BACKSTAB_TALENT_MILLI,
};

/// Innate Backstab Agility multiplier in thousandths at `hero_level` (1-based).
/// Base `0.55 + 0.05 * hero_level`, plus `+0.30` with L20 talent `special_bonus_unique_riki_1`.
pub const fn backstab_multiplier_milli(hero_level: u8, has_talent: bool) -> i32 {
    assert!(hero_level >= 1);
    let base = BACKSTAB_BASE_MILLI + BACKSTAB_PER_LEVEL_MILLI * (hero_level as i32);
    if has_talent {
        base + BACKSTAB_TALENT_MILLI
    } else {
        base
    }
}

/// Separate Physical damage instance dealt by innate Backstab for `agility` at `hero_level`.
/// Works on allied denies at `30%` effectiveness (`ally_deny = true`).
pub const fn backstab_damage(
    agility: Fixed,
    hero_level: u8,
    has_talent: bool,
    ally_deny: bool,
) -> Fixed {
    if agility.raw <= 0 {
        return Fixed::ZERO;
    }
    let multiplier = backstab_multiplier_milli(hero_level, has_talent) as i64;
    let share_pct = if ally_deny { BACKSTAB_ALLY_PCT } else { 100 } as i64;
    let scaled = (agility.raw as i64) * multiplier * share_pct / 100_000;
    assert!(scaled <= i32::MAX as i64);
    Fixed { raw: scaled as i32 }
}

/// Bonus Item Potency in basis points granted on Backstab attacks (`+10%`, `+10%` per 15 hero levels).
pub const fn backstab_bonus_potency_bp(hero_level: u8) -> i32 {
    assert!(hero_level >= 1);
    let steps = (hero_level / BACKSTAB_POTENCY_STEP_LEVELS) as i32;
    (BACKSTAB_BASE_POTENCY_PCT + BACKSTAB_POTENCY_PER_STEP_PCT * steps) * 100
}

/// Attack damage dealt by each Tricks of the Trade strike: fixed `attack_damage` plus
/// `base_dmg_pct`% of Riki's base attack damage (from L15 talent).
pub const fn tricks_of_the_trade_damage(
    fixed_damage: i32,
    base_attack_damage: i32,
    base_dmg_pct: i32,
) -> i32 {
    fixed_damage + base_attack_damage * base_dmg_pct / 100
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{HEROES, RIKI, RIKI_TALENTS, Talent};
    use dotaoss_proto::{Attribute, HeroId};

    #[test]
    fn riki_body_stats_match_dota_742a() {
        assert_eq!(HEROES[HeroId::RIKI.0 as usize].id, HeroId::RIKI);
        assert_eq!(RIKI.primary, Some(Attribute::Agility));
        assert_eq!(RIKI.attack_speed, 90);
        assert_eq!(RIKI.attack_time, 1700);
        assert_eq!(RIKI.attack_point, 300);
        assert_eq!(RIKI.attack_range, 150);
        assert_eq!(RIKI.acquisition, 600);
        assert_eq!(RIKI.damage, 22);
        assert_eq!(RIKI.damage_spread, 4);
        assert_eq!(RIKI.armor, 0);
        assert_eq!(RIKI.move_speed, 315);
        assert_eq!(RIKI.day_vision, 1800);
        assert_eq!(RIKI.night_vision, 800);
        assert_eq!(RIKI.attributes.strength, Fixed::from_int(18));
        assert_eq!(RIKI.attributes.agility, Fixed::from_int(26));
        assert_eq!(RIKI.attributes.intelligence, Fixed::from_int(14));
        assert_eq!(RIKI_TALENTS[0], Talent::CloakAndDaggerMoveSpeed);
        assert_eq!(RIKI_TALENTS[7], Talent::TricksOfTheTradeCooldown);
    }

    #[test]
    fn riki_backstab_and_tricks_formulas() {
        // L1: 0.55 + 0.05 = 0.60 * 30 AGI = 18
        assert_eq!(backstab_multiplier_milli(1, false), 600);
        assert_eq!(
            backstab_damage(Fixed::from_int(30), 1, false, false),
            Fixed::from_int(18)
        );
        // Ally deny: 30% of 18 = 5.4
        assert_eq!(
            backstab_damage(Fixed::from_int(30), 1, false, true),
            Fixed::from_ratio(54, 10)
        );
        // L20 with talent: (0.55 + 1.00 + 0.30) = 1.85 * 100 = 185
        assert_eq!(backstab_multiplier_milli(20, true), 1850);
        assert_eq!(
            backstab_damage(Fixed::from_int(100), 20, true, false),
            Fixed::from_int(185)
        );
        // Potency: +10% (1000 bp) at L1-14, +20% (2000 bp) at L15-29, +30% (3000 bp) at L30
        assert_eq!(backstab_bonus_potency_bp(1), 1000);
        assert_eq!(backstab_bonus_potency_bp(15), 2000);
        assert_eq!(backstab_bonus_potency_bp(30), 3000);
        // Tricks of the Trade: 100 fixed + 15% of 100 base = 115
        assert_eq!(tricks_of_the_trade_damage(100, 100, 0), 100);
        assert_eq!(tricks_of_the_trade_damage(100, 100, 15), 115);
    }
}
