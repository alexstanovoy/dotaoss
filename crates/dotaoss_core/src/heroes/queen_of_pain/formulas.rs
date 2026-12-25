//! Pure functions of Queen of Pain's abilities, shared between server and clients.

/// Positive slow magnitude in basis points (`100 bp = 1%`) of Shadow Strike at `ticks_left`
/// of `ticks_total`: holds full `initial_slow_pct` for `[0, 1.0s)`, then decays once per
/// `1.0s` (`30` ticks) via `slow *= factor; factor *= 0.985` starting at `factor = 0.815`.
pub const fn shadow_strike_slow_bp(
    initial_slow_pct: i32,
    ticks_left: u32,
    ticks_total: u32,
) -> i32 {
    if initial_slow_pct <= 0 || ticks_left == 0 || ticks_total == 0 {
        return 0;
    }
    let clamped = if ticks_left > ticks_total {
        ticks_total
    } else {
        ticks_left
    };
    let elapsed = ticks_total - clamped;
    let steps = elapsed / crate::rules::TICKS_PER_SECOND;
    const SCALE: u128 = 1_000_000_000;
    let mut slow: u128 = (initial_slow_pct as u128) * 100 * SCALE;
    let mut factor: u128 = 815 * (SCALE / 1000);
    let mut i = 0;
    // The steps are as many as the time says, and a recording may say anything: a slow that is
    // gone stays gone.
    while i < steps && slow > 0 {
        slow = (slow * factor + SCALE / 2) / SCALE;
        factor = (factor * 985 + 500) / 1000;
        i += 1;
    }
    ((slow + SCALE / 2) / SCALE) as i32
}

/// Positive slow magnitude (percent, rounded to nearest integer) of Shadow Strike at `ticks_left`
/// of `ticks_total`.
pub const fn shadow_strike_slow_pct(
    initial_slow_pct: i32,
    ticks_left: u32,
    ticks_total: u32,
) -> i32 {
    (shadow_strike_slow_bp(initial_slow_pct, ticks_left, ticks_total) + 50) / 100
}

/// Fixed-point damage for beat `beat_index` (`0..total_beats`) of Sonic Wave so that
/// summing all beats equals `total_damage` with zero rounding loss.
///
/// Extra beats (`beat_index >= total_beats`, e.g. from debuff duration amplification) continue
/// at the same `total_damage / total_beats` rate via `beat_index % total_beats`.
pub fn sonic_wave_tick_damage(
    total_damage: i32,
    beat_index: u32,
    total_beats: u32,
) -> crate::Damage {
    if total_damage <= 0 || total_beats == 0 {
        return crate::Damage::ZERO;
    }
    let idx = i64::from(beat_index % total_beats);
    crate::Damage::whole(total_damage).slice(idx, idx + 1, i64::from(total_beats))
}

/// Succubus spell lifesteal in basis points (`100 bp = 1%`) at `distance` world units
/// between Queen of Pain and the damaged enemy:
/// `close_pct * 100` at `distance <= close_radius`, `far_pct * 100` at `distance >= max_radius`,
/// linearly interpolated in between.
pub const fn succubus_lifesteal_bp(
    distance: i32,
    close_radius: i32,
    max_radius: i32,
    close_pct: i32,
    far_pct: i32,
) -> i32 {
    let (numerator, denominator) = succubus_lifesteal_pct_ratio(
        distance as i64,
        close_radius as i64,
        max_radius as i64,
        close_pct,
        far_pct,
    );
    (numerator * 100 / denominator) as i32
}

/// The same proximity curve as an exact percentage ratio. The three distances
/// use the same unit, which can be raw fixed-point units for precise hits.
pub const fn succubus_lifesteal_pct_ratio(
    distance: i64,
    close_radius: i64,
    max_radius: i64,
    close_pct: i32,
    far_pct: i32,
) -> (i64, i64) {
    if distance <= close_radius || max_radius <= close_radius {
        return (close_pct as i64, 1);
    }
    if distance >= max_radius {
        return (far_pct as i64, 1);
    }
    let span = max_radius - close_radius;
    let remaining = max_radius - distance;
    let far = far_pct as i64;
    (far * span + (close_pct as i64 - far) * remaining, span)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{HEROES, QUEEN_OF_PAIN, QUEEN_OF_PAIN_TALENTS, Talent};
    use dotaoss_proto::{Attribute, Fixed, HeroId};

    /// Counted by the compiler, which refuses a loop that runs as long as the time says.
    #[test]
    fn shadow_strike_is_gone_at_once_however_long_it_has_been_worn() {
        const WORN_FOREVER: i32 = shadow_strike_slow_bp(60, 1, u32::MAX);
        assert_eq!(WORN_FOREVER, 0);
        const WORN_AT_ALL: i32 = shadow_strike_slow_bp(60, u32::MAX, u32::MAX);
        assert_eq!(WORN_AT_ALL, 6_000);
    }

    #[test]
    fn qop_body_stats_match_dota_742() {
        assert_eq!(
            HEROES[HeroId::QUEEN_OF_PAIN.0 as usize].id,
            HeroId::QUEEN_OF_PAIN
        );
        assert_eq!(QUEEN_OF_PAIN.primary, Some(Attribute::Intelligence));
        assert_eq!(QUEEN_OF_PAIN.attack_speed, 100);
        assert_eq!(QUEEN_OF_PAIN.attack_time, 1500);
        assert_eq!(QUEEN_OF_PAIN.attack_point, 560);
        assert_eq!(QUEEN_OF_PAIN.attack_range, 550);
        assert_eq!(QUEEN_OF_PAIN.acquisition, 800);
        assert_eq!(QUEEN_OF_PAIN.projectile_speed, Some(1500));
        assert_eq!(QUEEN_OF_PAIN.damage, 26);
        assert_eq!(QUEEN_OF_PAIN.damage_spread, 6);
        assert_eq!(QUEEN_OF_PAIN.armor, 0);
        assert_eq!(QUEEN_OF_PAIN.move_speed, 290);
        assert_eq!(QUEEN_OF_PAIN.day_vision, 1800);
        assert_eq!(QUEEN_OF_PAIN.night_vision, 800);
        assert_eq!(QUEEN_OF_PAIN.attributes.strength, Fixed::from_int(20));
        assert_eq!(QUEEN_OF_PAIN.attributes.agility, Fixed::from_int(20));
        assert_eq!(QUEEN_OF_PAIN.attributes.intelligence, Fixed::from_int(25));
    }

    #[test]
    fn qop_formulas_and_talents_match_dota_742() {
        assert_eq!(shadow_strike_slow_bp(55, 390, 390), 5500);
        assert_eq!(shadow_strike_slow_bp(55, 360, 390), 4483);
        assert_eq!(shadow_strike_slow_bp(55, 330, 390), 3598);
        assert_eq!(shadow_strike_slow_bp(55, 300, 390), 2845);
        assert_eq!(shadow_strike_slow_bp(55, 270, 390), 2216);
        assert_eq!(shadow_strike_slow_pct(55, 390, 390), 55);
        assert_eq!(shadow_strike_slow_pct(55, 195, 390), 13);
        assert_eq!(shadow_strike_slow_pct(55, 0, 390), 0);

        for (total, per_tick) in [
            (325, Some(25)),
            (455, Some(35)),
            (585, Some(45)),
            (800, None),
        ] {
            let ticks: Vec<_> = (0..13)
                .map(|i| sonic_wave_tick_damage(total, i, 13))
                .collect();
            if let Some(expected) = per_tick {
                let expected_damage = crate::Damage::whole(expected);
                assert!(
                    ticks.iter().all(|&d| d == expected_damage),
                    "exact {expected}/tick for {total}"
                );
                assert_eq!(
                    sonic_wave_tick_damage(total, 13, 13),
                    expected_damage,
                    "debuff-amped extra beat ticks at exact {expected}/tick for {total}"
                );
                assert_eq!(
                    sonic_wave_tick_damage(total, 14, 13),
                    expected_damage,
                    "debuff-amped 15th beat ticks at exact {expected}/tick for {total}"
                );
            } else {
                // The level-25 budget of 800 over thirteen beats reports 62 each.
                assert!(ticks.iter().all(|beat| beat.ceil() == 62));
            }
            let sum = ticks
                .into_iter()
                .fold(crate::Damage::ZERO, crate::Damage::saturating_add);
            assert_eq!(sum, crate::Damage::whole(total), "exact sum for {total}");
        }

        assert_eq!(succubus_lifesteal_bp(0, 150, 800, 17, 3), 1700);
        assert_eq!(succubus_lifesteal_bp(150, 150, 800, 17, 3), 1700);
        assert_eq!(succubus_lifesteal_bp(475, 150, 800, 17, 3), 1000);
        assert_eq!(succubus_lifesteal_bp(800, 150, 800, 17, 3), 300);
        assert_eq!(succubus_lifesteal_bp(1200, 150, 800, 17, 3), 300);

        assert_eq!(QUEEN_OF_PAIN_TALENTS[0], Talent::Strength7);
        assert_eq!(QUEEN_OF_PAIN_TALENTS[1], Talent::ShadowStrikeAttackSpeed);
        assert_eq!(QUEEN_OF_PAIN_TALENTS[2], Talent::AttackDamage35);
        assert_eq!(QUEEN_OF_PAIN_TALENTS[3], Talent::ShadowStrikeInterval);
        assert_eq!(QUEEN_OF_PAIN_TALENTS[4], Talent::SonicWaveCooldown);
        assert_eq!(QUEEN_OF_PAIN_TALENTS[5], Talent::ScreamOfPainDamage);
        assert_eq!(QUEEN_OF_PAIN_TALENTS[6], Talent::SonicWaveDamage);
        assert_eq!(QUEEN_OF_PAIN_TALENTS[7], Talent::QopBlinkCooldown);
    }
}
