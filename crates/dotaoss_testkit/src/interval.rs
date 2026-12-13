//! Closed expectations for protocol observations. Bounds are computed once, before
//! seeing the result. Retain the calculation for diagnostics and the oracle export.

use std::fmt::Debug;
use std::ops::RangeInclusive;
use std::time::Duration;

use dotaoss_proto::{Fixed, Ticks};

use crate::{TestServer, UnitSnap, ticks_to_duration};

#[derive(Clone, Copy, Debug)]
pub enum Rounding {
    Floor,
    Ceil,
    HalfUp,
}

impl Rounding {
    fn divide(self, numerator: i128, denominator: i128) -> i128 {
        let offset = match self {
            Self::Floor => 0,
            Self::Ceil => denominator - 1,
            Self::HalfUp => denominator / 2,
        };
        (numerator + offset).div_euclid(denominator)
    }
}

#[derive(Clone, Debug)]
#[must_use]
pub struct Interval<T> {
    bounds: RangeInclusive<T>,
    derivation: String,
}

impl<T: Copy + PartialOrd + Debug> Interval<T> {
    pub fn exact(value: T) -> Self {
        Self {
            bounds: value..=value,
            derivation: "exact".into(),
        }
    }

    /// Both endpoints must come from the named game data (e.g. a random bounty).
    #[track_caller]
    pub fn data(source: &str, bounds: RangeInclusive<T>) -> Self {
        assert!(!source.trim().is_empty(), "missing interval source");
        assert!(!bounds.is_empty(), "{source} has empty bounds {bounds:?}");
        Self {
            bounds,
            derivation: source.into(),
        }
    }

    #[must_use]
    pub fn contains(&self, actual: T) -> bool {
        self.bounds.contains(&actual)
    }

    #[track_caller]
    pub fn assert_contains(&self, actual: T, label: &str) {
        assert!(
            self.contains(actual),
            "{label} expected {:?} from {}, got {actual:?}",
            self.bounds,
            self.derivation
        );
    }

    pub(crate) fn endpoints(&self) -> (T, T) {
        (*self.bounds.start(), *self.bounds.end())
    }

    pub(crate) fn derivation(&self) -> &str {
        &self.derivation
    }
}

impl Interval<Duration> {
    /// Quantize the data duration first, then encode the frame count as wire time.
    #[track_caller]
    pub fn ticks(server: &TestServer, duration: Duration, rounding: Rounding) -> Self {
        let rate = server.tick_rate();
        let hz = rate.per_second();
        let scaled = i128::try_from(duration.as_nanos()).expect("Duration fits i128 nanoseconds")
            * i128::from(hz);
        let ticks = rounding.divide(scaled, 1_000_000_000);
        let value = ticks_to_duration(
            Ticks::new(u32::try_from(ticks).expect("duration exceeds match clock")),
            rate,
        );
        Self {
            bounds: value..=value,
            derivation: format!("{rounding:?}({duration:?} × {hz} Hz) = {ticks} frames"),
        }
    }
}

impl Interval<Fixed> {
    /// Apply the whole ratio once, then truncate toward zero to Q16.16.
    #[track_caller]
    pub fn ratio(base: Fixed, numerator: i32, denominator: i32) -> Self {
        assert_ne!(denominator, 0, "fixed-point ratio denominator");
        let raw = i64::from(base.raw) * i64::from(numerator) / i64::from(denominator);
        let value = Fixed {
            raw: i32::try_from(raw).expect("fixed-point ratio fits Q16.16"),
        };
        Self {
            bounds: value..=value,
            derivation: format!("Q16.16({base:?} × {numerator}/{denominator})"),
        }
    }

    /// The HUD displays the Q16.16 gain per frame multiplied by the match rate.
    #[track_caller]
    pub fn regen(server: &TestServer, per_second: Fixed, rounding: Rounding) -> Self {
        let rate = i128::from(server.tick_rate().per_second());
        let gain = rounding.divide(i128::from(per_second.raw), rate);
        let raw = i32::try_from(gain * rate).expect("regeneration fits Q16.16");
        let value = Fixed { raw };
        Self {
            bounds: value..=value,
            derivation: format!(
                "{rounding:?}({per_second:?}/s at {rate} Hz) = {gain} Q16.16 units per frame"
            ),
        }
    }

    /// Only for pending contracts that still have an unverified margin.
    #[track_caller]
    pub fn unverified_margin(center: Fixed, margin: Fixed) -> Self {
        assert!(margin >= Fixed::ZERO);
        Self {
            bounds: center - margin..=center + margin,
            derivation: format!("unverified {center:?} ± {margin:?}"),
        }
    }
}

impl Interval<i32> {
    /// A difference of independently floored snapshots can expose either adjacent
    /// integer, or just one if the exact increment is integral.
    pub fn whole_units(formula: &str, change: Fixed) -> Self {
        let floor = change.to_int();
        let ceil = floor + i32::from(change.raw % Fixed::ONE.raw != 0);
        Self {
            bounds: floor..=ceil,
            derivation: format!("floor/ceil({formula} = {change:?})"),
        }
    }

    /// Independent rolls from the same attack range, before positive reductions.
    pub fn attack_difference(attacker: &UnitSnap<'_>) -> Self {
        let (min, max) = (attacker.attack_damage_min, attacker.attack_damage_max);
        assert!(min <= max, "invalid attack roll {min}..={max}");
        Self {
            bounds: min - max..=max - min,
            derivation: format!("two attack rolls in {min}..={max}"),
        }
    }
}

impl Interval<usize> {
    /// The seeded sample must stay within 3.5 binomial standard deviations.
    /// Compare counts in units of 1/200 to keep both integer boundaries exact.
    #[track_caller]
    pub fn proc_count(trials: usize, percent: u8) -> Self {
        assert!(
            trials > 0 && percent <= 100,
            "invalid sample of {trials} trials at {percent}%"
        );
        let n = trials as u128;
        let p = u128::from(percent);
        let mean = 2 * n * p;
        let spread = (49 * n * p * (100 - p)).isqrt();
        let low = mean.saturating_sub(spread).div_ceil(200);
        let high = ((mean + spread) / 200).min(n);
        Self {
            bounds: low as usize..=high as usize,
            derivation: format!(
                "{trials} seeded trials at {percent}%, 3.5 binomial standard deviations"
            ),
        }
    }
}
