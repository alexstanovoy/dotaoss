//! Deterministic bot turns over filtered client sessions.
//!
//! ```rust
//! use dotaoss_bot_sdk::{Bot, BotError, Commands, Turn, attack};
//! use dotaoss_proto::{AttackTarget, SlotId};
//!
//! struct Advance([SlotId; 1]);
//!
//! impl Bot for Advance {
//!     fn seats(&self) -> &[SlotId] {
//!         &self.0
//!     }
//!
//!     fn think(&mut self, turn: Turn<'_>, out: &mut Commands) -> Result<(), BotError> {
//!         for seat in turn.seats() {
//!             let Some(hero) = seat.hero() else { continue };
//!             let prey = seat.units().enemies().within(hero.pos, 1_200).nearest(hero.pos);
//!             let target = prey.map_or(AttackTarget::Pos(seat.enemy_fountain()), |u| {
//!                 AttackTarget::Unit(u.id)
//!             });
//!             let order = attack(target);
//!             if seat.admit(order).refusal().is_none() {
//!                 out.push(seat.slot(), order).map_err(BotError::new)?;
//!             }
//!         }
//!         Ok(())
//!     }
//! }
//! ```
#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]

mod ability_read;
pub mod bot_actions;
mod direction_stability;
pub mod draft;
pub mod estimate;
pub mod geometry;
mod lair;
pub mod lanes;
pub mod lasthit;
pub mod memory;
pub mod orders;
#[cfg(feature = "play")]
pub mod play;
pub mod pseudo_queue;
mod reservations;
mod session;
pub mod shop;
pub mod tactics;
#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
mod unit_queries;
pub mod view;

pub use ability_read::*;
pub use direction_stability::{DIRECTION_HISTORY_CAPACITY, DirectionHistory};
pub use draft::BotSeat;
pub use lair::{LairState, LairStatus, lair_status};
pub use lasthit::{HitRange, carried_of, hit_count_share, magic_taken, next_hit_raised};
#[cfg(feature = "play")]
pub use play::{
    AtomicOutput, Outcome, PauseResponse, PlayError, ReplayOutput, TurnStream, escape_diagnostic,
    play, play_recorded, play_seat,
};
#[cfg(all(feature = "cli", not(target_arch = "wasm32")))]
pub use play::{init_tracing, write_stdout_line};
#[cfg(all(feature = "play", not(target_arch = "wasm32")))]
pub use play::{play_at, play_link};
pub use reservations::Reservations;
pub use session::*;
pub use unit_queries::*;
pub use view::{
    Blow, BotOrder, Changes, OmniscientView, SeatView, SpectatorSession, SpectatorView, TeamView,
    Units, UnitsIter, attack, move_to,
};

use dotaoss_client_sdk::{IssuedOrder, Lobby};
use dotaoss_proto::{
    EventKind, HeroId, Line, MatchAction, SlotId, Team, Tick,
    limits::{MAX_ORDERS_PER_TICK, MAX_SEATS},
};
use rand_chacha::{
    ChaCha12Rng,
    rand_core::{Rng, SeedableRng},
};
use std::{
    error::Error,
    fmt,
    num::{NonZeroU64, NonZeroUsize},
};

/// The seats a controller receives once its team and heroes are known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Roster<'a> {
    pub team: Team,
    pub seats: &'a [draft::BotSeat],
}

/// Public lobby state observed during hero selection / draft before the first match tick.
#[derive(Clone, Copy, Debug)]
pub struct LobbyView<'a> {
    pub tick: Tick,
    pub lobby: &'a Lobby,
}

/// Draft picks and Captains Mode actions staged by [`Bot::draft`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picks {
    heroes: Vec<(SlotId, HeroId)>,
    cm_actions: Vec<draft::CmAction>,
}

impl Picks {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn pick(&mut self, slot: SlotId, hero: HeroId) {
        self.heroes.push((slot, hero));
    }

    pub fn cm(&mut self, action: draft::CmAction) {
        self.cm_actions.push(action);
    }

    #[must_use]
    pub fn heroes(&self) -> &[(SlotId, HeroId)] {
        &self.heroes
    }

    #[must_use]
    pub fn cm_actions(&self) -> &[draft::CmAction] {
        &self.cm_actions
    }

    pub fn clear(&mut self) {
        self.heroes.clear();
        self.cm_actions.clear();
    }
}

/// A controller owns the same nonempty, ascending list of seats throughout a match.
pub trait Bot: Send {
    fn seats(&self) -> &[SlotId];
    /// Optional draft hook for future lobby-driven runners; current match runners start after
    /// draft with fixed picks and do not invoke `draft` yet.
    fn draft(&mut self, lobby: LobbyView<'_>, out: &mut Picks) -> Result<(), BotError> {
        let _ = (lobby, out);
        Ok(())
    }
    /// Tells the controller that its previous turn was not sent: what it ordered did not happen.
    fn unsent(&mut self) {}
    /// Optional minimum native stack size required by the thread driving [`Bot::think`].
    fn stack_size(&self) -> Option<NonZeroUsize> {
        None
    }
    /// Informs the controller of the native stack size (in bytes) of the thread driving
    /// [`Bot::think`]. Stack-guarded controllers use this to anchor their native stack floor to
    /// the worker thread; pure-Rust controllers ignore it.
    fn set_stack_bytes(&mut self, _bytes: usize) {}
    fn think(&mut self, turn: Turn<'_>, out: &mut Commands) -> Result<(), BotError>;
}

impl<B: Bot + ?Sized> Bot for Box<B> {
    fn seats(&self) -> &[SlotId] {
        (**self).seats()
    }

    fn draft(&mut self, lobby: LobbyView<'_>, out: &mut Picks) -> Result<(), BotError> {
        (**self).draft(lobby, out)
    }

    fn unsent(&mut self) {
        (**self).unsent();
    }

    fn stack_size(&self) -> Option<NonZeroUsize> {
        (**self).stack_size()
    }

    fn set_stack_bytes(&mut self, bytes: usize) {
        (**self).set_stack_bytes(bytes);
    }

    fn think(&mut self, turn: Turn<'_>, out: &mut Commands) -> Result<(), BotError> {
        (**self).think(turn, out)
    }
}

impl<B: Bot + ?Sized> Bot for &mut B {
    fn seats(&self) -> &[SlotId] {
        (**self).seats()
    }

    fn draft(&mut self, lobby: LobbyView<'_>, out: &mut Picks) -> Result<(), BotError> {
        (**self).draft(lobby, out)
    }

    fn unsent(&mut self) {
        (**self).unsent();
    }

    fn stack_size(&self) -> Option<NonZeroUsize> {
        (**self).stack_size()
    }

    fn set_stack_bytes(&mut self, bytes: usize) {
        (**self).set_stack_bytes(bytes);
    }

    fn think(&mut self, turn: Turn<'_>, out: &mut Commands) -> Result<(), BotError> {
        (**self).think(turn, out)
    }
}

/// The runner supplies only the controller's seats, in the order returned by [`Bot::seats`].
pub struct Turn<'a> {
    pub tick: Tick,
    pub sessions: &'a [&'a BotSession],
    pub rng: &'a mut BotRng,
}

/// One independent, reproducible stream per controller.
#[derive(Clone)]
pub struct BotRng(ChaCha12Rng);

impl BotRng {
    pub fn new(seed: u64) -> Self {
        Self(ChaCha12Rng::seed_from_u64(seed))
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0.next_u64()
    }

    pub fn below(&mut self, bound: NonZeroU64) -> u64 {
        let bound = bound.get();
        // Reject the incomplete residue class before taking the remainder.
        let threshold = bound.wrapping_neg() % bound;
        for _ in 0..128 {
            let draw = self.next_u64();
            if draw >= threshold {
                return draw % bound;
            }
        }
        // Fallback probability is < 2^-128; preserve total non-panicking progress.
        self.next_u64() % bound
    }
}

/// Orders, match actions, and tactical lines staged until every controller finishes its turn.
#[derive(Clone, Default)]
pub struct Commands {
    seats: Vec<SlotId>,
    orders: Vec<(SlotId, IssuedOrder)>,
    actions: Vec<(SlotId, MatchAction)>,
    lines: Vec<(SlotId, Line)>,
}

impl Commands {
    /// An empty command batch carrying no seats and no orders.
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            seats: Vec::new(),
            orders: Vec::new(),
            actions: Vec::new(),
            lines: Vec::new(),
        }
    }

    pub fn for_seats(seats: &[SlotId]) -> Result<Self, CommandError> {
        if seats.is_empty()
            || seats.len() > MAX_SEATS / 2
            || seats
                .iter()
                .any(|seat| usize::from(seat.index()) >= MAX_SEATS)
            || seats
                .windows(2)
                .any(|pair| pair[0].index() >= pair[1].index())
        {
            return Err(CommandError::InvalidSeatSet);
        }
        Ok(Self {
            seats: seats.to_vec(),
            orders: Vec::new(),
            actions: Vec::new(),
            lines: Vec::new(),
        })
    }

    /// Creates a command batch covering up to all seats of a match (both sides), in sorted
    /// distinct slot order.
    pub fn for_match(seats: &[SlotId]) -> Result<Self, CommandError> {
        if seats.is_empty()
            || seats.len() > MAX_SEATS
            || seats
                .iter()
                .any(|seat| usize::from(seat.index()) >= MAX_SEATS)
            || seats
                .windows(2)
                .any(|pair| pair[0].index() >= pair[1].index())
        {
            return Err(CommandError::InvalidSeatSet);
        }
        Ok(Self {
            seats: seats.to_vec(),
            orders: Vec::new(),
            actions: Vec::new(),
            lines: Vec::new(),
        })
    }

    /// Whether no orders, match actions, or chat lines have been staged.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.orders.is_empty() && self.actions.is_empty() && self.lines.is_empty()
    }

    pub fn seats(&self) -> &[SlotId] {
        &self.seats
    }

    pub fn push(
        &mut self,
        seat: SlotId,
        order: impl Into<IssuedOrder>,
    ) -> Result<(), CommandError> {
        Self::stage(&self.seats, &mut self.orders, seat, order.into())
    }

    pub fn action(&mut self, seat: SlotId, action: MatchAction) -> Result<(), CommandError> {
        Self::stage(&self.seats, &mut self.actions, seat, action)
    }

    pub fn say(&mut self, seat: SlotId, line: Line) -> Result<(), CommandError> {
        Self::stage(&self.seats, &mut self.lines, seat, line)
    }

    fn stage<T>(
        seats: &[SlotId],
        batch: &mut Vec<(SlotId, T)>,
        seat: SlotId,
        entry: T,
    ) -> Result<(), CommandError> {
        if !seats.contains(&seat) {
            return Err(CommandError::NotControlled);
        }
        if batch.iter().filter(|(id, _)| *id == seat).count() >= MAX_ORDERS_PER_TICK {
            return Err(CommandError::Full);
        }
        batch.push((seat, entry));
        Ok(())
    }

    pub fn iter(&self) -> impl Iterator<Item = (SlotId, &IssuedOrder)> {
        self.orders.iter().map(|(slot, order)| (*slot, order))
    }

    pub fn actions(&self) -> impl Iterator<Item = (SlotId, &MatchAction)> {
        self.actions.iter().map(|(slot, action)| (*slot, action))
    }

    pub fn lines(&self) -> impl Iterator<Item = (SlotId, &Line)> {
        self.lines.iter().map(|(slot, line)| (*slot, line))
    }

    pub fn clear(&mut self) {
        self.orders.clear();
        self.actions.clear();
        self.lines.clear();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandError {
    InvalidSeatSet,
    NotControlled,
    Full,
}

impl fmt::Display for CommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidSeatSet => "a bot needs one to five distinct seats in ascending order",
            Self::NotControlled => "the bot does not control this seat",
            Self::Full => "seat command limit exceeded",
        })
    }
}
impl Error for CommandError {}

#[derive(Debug)]
pub struct BotError(Box<dyn Error + Send + Sync>);

impl BotError {
    pub fn new(error: impl Error + Send + Sync + 'static) -> Self {
        Self(Box::new(error))
    }
}

impl fmt::Display for BotError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}
impl Error for BotError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(self.0.as_ref())
    }
}

impl<'a> Turn<'a> {
    /// Random number stream for this turn.
    pub fn rng(&mut self) -> &mut BotRng {
        self.rng
    }

    /// Read-only team view over this turn's sessions, if all seats share a valid current tick.
    #[must_use]
    pub fn team_view(&self) -> Option<TeamView<'a>> {
        TeamView::from_sessions(self.sessions)
    }

    /// Read-only view for each seat controlled by this bot on this tick.
    pub fn seats(&self) -> impl Iterator<Item = SeatView<'a>> + use<'a> {
        self.sessions
            .iter()
            .filter_map(|session| SeatView::from_session(session))
    }

    /// Events observed on this tick for this side.
    #[must_use]
    pub fn events(&self) -> &'a [EventKind] {
        self.sessions
            .first()
            .map_or(&[], |session| session.current_events())
    }

    /// Recent refused orders across all controlled seats.
    pub fn refusals(&self) -> impl Iterator<Item = Refusal> + use<'a> {
        self.sessions
            .iter()
            .flat_map(|session| session.order_refusals().iter().copied())
    }

    /// Units that appeared, changed, or left sight since the preceding tick.
    #[must_use]
    pub fn changed(&self) -> Option<Changes<'a>> {
        self.team_view().map(TeamView::changed)
    }

    /// Check a controller's entire input before the first session is used for shared team reads.
    pub fn validate(&self, seats: &[SlotId], out: &Commands) -> Result<&'a BotSession, BotError> {
        let invalid = || BotError::new(CommandError::InvalidSeatSet);
        let first = self.sessions.first().copied().ok_or_else(invalid)?;
        if seats != out.seats()
            || seats.len() != self.sessions.len()
            || seats.iter().zip(self.sessions).any(|(&slot, session)| {
                session.slot() != Some(slot)
                    || session.team() != first.team()
                    || session.statics() != first.statics()
            })
        {
            return Err(invalid());
        }
        if self.sessions.iter().any(|session| {
            session.current().map(|view| view.tick) != Some(self.tick)
                || session.last_event_tick() != Some(self.tick)
        }) {
            return Err(BotError::new(memory::MemoryError("incomplete bot turn")));
        }
        Ok(first)
    }
}
