//! Pure functions of Slark's abilities, shared between server and clients.

use super::numbers::{
    DARK_PACT_PULSES, DARK_PACT_SELF_DAMAGE_PCT, ESSENCE_SHIFT_DURATION_INTERVAL,
    ESSENCE_SHIFT_DURATION_STEP_MS, POUNCE_SPEED_MILLI,
};
use crate::{Ms, rules};
use dotaoss_proto::Fixed;

/// Per-pulse Magical damage to enemies and self-damage for Dark Pact given `total_damage`.
pub const fn dark_pact_pulse_damage(total_damage: i32) -> (u16, u16) {
    let pulses = DARK_PACT_PULSES as i32;
    let enemy = total_damage / pulses;
    let self_dmg = total_damage * DARK_PACT_SELF_DAMAGE_PCT / (100 * pulses);
    (
        if enemy > 0 { enemy as u16 } else { 0 },
        if self_dmg > 0 { self_dmg as u16 } else { 0 },
    )
}

/// Pounce leap distance per simulation tick: `933.33 u/s / 30 Hz` normally (`700u` in `0.75s`),
/// or `1200 u/s / 30 Hz` (`40 u/tick`) with Aghanim's Scepter (`900u` in `0.75s`).
pub const fn pounce_step_per_tick(scepter: bool) -> Fixed {
    let speed_milli = if scepter {
        1_200_000
    } else {
        POUNCE_SPEED_MILLI
    };
    Fixed::from_ratio(speed_milli, 1000 * rules::TICKS_PER_SECOND as i32)
}

/// Essence Shift stack duration in ticks: `base_ms + 2500ms * hero_level` (`10 + 2.5 * level`s,
/// plus `+20s` when the L20 duration talent is learned).
pub const fn essence_shift_duration_ticks(base_ms: u32, hero_level: u8) -> u32 {
    let steps = (hero_level / ESSENCE_SHIFT_DURATION_INTERVAL) as u32;
    let total_ms = base_ms + (ESSENCE_SHIFT_DURATION_STEP_MS as u32) * steps;
    Ms(total_ms).ticks()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{HEROES, SLARK, SLARK_TALENTS, Talent};
    use dotaoss_proto::{Attribute, HeroId};

    #[test]
    fn slark_body_stats_match_dota_742() {
        assert_eq!(HEROES[HeroId::SLARK.0 as usize].id, HeroId::SLARK);
        assert_eq!(SLARK.primary, Some(Attribute::Agility));
        assert_eq!(SLARK.attack_speed, 120);
        assert_eq!(SLARK.attack_time, 1700);
        assert_eq!(SLARK.attack_point, 500);
        assert_eq!(SLARK.attack_range, 150);
        assert_eq!(SLARK.move_speed, 300);
        assert_eq!(SLARK.day_vision, 1800);
        assert_eq!(SLARK.night_vision, 1800);
        assert_eq!(SLARK_TALENTS[0], Talent::PounceLeashDuration);
        assert_eq!(SLARK_TALENTS[7], Talent::ShadowDanceDuration);
    }

    #[test]
    fn slark_formulas_match_742() {
        assert_eq!(dark_pact_pulse_damage(300), (30, 9));
        assert_eq!(dark_pact_pulse_damage(370), (37, 11));
        assert_eq!(
            pounce_step_per_tick(false),
            Fixed::from_ratio(933_330, 30_000)
        );
        assert_eq!(pounce_step_per_tick(true), Fixed::from_int(40));
        assert_eq!(essence_shift_duration_ticks(10_000, 1), 375); // 12.5s * 30
        assert_eq!(essence_shift_duration_ticks(30_000, 20), 2400); // 80s * 30
    }
}
