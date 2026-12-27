//! Unit-typed rate wrappers that prevent mixing per-second script quantities with per-tick
//! simulation deltas at compile time.

use dotaoss_proto::{Fixed, TickRate};

use crate::Dec;

/// A quantity per second, stored in thousandths (matching Dota script [`Dec`] precision).
///
/// Converting to a simulation-tick delta requires an explicit [`Self::per_tick`] or
/// [`Self::per_tick_at`] call, preventing a per-second script value from being passed directly
/// where a per-tick rate is expected.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PerSecond(i32);

impl PerSecond {
    /// Zero per second.
    pub const ZERO: Self = Self(0);

    /// Constructs a per-second rate from a script [`Dec`] value (thousandths per second).
    #[must_use]
    pub const fn from_dec(value: Dec) -> Self {
        Self(value.0)
    }

    /// Constructs a per-second rate from raw thousandths per second.
    #[must_use]
    pub(crate) const fn from_milli(milli: i32) -> Self {
        Self(milli)
    }

    /// Raw thousandths per second.
    #[must_use]
    pub const fn milli(self) -> i32 {
        self.0
    }

    /// The underlying script decimal value (per second).
    #[must_use]
    pub const fn as_dec(self) -> Dec {
        Dec(self.0)
    }

    /// Converts this per-second rate into a per-tick rate at Dota's 30 Hz tick rate.
    #[must_use]
    pub const fn per_tick(self) -> PerTick {
        self.per_tick_at(TickRate::DOTA)
    }

    /// Converts this per-second rate into a per-tick rate at `rate`.
    #[must_use]
    pub const fn per_tick_at(self, rate: TickRate) -> PerTick {
        PerTick(Fixed::from_ratio(self.0, 1000 * rate.per_second() as i32))
    }
}

/// A quantity applied once per simulation tick, stored as [`Fixed`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PerTick(Fixed);

impl PerTick {
    /// Zero per tick.
    pub const ZERO: Self = Self(Fixed::ZERO);

    /// Wraps an already-per-tick [`Fixed`] value.
    #[must_use]
    pub const fn from_fixed(value: Fixed) -> Self {
        Self(value)
    }

    /// Returns the underlying per-tick [`Fixed`] delta.
    #[must_use]
    pub const fn fixed(self) -> Fixed {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn per_second_matches_exact_per_tick_ratio() {
        let regen = PerSecond::from_dec(Dec::of("0.25"));
        assert_eq!(regen.milli(), 250);
        assert_eq!(regen.as_dec(), Dec::of("0.25"));
        assert_eq!(regen.per_tick().fixed(), Fixed::from_ratio(250, 30_000));
        assert_eq!(
            regen.per_tick_at(TickRate::DOTA).fixed(),
            crate::per_tick_of(Dec::of("0.25"))
        );
    }

    #[test]
    fn per_second_is_distinct_from_raw_fixed_per_tick() {
        let rate = PerSecond::from_dec(Dec::of("0.25"));
        let per_tick = rate.per_tick().fixed();
        let per_sec_as_fixed = crate::fixed(Dec::of("0.25"));
        // 0.25/s is 30x smaller per tick than 0.25/tick (16384 / 30 = 546 raw fixed units/tick).
        assert_ne!(per_tick, per_sec_as_fixed);
        assert_eq!(per_sec_as_fixed.raw, 16_384);
        assert_eq!(per_tick.raw, 546);
        assert!((per_sec_as_fixed.raw - per_tick.raw * 30).abs() < 30);
    }
}
