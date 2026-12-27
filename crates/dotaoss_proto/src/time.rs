//! Simulation time. A match has one game rate, independent of how often a host steps it.

use core::{fmt, num::NonZeroU16};

use serde::{Deserialize, Serialize};

use crate::NumberError;

/// An instant counted from match creation.
#[derive(
    Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
pub struct Tick(u32);

impl Tick {
    pub const ZERO: Self = Self(0);

    pub const fn new(index: u32) -> Self {
        Self(index)
    }

    pub const fn index(self) -> u32 {
        self.0
    }

    pub const fn next(self) -> Option<Self> {
        self.after(Ticks(1))
    }

    pub const fn after(self, span: Ticks) -> Option<Self> {
        match self.0.checked_add(span.0) {
            Some(index) => Some(Self(index)),
            None => None,
        }
    }

    #[must_use]
    pub const fn saturating_add(self, span: Ticks) -> Self {
        Self(self.0.saturating_add(span.0))
    }

    pub const fn since(self, earlier: Self) -> Option<Ticks> {
        match self.0.checked_sub(earlier.0) {
            Some(count) => Some(Ticks(count)),
            None => None,
        }
    }

    #[must_use]
    pub const fn saturating_since(self, earlier: Self) -> Ticks {
        Ticks(self.0.saturating_sub(earlier.0))
    }
}

/// Signed reading of the game clock relative to the horn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GameTick(i32);

impl GameTick {
    pub const fn from_since_horn(ticks: i32) -> Self {
        Self(ticks)
    }

    pub const fn since_horn(self) -> i32 {
        self.0
    }
}

/// Duration on the match's tick grid.
#[derive(
    Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
pub struct Ticks(u32);

impl Ticks {
    pub const ZERO: Self = Self(0);

    pub const fn new(count: u32) -> Self {
        Self(count)
    }

    pub const fn count(self) -> u32 {
        self.0
    }

    pub const fn is_zero(self) -> bool {
        self.0 == 0
    }

    #[must_use]
    pub const fn saturating_add(self, other: Self) -> Self {
        Self(self.0.saturating_add(other.0))
    }

    #[must_use]
    pub const fn saturating_sub(self, other: Self) -> Self {
        Self(self.0.saturating_sub(other.0))
    }
}

/// Exact game duration before quantization.
#[derive(
    Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
pub struct GameSpan(u32);

/// A place on the animation clock, one thousandth of a simulation tick.
///
/// No arithmetic with [`Ticks`] exists: conversions between beats and ticks are explicit so
/// animation progress can never be divided or added as whole ticks by accident.
#[derive(
    Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
pub struct Beat(u64);

impl Beat {
    pub const ZERO: Self = Self(0);
    pub const PER_TICK: u64 = 1_000;

    /// The beat at the start of `tick`.
    pub const fn at(tick: Tick) -> Self {
        Self((tick.index() as u64).saturating_mul(Self::PER_TICK))
    }

    pub const fn new(beats: u64) -> Self {
        Self(beats)
    }

    pub const fn get(self) -> u64 {
        self.0
    }

    /// Beats elapsed at the start of `now` since this beat.
    pub const fn until(self, now: Tick) -> u64 {
        Self::at(now).0.saturating_sub(self.0)
    }
}

impl GameSpan {
    pub const ZERO: Self = Self(0);

    pub const fn from_millis(ms: u32) -> Self {
        Self(ms)
    }

    pub const fn from_secs(secs: u32) -> Result<Self, NumberError> {
        match secs.checked_mul(1000) {
            Some(ms) => Ok(Self(ms)),
            None => Err(NumberError::Overflow),
        }
    }

    pub const fn millis(self) -> u32 {
        self.0
    }

    pub const fn is_zero(self) -> bool {
        self.0 == 0
    }
}

/// The time between two beats of something that repeats, exact where it is no whole number of ticks.
///
/// It counts thirds of a millisecond: a tick at Dota's 30 Hz is 100 of them and a script's
/// millisecond 3, so both are whole. It never travels over the wire.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Period(NonZeroU16);

impl Period {
    const PER_MILLI: u32 = 3;
    const PER_SECOND: u64 = 1000 * Self::PER_MILLI as u64;
    /// What a tick at [`TickRate::DOTA`] is of [`get`](Self::get)'s unit.
    pub const PER_TICK: u64 = match Self::PER_SECOND.checked_div(TickRate::DOTA.per_second() as u64)
    {
        Some(units) => units,
        None => panic!("a match has a rate"),
    };
    /// One second.
    pub const SECOND: Self = Self::of_millis::<1000>();
    /// The longest period there is, 21.845 seconds.
    pub const MAX: Self = Self(NonZeroU16::MAX);

    /// `COUNT` whole ticks, for the literals of a rule. A period of none, or of over 655, does not
    /// build.
    pub const fn of_ticks<const COUNT: u32>() -> Self {
        const { Self::try_ticks(COUNT).expect("a period lasts 1 to 655 ticks") }
    }

    /// `MS` milliseconds, for the literals of a rule. A period of none, or of over 21845, does not
    /// build.
    pub const fn of_millis<const MS: u32>() -> Self {
        const { Self::try_millis(MS).expect("a period lasts 1 to 21845 milliseconds") }
    }

    /// `count` whole ticks, unless that is no time or longer than [`MAX`](Self::MAX).
    pub const fn try_ticks(count: u32) -> Option<Self> {
        Self::of_units(count, Self::PER_TICK)
    }

    /// `ms` milliseconds, unless that is no time or longer than [`MAX`](Self::MAX).
    pub const fn try_millis(ms: u32) -> Option<Self> {
        Self::of_units(ms, Self::PER_MILLI as u64)
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "local static bound: units is explicitly checked <= u16::MAX before cast"
    )]
    const fn of_units(count: u32, each: u64) -> Option<Self> {
        let units = (count as u64).saturating_mul(each);
        if units > u16::MAX as u64 {
            return None;
        }
        match NonZeroU16::new(units as u16) {
            Some(units) => Some(Self(units)),
            None => None,
        }
    }

    /// Thirds of a millisecond.
    pub const fn get(self) -> u16 {
        self.0.get()
    }

    /// The milliseconds it lasts, unless it is a whole number of ticks.
    pub const fn fractional_millis(self) -> Option<u32> {
        if (self.get() as u64).is_multiple_of(Self::PER_TICK) {
            return None;
        }
        (self.get() as u32).checked_div(Self::PER_MILLI)
    }

    /// The nearest whole number of ticks, half up, for a clock that counts ticks down. Zero for less
    /// than half a tick.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "local static bound: a u16 divided by a tick's 100 units"
    )]
    pub const fn nearest_ticks(self) -> u16 {
        let half = Self::PER_TICK >> 1;
        match (self.get() as u64)
            .saturating_add(half)
            .checked_div(Self::PER_TICK)
        {
            Some(ticks) => ticks as u16,
            None => 0,
        }
    }

    /// The first tick at or after its end: when the beat that follows the first is due.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "local static bound: a u16 divided by a tick's 100 units"
    )]
    pub const fn ticks_ceil(self) -> u16 {
        (self.get() as u64).div_ceil(Self::PER_TICK) as u16
    }
}

const _: () = {
    assert!(Period::PER_SECOND.is_multiple_of(TickRate::DOTA.per_second() as u64));
    assert!(Period::PER_TICK == 100);
};

/// Simulation steps per second of game time, announced at match start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TickRate(NonZeroU16);

impl TickRate {
    pub const MIN: u16 = 10;
    pub const MAX: u16 = 240;
    pub const DOTA: Self = Self(NonZeroU16::new(30).expect("30 Hz is nonzero"));

    pub const fn new(per_second: u16) -> Result<Self, TickRateError> {
        if per_second < Self::MIN {
            return Err(TickRateError::TooLow(per_second));
        }
        if per_second > Self::MAX {
            return Err(TickRateError::TooHigh(per_second));
        }
        match NonZeroU16::new(per_second) {
            Some(rate) => Ok(Self(rate)),
            None => Err(TickRateError::TooLow(per_second)),
        }
    }

    pub const fn per_second(self) -> u16 {
        self.0.get()
    }

    const fn rounded_ticks(self, millis: u64) -> u64 {
        let scaled = millis
            .saturating_mul(self.per_second() as u64)
            .saturating_add(500);
        match scaled.checked_div(1000) {
            Some(ticks) => ticks,
            None => 0,
        }
    }

    /// Nearest tick, half up. Since MAX is below 1000, every GameSpan fits.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "T (const assert): MAX=240 < 1000 ensures rounded_ticks(u32::MAX) <= u32::MAX"
    )]
    pub const fn ticks(self, span: GameSpan) -> Ticks {
        const _: () =
            assert!(u32::MAX as u64 * TickRate::MAX as u64 + 500 <= u32::MAX as u64 * 1000);
        Ticks(self.rounded_ticks(span.0 as u64) as u32)
    }

    /// For effects that must last at least one tick if they have a duration.
    pub const fn ticks_min_one(self, span: GameSpan) -> Ticks {
        let ticks = self.ticks(span);
        if span.0 > 0 && ticks.0 == 0 {
            Ticks(1)
        } else {
            ticks
        }
    }

    /// First tick at or after a deadline, for waits that must never finish early.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "T (const assert): MAX=240 < 1000 ensures div_ceil(u32::MAX * MAX, 1000) <= u32::MAX"
    )]
    pub const fn ticks_ceil(self, span: GameSpan) -> Ticks {
        const _: () =
            assert!((u32::MAX as u64 * TickRate::MAX as u64).div_ceil(1000) <= u32::MAX as u64);
        Ticks(
            (span.0 as u64)
                .saturating_mul(self.per_second() as u64)
                .div_ceil(1000) as u32,
        )
    }

    /// Quantize each periodic deadline from its cause. Equal instants retain occurrence order.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "local static bound: offset is explicitly checked <= u32::MAX before cast"
    )]
    pub const fn deadline(self, cause: Tick, period: GameSpan, occurrence: u32) -> Option<Tick> {
        if period.0 == 0 {
            return None;
        }
        let ms = (period.0 as u64).saturating_mul(occurrence as u64);
        // Larger offsets cannot fit even at one tick per second.
        if ms > (u32::MAX as u64).saturating_mul(1000) {
            return None;
        }
        let offset = self.rounded_ticks(ms);
        if offset > u32::MAX as u64 {
            return None;
        }
        cause.after(Ticks(offset as u32))
    }

    /// Elapsed game time rounded down to the last complete millisecond.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "local static bound: ms is explicitly checked <= u32::MAX before cast"
    )]
    pub const fn span(self, ticks: Ticks) -> Result<GameSpan, NumberError> {
        let scaled = (ticks.0 as u64).saturating_mul(1000);
        let ms = match scaled.checked_div(self.per_second() as u64) {
            Some(ms) => ms,
            None => return Err(NumberError::ZeroDenominator),
        };
        if ms > u32::MAX as u64 {
            return Err(NumberError::Overflow);
        }
        Ok(GameSpan(ms as u32))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TickRateError {
    TooLow(u16),
    TooHigh(u16),
}

impl fmt::Display for TickRateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (Self::TooLow(hz) | Self::TooHigh(hz)) = self;
        write!(
            f,
            "match rate {hz} Hz outside {}..={} Hz",
            TickRate::MIN,
            TickRate::MAX
        )
    }
}

impl core::error::Error for TickRateError {}

impl crate::MatchInfo {
    /// Check the numeric field at the protocol boundary.
    pub const fn tick_rate(&self) -> Result<TickRate, TickRateError> {
        TickRate::new(self.tick_rate)
    }
}

impl crate::WorldView {
    /// Signed reading of the game clock relative to the horn.
    pub const fn game_time(&self) -> GameTick {
        GameTick::from_since_horn(self.clock.game)
    }
}

impl crate::ServerMsg {
    /// Only an opener announces a game rate. Both openers use the same bounds.
    pub fn announced_rate(&self) -> Result<Option<TickRate>, TickRateError> {
        match self {
            Self::Welcome { tick_rate, .. } => TickRate::new(*tick_rate).map(Some),
            Self::MatchStart { info } => info.tick_rate().map(Some),
            _ => Ok(None),
        }
    }

    /// The step carrying this observation. Acknowledgements, chat, and control messages
    /// may refer to a tick without advancing the observation stream.
    pub const fn step_tick(&self) -> Option<Tick> {
        match self {
            Self::Tick(record) => Some(record.tick),
            Self::Spectate(record) => Some(record.tick),
            Self::Resumed { baseline, .. } => Some(baseline.tick),
            Self::Orders { tick, .. } => Some(*tick),
            Self::WorkshopCastability(view) => Some(view.tick),
            _ => None,
        }
    }
}

impl crate::ReplayRecord {
    /// The recorded step. Keyframes restate earlier facts and do not advance the stream.
    pub const fn step_tick(&self) -> Option<Tick> {
        match self {
            Self::Orders { tick, .. } | Self::Leave { tick, .. } | Self::Camera { tick, .. } => {
                Some(*tick)
            }
            Self::SideFacts(facts) => Some(facts.tick),
            Self::InferredOrders { tick, .. } | Self::Quickbuy { tick, .. } => Some(*tick),
            Self::Msg(message) => message.step_tick(),
            _ => None,
        }
    }
}

impl crate::Cheat {
    /// Duration carried by timed cheats, validated at construction and decode.
    pub const fn modifier_duration(&self) -> Option<crate::ModifierTicks> {
        match self {
            Self::ApplyModifier { ticks, .. }
            | Self::SpellImmunity { ticks, .. }
            | Self::Stun { ticks, .. }
            | Self::Control { ticks, .. }
            | Self::Restore { ticks, .. } => Some(*ticks),
            _ => None,
        }
    }
}

impl crate::SayRefusal {
    /// Lobby and spectator chat run on the host clock.
    pub const fn retry_on_host(&self) -> Option<core::time::Duration> {
        match self {
            Self::TooFast { retry_in } => {
                Some(core::time::Duration::from_millis(retry_in.millis() as u64))
            }
            _ => None,
        }
    }
}

impl crate::PickPhase {
    /// Remaining base time of the current phase. Captains Mode reserve is separate.
    pub const fn time_left(&self) -> Option<GameSpan> {
        match self {
            Self::Waiting => None,
            Self::Selecting { left } | Self::Late { left } | Self::Tactical { left } => Some(*left),
            Self::CaptainsMode(state) => Some(state.phase_left),
            Self::AbilityDraft(snap) => Some(snap.left),
        }
    }
}

impl crate::CaptainsModeState {
    pub const fn reserve(&self, side: crate::Team) -> Option<GameSpan> {
        match side {
            crate::Team::Radiant => Some(self.radiant_reserve),
            crate::Team::Dire => Some(self.dire_reserve),
            crate::Team::Neutral | crate::Team::Demo => None,
        }
    }
}
