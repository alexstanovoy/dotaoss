//! What status resistance and debuff amplification do to a duration.

use super::Resist;
use crate::rules::NOMINAL_BP;

/// How long a duration of `ticks` holds on a wearer with `status_resist_bp` of status resistance (negative
/// values lengthen it) under the caster's `debuff_amp_pct`: `ticks * (1 - SR) * (1 + DA)` for a
/// [`Resist::Scaled`] effect, `ticks` untouched for a [`Resist::Fixed`] one. A scaled duration keeps one tick at least.
///
/// Whoever fires a resisted effect later (a countdown's stun, a pulse's slow) calls this for it then, with its
/// own policy, so that a carrier whose lifetime is [`Resist::Fixed`] still has each beat resisted on its own.
pub fn resisted_ticks(
    policy: Resist,
    status_resist_bp: i32,
    debuff_amp_pct: i32,
    ticks: u32,
) -> u32 {
    match policy {
        Resist::Fixed => ticks,
        Resist::Scaled => {
            let resist = status_resist_bp.clamp(-NOMINAL_BP, NOMINAL_BP - 1);
            let kept = i64::from(ticks)
                * i64::from(NOMINAL_BP - resist)
                * i64::from((100 + debuff_amp_pct).max(1))
                / (i64::from(NOMINAL_BP) * 100);
            kept.max(1) as u32
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fixed_duration_ignores_resistance_and_amplification() {
        assert_eq!(resisted_ticks(Resist::Fixed, 5_000, 30, 120), 120);
    }

    #[test]
    fn a_scaled_duration_loses_the_share_the_wearer_resists() {
        assert_eq!(resisted_ticks(Resist::Scaled, 5_000, 0, 120), 60);
    }

    #[test]
    fn negative_resistance_lengthens_a_scaled_duration() {
        assert_eq!(resisted_ticks(Resist::Scaled, -2_500, 0, 120), 150);
    }

    #[test]
    fn debuff_amplification_lengthens_a_scaled_duration_after_resistance() {
        assert_eq!(resisted_ticks(Resist::Scaled, 5_000, 20, 100), 60);
    }

    #[test]
    fn a_scaled_duration_keeps_one_tick_whatever_the_resistance() {
        assert_eq!(resisted_ticks(Resist::Scaled, 100_000, 0, 3), 1);
    }
}
