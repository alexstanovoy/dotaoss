//! Virtual monotonic timestamp in nanoseconds (`MonoTime(u64)`).
//!
//! Used by `dotaoss_wire::memory`, `dotaoss_wire::server::{Allowance, Conn, Writer}`, and
//! deterministic host tests so transport timers, idle timeouts, ping schedules, and flood
//! allowances run without `std::time::Instant`.

use core::ops::{Add, Sub};
use core::time::Duration;

/// Monotonic timestamp in nanoseconds relative to an arbitrary host epoch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MonoTime(pub u64);

impl MonoTime {
    /// Epoch timestamp (`0 ns`).
    pub const ZERO: Self = Self(0);

    /// Construct from nanoseconds since epoch.
    #[inline]
    pub const fn from_nanos(nanos: u64) -> Self {
        Self(nanos)
    }

    /// Construct from milliseconds since epoch (saturating on overflow).
    #[inline]
    pub const fn from_millis(millis: u64) -> Self {
        Self(millis.saturating_mul(1_000_000))
    }

    /// Construct from seconds since epoch (saturating on overflow).
    #[inline]
    pub const fn from_secs(secs: u64) -> Self {
        Self(secs.saturating_mul(1_000_000_000))
    }

    /// Raw nanoseconds since epoch.
    #[inline]
    pub const fn as_nanos(self) -> u64 {
        self.0
    }

    /// Add `duration`, returning `None` if the result overflows `u64` nanoseconds (~584 years).
    #[inline]
    pub fn checked_add(self, duration: Duration) -> Option<Self> {
        let add = u64::try_from(duration.as_nanos()).ok()?;
        self.0.checked_add(add).map(Self)
    }

    /// Add `duration`, saturating at `u64::MAX`.
    #[inline]
    pub fn saturating_add(self, duration: Duration) -> Self {
        let add = u64::try_from(duration.as_nanos()).unwrap_or(u64::MAX);
        Self(self.0.saturating_add(add))
    }

    /// Subtract `duration`, returning `None` if it precedes [`Self::ZERO`].
    #[inline]
    pub fn checked_sub(self, duration: Duration) -> Option<Self> {
        let sub = u64::try_from(duration.as_nanos()).ok()?;
        self.0.checked_sub(sub).map(Self)
    }

    /// Subtract `duration`, saturating at [`Self::ZERO`].
    #[inline]
    pub fn saturating_sub(self, duration: Duration) -> Self {
        let sub = u64::try_from(duration.as_nanos()).unwrap_or(u64::MAX);
        Self(self.0.saturating_sub(sub))
    }

    /// Elapsed duration from `earlier` to `self`, or [`Duration::ZERO`] if `self < earlier`.
    #[inline]
    pub const fn saturating_duration_since(self, earlier: Self) -> Duration {
        Duration::from_nanos(self.0.saturating_sub(earlier.0))
    }

    /// Elapsed duration from `earlier` to `self`, or `None` if `self < earlier`.
    #[inline]
    pub const fn checked_duration_since(self, earlier: Self) -> Option<Duration> {
        match self.0.checked_sub(earlier.0) {
            Some(diff) => Some(Duration::from_nanos(diff)),
            None => None,
        }
    }
}

impl Add<Duration> for MonoTime {
    type Output = Self;

    #[inline]
    fn add(self, rhs: Duration) -> Self::Output {
        self.saturating_add(rhs)
    }
}

impl Sub<Duration> for MonoTime {
    type Output = Self;

    #[inline]
    fn sub(self, rhs: Duration) -> Self::Output {
        self.saturating_sub(rhs)
    }
}

impl Sub<MonoTime> for MonoTime {
    type Output = Duration;

    #[inline]
    fn sub(self, rhs: MonoTime) -> Self::Output {
        self.saturating_duration_since(rhs)
    }
}

/// Process-wide monotonic wall-clock bridge for live OS socket threads.
///
/// In-memory and deterministic host tests bypass this completely and supply [`MonoTime`] directly.
#[cfg(all(feature = "server", not(target_arch = "wasm32")))]
pub struct WallClock;

#[cfg(all(feature = "server", not(target_arch = "wasm32")))]
impl WallClock {
    fn origin() -> std::time::Instant {
        static ORIGIN: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        *ORIGIN.get_or_init(std::time::Instant::now)
    }

    /// Current live wall-clock timestamp relative to the process origin.
    #[inline]
    pub fn now() -> MonoTime {
        MonoTime::ZERO.saturating_add(Self::origin().elapsed())
    }

    /// Convert a live [`MonoTime`] back to the corresponding [`std::time::Instant`] for OS timers.
    #[inline]
    pub fn to_instant(at: MonoTime) -> Option<std::time::Instant> {
        Self::origin().checked_add(Duration::from_nanos(at.0))
    }
}
