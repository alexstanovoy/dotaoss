//! Virtual monotonic timestamp in nanoseconds (`MonoTime(u64)`) and unified clock sources.
//!
//! Used by `dotaoss_wire::memory`, `dotaoss_wire::server::{Allowance, Conn, Writer}`,
//! `dotaoss_server::{game_loop, outside}`, and deterministic host tests so transport timers,
//! idle timeouts, ping schedules, time limits, and flood allowances share one time vocabulary
//! without ad-hoc `std::time::Instant` clocks.

use core::ops::{Add, Sub};
use core::time::Duration;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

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

/// Shared virtual monotonic clock (`MonoTime` in nanoseconds) driven explicitly by tests.
///
/// Every clone observes the same atomic timestamp so a test thread can move time while a
/// host or transport reads [`Self::now`].
#[derive(Clone, Debug, Default)]
pub struct VirtualClock(Arc<AtomicU64>);

impl VirtualClock {
    /// A virtual clock starting at [`MonoTime::ZERO`].
    #[must_use]
    pub fn new() -> Self {
        Self::at(MonoTime::ZERO)
    }

    /// A virtual clock starting at `now`.
    #[must_use]
    pub fn at(now: MonoTime) -> Self {
        Self(Arc::new(AtomicU64::new(now.as_nanos())))
    }

    /// Current virtual timestamp.
    #[must_use]
    #[inline]
    pub fn now(&self) -> MonoTime {
        MonoTime::from_nanos(self.0.load(Ordering::SeqCst))
    }

    /// Sets the virtual clock to `at`.
    #[inline]
    pub fn set(&self, at: MonoTime) {
        self.0.store(at.as_nanos(), Ordering::SeqCst);
    }

    /// Sets the virtual clock to `elapsed` after [`MonoTime::ZERO`].
    #[inline]
    pub fn set_elapsed(&self, elapsed: Duration) {
        self.set(MonoTime::ZERO.saturating_add(elapsed));
    }

    /// Advances the virtual clock by `delta`, saturating at `u64::MAX` nanoseconds, and returns
    /// the resulting timestamp.
    #[inline]
    pub fn advance(&self, delta: Duration) -> MonoTime {
        let add = u64::try_from(delta.as_nanos()).unwrap_or(u64::MAX);
        let result = self
            .0
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |current| {
                Some(current.saturating_add(add))
            });
        let previous = match result {
            Ok(previous) | Err(previous) => previous,
        };
        MonoTime::from_nanos(previous.saturating_add(add))
    }
}

/// Source of [`MonoTime`] timestamps: either the process wall clock or a shared [`VirtualClock`].
#[cfg(all(feature = "server", not(target_arch = "wasm32")))]
#[derive(Clone, Debug, Default)]
pub enum Clock {
    /// Process-wide monotonic wall clock ([`WallClock`]).
    #[default]
    Wall,
    /// Explicitly driven virtual clock for deterministic tests.
    Virtual(VirtualClock),
}

#[cfg(all(feature = "server", not(target_arch = "wasm32")))]
impl Clock {
    /// Current timestamp from this clock.
    #[must_use]
    #[inline]
    pub fn now(&self) -> MonoTime {
        match self {
            Self::Wall => WallClock::now(),
            Self::Virtual(clock) => clock.now(),
        }
    }

    /// Whether this clock advances automatically with wall-clock time.
    #[must_use]
    #[inline]
    pub const fn is_wall(&self) -> bool {
        matches!(self, Self::Wall)
    }

    /// Whether this clock is driven explicitly via [`VirtualClock`].
    #[must_use]
    #[inline]
    pub const fn is_virtual(&self) -> bool {
        matches!(self, Self::Virtual(_))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn virtual_clock_shares_nanosecond_timestamps_across_clones() {
        let clock = VirtualClock::new();
        let peer = clock.clone();
        assert_eq!(clock.now(), MonoTime::ZERO);

        let after_ms = clock.advance(Duration::from_millis(250));
        assert_eq!(after_ms, MonoTime::from_millis(250));
        assert_eq!(peer.now(), MonoTime::from_millis(250));

        peer.set_elapsed(Duration::from_nanos(1_500_000_042));
        assert_eq!(clock.now(), MonoTime::from_nanos(1_500_000_042));

        clock.set(MonoTime::from_secs(5));
        assert_eq!(peer.now(), MonoTime::from_secs(5));
    }

    #[cfg(all(feature = "server", not(target_arch = "wasm32")))]
    #[test]
    fn clock_distinguishes_wall_and_virtual_sources() {
        let wall = Clock::Wall;
        assert!(wall.is_wall());
        assert!(!wall.is_virtual());
        let first = wall.now();
        let second = wall.now();
        assert!(second >= first);

        let vclock = VirtualClock::at(MonoTime::from_secs(10));
        let virtual_clock = Clock::Virtual(vclock.clone());
        assert!(!virtual_clock.is_wall());
        assert!(virtual_clock.is_virtual());
        assert_eq!(virtual_clock.now(), MonoTime::from_secs(10));
        vclock.advance(Duration::from_secs(3));
        assert_eq!(virtual_clock.now(), MonoTime::from_secs(13));
    }
}
