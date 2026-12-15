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
#[derive(
    Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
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

/// Simulation steps per second of game time, announced at match start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TickRate(NonZeroU16);

impl TickRate {
    pub const MIN: u16 = 10;
    pub const MAX: u16 = 240;
    pub const DOTA: Self = Self(NonZeroU16::new(30).unwrap());

    pub const fn new(per_second: u16) -> Result<Self, TickRateError> {
        if per_second < Self::MIN {
            return Err(TickRateError::TooLow(per_second));
        }
        if per_second > Self::MAX {
            return Err(TickRateError::TooHigh(per_second));
        }
        Ok(Self(NonZeroU16::new(per_second).unwrap()))
    }

    pub const fn per_second(self) -> u16 {
        self.0.get()
    }

    const fn rounded_ticks(self, millis: u64) -> u64 {
        (millis * self.per_second() as u64 + 500) / 1000
    }

    /// Nearest tick, half up. Since MAX is below 1000, every GameSpan fits.
    pub const fn ticks(self, span: GameSpan) -> Ticks {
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
    pub const fn ticks_ceil(self, span: GameSpan) -> Ticks {
        Ticks((span.0 as u64 * self.per_second() as u64).div_ceil(1000) as u32)
    }

    /// Quantize each periodic deadline from its cause. Equal instants retain occurrence order.
    pub const fn deadline(self, cause: Tick, period: GameSpan, occurrence: u32) -> Option<Tick> {
        if period.0 == 0 {
            return None;
        }
        let ms = period.0 as u64 * occurrence as u64;
        // Larger offsets cannot fit even at one tick per second.
        if ms > u32::MAX as u64 * 1000 {
            return None;
        }
        let offset = self.rounded_ticks(ms);
        if offset > u32::MAX as u64 {
            return None;
        }
        cause.after(Ticks(offset as u32))
    }

    /// Elapsed game time rounded down to the last complete millisecond.
    pub const fn span(self, ticks: Ticks) -> Result<GameSpan, NumberError> {
        let ms = ticks.0 as u64 * 1000 / self.per_second() as u64;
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

impl crate::MatchRules {
    pub const fn pregame(&self) -> Ticks {
        self.pregame_ticks
    }

    pub const fn fixed_respawn(&self) -> Option<Ticks> {
        self.fixed_respawn_ticks
    }
}

impl crate::WorldView {
    pub const fn tick(&self) -> Tick {
        self.tick
    }

    /// Read the shifted game clock without wrapping either clock or losing the pregame sign.
    pub fn game_time(&self, pregame: Ticks) -> Result<GameTick, NumberError> {
        let shift = self.clock.map_or(Ticks::ZERO, |clock| clock.game);
        let instant = self.tick.after(shift).ok_or(NumberError::Overflow)?;
        i32::try_from(i64::from(instant.index()) - i64::from(pregame.count()))
            .map(GameTick)
            .map_err(|_| NumberError::Overflow)
    }
}

impl crate::MatchLeave {
    pub const fn tick(&self) -> Tick {
        self.tick
    }
}

impl crate::SkippedTick {
    pub const fn tick(&self) -> Tick {
        self.tick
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

    /// The earliest application instant, independent of the server's monotonic receipt time.
    pub const fn earliest_application(&self) -> Option<Tick> {
        match self {
            Self::OrderReceived { tick, .. } => Some(*tick),
            _ => None,
        }
    }

    /// The step carrying this observation. Acknowledgements, chat, and control messages
    /// may refer to a tick without advancing the observation stream.
    pub const fn step_tick(&self) -> Option<Tick> {
        match self {
            Self::Tick(record) => Some(record.tick),
            Self::Spectate(record) => Some(record.tick),
            Self::Orders { tick, .. } => Some(*tick),
            Self::WorkshopCastability(view) => Some(view.tick),
            _ => None,
        }
    }
}

impl crate::ReplayRecord {
    /// The instant restated by a seek point, separate from the live observation sequence.
    pub const fn keyframe_tick(&self) -> Option<Tick> {
        match self {
            Self::Keyframe { tick, .. } => Some(*tick),
            _ => None,
        }
    }

    /// The recorded step. Keyframes restate earlier facts and do not advance the stream.
    pub const fn step_tick(&self) -> Option<Tick> {
        match self {
            Self::Orders { tick, .. } | Self::Leave { tick, .. } | Self::Camera { tick, .. } => {
                Some(*tick)
            }
            Self::SideFacts(facts) => Some(facts.tick),
            Self::Msg(message) => message.step_tick(),
            _ => None,
        }
    }
}

impl crate::ClientMsg {
    pub const fn acknowledged_tick(&self) -> Option<Tick> {
        match self {
            Self::Ack { tick } => Some(*tick),
            _ => None,
        }
    }
}

impl crate::Cheat {
    /// Validate the duration shared by timed cheats before order admission.
    pub const fn modifier_duration(&self) -> Result<Option<Ticks>, crate::RejectReason> {
        let ticks = match self {
            Self::ApplyModifier { ticks, .. }
            | Self::SpellImmunity { ticks, .. }
            | Self::Stun { ticks, .. }
            | Self::Control { ticks, .. }
            | Self::Restore { ticks, .. } => *ticks,
            _ => return Ok(None),
        };
        if crate::modifier_ticks_bounded(ticks) {
            Ok(Some(ticks))
        } else {
            Err(crate::RejectReason::BadCheat)
        }
    }
}

impl crate::Heard {
    pub const fn tick(&self) -> Option<Tick> {
        self.tick
    }
}

impl crate::SayRefusal {
    /// Seated players in a match are limited in game time.
    pub const fn retry_in_match(&self) -> Option<GameSpan> {
        match self {
            Self::TooFast { retry_in } => Some(*retry_in),
            _ => None,
        }
    }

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
            Self::AbilityDraft(snap) => match TickRate::DOTA.span(snap.ticks_remaining) {
                Ok(span) => Some(span),
                Err(_) => Some(GameSpan::from_millis(u32::MAX)),
            },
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

impl crate::OrderSettlement {
    pub const fn tick(&self) -> Tick {
        self.tick
    }
}

impl crate::UnitView {
    pub const fn attack_time(&self) -> GameSpan {
        self.attack_time
    }
}

impl crate::PlayerView {
    pub const fn death_time(&self) -> Option<Ticks> {
        self.death_time
    }
}

impl crate::EffectView {
    pub const fn ticks_left(&self) -> Option<Ticks> {
        self.ticks_left
    }

    pub const fn ticks_total(&self) -> Option<Ticks> {
        self.ticks_total
    }
}

impl crate::StoredRune {
    pub const fn ticks_left(&self) -> Option<Ticks> {
        self.ticks_left
    }
}

impl crate::Disassembly {
    pub const fn window(&self) -> Option<Ticks> {
        match self {
            Self::Always => None,
            Self::Window { ticks_left } => Some(*ticks_left),
        }
    }
}

macro_rules! tick_spans {
    ($($view:ident { $($name:ident),+ })+) => {
        $(impl crate::$view {
            $(pub const fn $name(&self) -> Ticks { self.$name })+
        })+
    }
}

tick_spans! {
    MatchStats { duration }
    RadarView { ticks_left }
    AbilityView { cooldown_left, charge_restore_left }
    ItemView { cooldown_left, mute_left }
    NeutralEquipmentView { cooldown_left }
    PlayerView { respawn_left }
    GatheringView { ticks, progress }
    OrderDelayView { ticks }
    CastView { goes_off_in }
    ChannelView { elapsed }
    TeleportView { ticks_left }
    RelocateWarning { ticks_left }
    GroundZoneView { remaining_ticks, formation_ticks }
}

impl crate::PauseView {
    pub const fn resume_countdown(&self) -> Ticks {
        self.resume_countdown
    }

    pub const fn unpause_lock(&self) -> Ticks {
        self.unpause_lock
    }
}
