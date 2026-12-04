//! Pure functions of Queen of Pain's abilities, shared between server and clients.

/// Positive slow magnitude (percent) of Shadow Strike at `ticks_left` of `ticks_total`:
/// decays linearly from `initial_slow_pct` down to `0` over the debuff duration.
pub const fn shadow_strike_slow_pct(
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
    ((initial_slow_pct as i64) * (clamped as i64) / (ticks_total as i64)) as i32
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
    use bota_proto::{Attribute, Fixed, HeroId};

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
        assert_eq!(shadow_strike_slow_pct(55, 390, 390), 55);
        assert_eq!(shadow_strike_slow_pct(55, 195, 390), 27);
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
