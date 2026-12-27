//! One in-process lockstep match and what each seat is told of it.
//!
//! A [`Game`] hands every seat exactly the stream its connection to a server would carry: its
//! side's view and events, the answers to its own orders, `MatchOver`. Nothing hidden leaves
//! through it. The whole truth (the world itself, the whole map's view, forks of the match)
//! is reachable only from a `Game<Privileged>`, so code that holds a `Game<Player>` cannot read
//! what a real client could not:
//!
//! ```compile_fail
//! # fn read(game: &dotaoss_gym::Game) {
//! let _ = game.truth(); // only `Game<Privileged>` has the truth
//! # }
//! ```
//!
//! ```compile_fail
//! # fn read(game: &mut dotaoss_gym::Game) {
//! let _ = game.finish(); // the recorder reads the whole map: privileged only
//! # }
//! ```
//!
//! ```compile_fail
//! # fn fork(game: &dotaoss_gym::Game) {
//! let _: dotaoss_gym::Game = game.clone(); // a fork knows the future: privileged only
//! # }
//! ```
//!
//! ```compile_fail
//! # fn read(env: &dotaoss_gym::SeatEpisode<()>) {
//! let _ = env.truth(); // a player environment has no truth either
//! # }
//! ```
//!
//! ```compile_fail,E0599
//! # fn setup(spec: &dotaoss_gym::MatchSpec) {
//! let _ = dotaoss_gym::Game::<dotaoss_gym::Player>::begin_with(spec, &[]); // privileged only
//! # }
//! ```
//!
//! ```compile_fail,E0599
//! # fn leak(truth: dotaoss_gym::Truth<'_>) {
//! let _ = truth.world(); // raw ECS World is never exposed through Truth
//! # }
//! ```
//!
//! ```compile_fail,E0616
//! # fn leak(audit: &dotaoss_gym::HeroVisionAudit) {
//! let _ = audit.hero; // internal ECS Entity is never exposed through HeroVisionAudit
//! # }
//! ```
//!
//! ```compile_fail,E0616
//! # fn leak(source: &dotaoss_gym::VisionCreditSource) {
//! let _ = source.entity; // internal ECS Entity is never exposed through VisionCreditSource
//! # }
//! ```
//!
//! What a `Game<Player>` hands out is what the seats are told: their streams, and
//! [`Game::result`], the `MatchOver` statistics every seat receives when the match ends. The
//! live scoreboard ([`Truth::stats`]) and the recorded metadata ([`Game::finish`]) read hidden
//! state and are privileged; a player game refuses `record_meta`.
//!
//! ```
//! # fn read(game: &dotaoss_gym::Game<dotaoss_gym::Privileged>) {
//! let _ = game.truth().full_view(); // the whole map, fog or not
//! # }
//! ```
//!
//! Use `Privileged` for training signals that may see everything (a critic's inputs, a
//! reward), harness measurements and forks; keep what a policy reads on the player streams.

use core::marker::PhantomData;

use dotaoss_proto::{
    Cheat, CheatGold, EntityId, Fixed, Line, MatchRules, MatchStats, OutgoingOrder, RecordedOrder,
    ReplayRecord, ServerMsg, SlotId, SlotOrder, Team, Tick, TickMode, Vec2, WorldView,
};
use dotaoss_replay::meta::{Meta, Recorder};
use dotaoss_world::LocalMatchKits as _;
use dotaoss_world::local::{
    LocalError, LocalMatch, LocalMessage, LocalSharedStep, PrivilegedSnapshot, SetupCheatError,
    WalkState, wire_streams,
};
use dotaoss_world::{Event, HeroVisionAudit, MatchConfig};

use crate::GymError;
use crate::spec::{MAX_DEATH_LIMIT_OVERRIDE, MAX_SETUP_CHEATS, MAX_TICK_LIMIT, MatchSpec};

/// Upper bound on the ticks of one [`Game::advance`].
pub const MAX_ADVANCE_TICKS: u32 = 1 << 16;
/// Upper bound on the seats of a match.
pub const MAX_SEATS: usize = dotaoss_proto::limits::MAX_SEATS;
/// Upper bound on one seat's batch for one tick in [`Game::step_batches`]: the server's limit
/// on one seat's orders that take effect on one tick.
///
/// The gym applies it to the batch as given, which is deliberately stricter than the server:
/// the server counts the orders still standing for the tick, after an unqueued order for a body
/// replaced the earlier ones for that body, so a connection may send, say, 65 moves for its hero
/// within one tick and see only the last take effect, unrefused, where the gym refuses the whole
/// batch of 65. A client hits the difference only when one turn holds more than this many
/// orders, most of them replaced on the same tick (or orders given on different ticks that a
/// delay makes due together); for orders that all stand, the two agree, and within a batch of
/// at most this many the server's own refusals (`QueueFull`) still come one by one.
pub const MAX_ORDERS_PER_TICK: usize = dotaoss_proto::limits::MAX_ORDERS_PER_TICK;
pub use dotaoss_world::local::MAX_LINES_PER_TICK;

pub(crate) mod sealed {
    use super::{Game, GymError, Meta};

    pub trait Sealed: Sized + 'static {
        /// Whether the holder may know the whole truth.
        const PRIVILEGED: bool;

        /// The match metadata of a finished game, for a holder that may record it.
        fn take_meta(game: &mut Game<Self>) -> Result<Option<Meta>, GymError>
        where
            Self: super::Access;
    }
}

/// What a [`Game`]'s holder may know: [`Player`] or [`Privileged`].
pub trait Access: sealed::Sealed + Send + Sync + 'static {}

/// Only what the seats' connections carry: what a real client could know.
pub enum Player {}
/// The whole truth besides: the world, the whole map's view, forks of the match.
pub enum Privileged {}

impl sealed::Sealed for Player {
    const PRIVILEGED: bool = false;

    fn take_meta(_: &mut Game<Self>) -> Result<Option<Meta>, GymError> {
        // A player game never records: `Game::new` refuses `record_meta`.
        Ok(None)
    }
}

impl sealed::Sealed for Privileged {
    const PRIVILEGED: bool = true;

    fn take_meta(game: &mut Game<Self>) -> Result<Option<Meta>, GymError> {
        game.finish()
    }
}
impl Access for Player {}
impl Access for Privileged {}

/// How one [`Game::advance`] went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Advance {
    /// Ticks it stepped.
    pub ticks: u32,
    /// The winner once the match ended; [`Team::Neutral`] is a draw.
    pub winner: Option<Team>,
    /// The match reached its tick limit without ending: a cut, not an outcome.
    pub limited: bool,
}

impl Advance {
    /// Whether the game is over, ended or cut.
    pub const fn done(&self) -> bool {
        self.winner.is_some() || self.limited
    }
}

struct CompletedTick {
    step: LocalSharedStep,
    winner: Option<Team>,
}

/// One in-process lockstep match.
///
/// Every way to step comes twice. [`Self::step`], [`Self::advance`] and their kin hand each seat
/// its stream as the wire carries it, a snapshot of its own included: all seats of a side but one
/// get a deep copy of the side's view, every tick. [`Self::step_shared`], [`Self::advance_shared`]
/// and [`Self::advance_shared_with_facts`] tell the same, with one immutable snapshot per side
/// that the side's seats share: the way to step in process.
pub struct Game<A: Access = Player> {
    local: LocalMatch,
    seats: usize,
    /// The ending every seat was told in `MatchOver`, once the match ended.
    result: Option<(Team, MatchStats)>,
    /// Whether the match keeps replay records, which must be drained every tick.
    recorded: bool,
    recorder: Option<Recorder>,
    access: PhantomData<A>,
}

/// A fork knows the future of the match: only a privileged game may be forked.
impl Clone for Game<Privileged> {
    fn clone(&self) -> Self {
        Self {
            local: self.local.clone(),
            seats: self.seats,
            result: self.result.clone(),
            recorded: self.recorded,
            recorder: self.recorder.clone(),
            access: PhantomData,
        }
    }
}

/// Sequence numbers of setup cheats, far above any a client's session reaches.
const SETUP_SEQ: u32 = u32::MAX - MAX_SETUP_CHEATS as u32;

impl<A: Access> Game<A> {
    /// A lobby has already fixed the match identifiers, picks and disclosed rules.
    pub(crate) fn from_lobby(
        lobby: dotaoss_world::local::LocalLobby,
        limit: u32,
    ) -> Result<(Self, Vec<Vec<LocalMessage>>), GymError> {
        if !(1..=MAX_TICK_LIMIT).contains(&limit) {
            return Err(GymError::Config("tick limit outside arena bounds"));
        }
        let (local, opening) = lobby.start().map_err(local_error)?;
        let game = Self {
            seats: local.seat_count(),
            local: local.with_tick_limit(Some(limit)),
            recorded: false,
            result: None,
            recorder: None,
            access: PhantomData,
        };
        Ok((game, opening))
    }

    /// Builds the match and advances it to its first visible tick, then through its setup
    /// cheats; returns each seat's stream so far: `MatchStart`, the first `Snapshot` and
    /// `Events`, then every setup tick's stream as the seat's connection would carry it.
    pub fn new(spec: &MatchSpec) -> Result<(Self, Vec<Vec<ServerMsg>>), GymError> {
        Self::new_shared(spec).map(|(game, opening)| (game, wire_streams(opening)))
    }

    /// Opens a game with one immutable snapshot per team on each opening and setup tick.
    pub fn new_shared(spec: &MatchSpec) -> Result<(Self, Vec<Vec<LocalMessage>>), GymError> {
        validate(spec)?;
        if spec.record_meta && !A::PRIVILEGED {
            return Err(GymError::Config(
                "record_meta reads the whole map: only a Game<Privileged> records",
            ));
        }
        let config = match_config(spec);
        let (local, mut opening) =
            LocalMatch::new_shared(&config, &spec.order_delays, spec.record_meta)
                .map_err(local_error)?;
        let mut recorder = spec
            .record_meta
            .then(|| Recorder::new().with_rules_identity(dotaoss_world::SIM_FINGERPRINT));
        if let Some(recorder) = &mut recorder
            && let LocalMessage::Wire(start) = &opening[0][0]
        {
            recorder.push(&ReplayRecord::Msg((**start).clone()));
        }
        // The opening and the setup ticks must leave the policy at least one tick.
        let setup_ticks = if spec.setup.is_empty() {
            0
        } else {
            1 + spec.longest_delay()
        };
        if spec
            .tick_limit
            .is_some_and(|limit| local.tick() + setup_ticks >= limit)
        {
            return Err(GymError::Config(
                "tick_limit leaves no tick after the opening and setup",
            ));
        }
        let mut game = Self {
            seats: spec.picks.len(),
            local: local.with_tick_limit(spec.tick_limit),
            result: None,
            recorded: spec.record_meta,
            recorder,
            access: PhantomData,
        };
        game.record();
        for (seat, stream) in opening.iter().enumerate() {
            if !matches!(
                stream.first().and_then(LocalMessage::as_wire),
                Some(ServerMsg::MatchStart { .. })
            ) {
                return Err(GymError::Stream {
                    seat,
                    problem: "the opening does not begin with MatchStart",
                });
            }
        }
        let tail: Vec<&[LocalMessage]> = opening.iter().map(|stream| &stream[1..]).collect();
        if validate_tick(&tail)?.is_some() {
            return Err(GymError::SetupEnded);
        }
        if !spec.setup.is_empty() {
            game.set_up(spec, &mut opening)?;
        }
        Ok((game, opening))
    }

    /// Gives every setup cheat at once, steps until each is due and appends those ticks to
    /// the seats' streams.
    fn set_up(
        &mut self,
        spec: &MatchSpec,
        opening: &mut [Vec<LocalMessage>],
    ) -> Result<(), GymError> {
        let seen = Tick::new(self.local.tick());
        let mut given: Vec<Vec<OutgoingOrder>> = vec![Vec::new(); self.seats];
        for (index, setup) in spec.setup.iter().enumerate() {
            given[setup.seat].push(OutgoingOrder {
                seq: SETUP_SEQ + index as u32,
                order: RecordedOrder::Cheat {
                    unit: None,
                    cheat: Box::new(setup.cheat),
                },
                seen,
                layout: None,
            });
        }
        let empty: Vec<Vec<OutgoingOrder>> = vec![Vec::new(); self.seats];
        for tick in 0..=spec.longest_delay() {
            let orders = if tick == 0 { &given } else { &empty };
            let slices: Vec<&[OutgoingOrder]> = orders.iter().map(Vec::as_slice).collect();
            let streams = self
                .local
                .step_shared(&slices, &[])
                .map_err(local_error)?
                .streams;
            self.record();
            let views: Vec<&[LocalMessage]> = streams.iter().map(Vec::as_slice).collect();
            if validate_tick(&views)?.is_some() {
                return Err(GymError::SetupEnded);
            }
            for (seat, (stream, told)) in opening.iter_mut().zip(streams).enumerate() {
                for message in told {
                    if let Some(ServerMsg::OrderRejected { seq, reason }) = message.as_wire()
                        && *seq >= SETUP_SEQ
                    {
                        return Err(GymError::SetupRejected {
                            seat,
                            index: (*seq - SETUP_SEQ) as usize,
                            reason: *reason,
                        });
                    }
                    stream.push(message);
                }
            }
        }
        Ok(())
    }

    /// Gives each seat at most one order and advances one tick; returns each seat's stream of
    /// the tick: rejections of its orders, `Tick`, and `MatchOver` once the
    /// match ended (a [`Team::Neutral`] winner is a draw). [`Self::step_batches`] with one order
    /// or none per seat.
    pub fn step(
        &mut self,
        orders: &[Option<OutgoingOrder>],
    ) -> Result<Vec<Vec<ServerMsg>>, GymError> {
        self.at_most_a_seat_each(orders.len())?;
        self.step_batches(&one_each(orders)[..orders.len()])
    }

    /// Gives each seat its batch of orders, in slot order, and advances one tick. A client may
    /// issue several orders in one turn (stop, learn, buy, then attack); each seat's batch is
    /// given in its order, exactly as a server takes a connection's orders arriving within one
    /// tick, and each refused order is answered by its own `OrderRejected` in the seat's
    /// stream. A batch holds at most [`MAX_ORDERS_PER_TICK`] orders (see there how this is
    /// stricter than the server); a longer batch is refused whole, before anything is given.
    pub fn step_batches(
        &mut self,
        orders: &[&[OutgoingOrder]],
    ) -> Result<Vec<Vec<ServerMsg>>, GymError> {
        self.step_with_lines(orders, &[])
    }

    /// Advances one tick with orders and structured team chat, both in slot order.
    /// Supply one line batch per seat, or an empty outer slice to send no lines.
    ///
    /// Every seat gets a snapshot of its own, as over the wire: all but one seat of a side get a
    /// deep copy of the side's view. In process, [`Self::step_shared`] tells the same without
    /// the copies.
    pub fn step_with_lines(
        &mut self,
        orders: &[&[OutgoingOrder]],
        lines: &[&[Line]],
    ) -> Result<Vec<Vec<ServerMsg>>, GymError> {
        let streams = self.step_shared(orders, lines)?;
        Ok(on_the_wire(&mut self.local, streams))
    }

    /// Like [`Self::step_with_lines`], with one immutable snapshot per side that every seat of
    /// the side shares, in slot-ordered messages: the in-process way to step, with nothing copied.
    /// Hand the streams back with [`Self::recycle_streams`] once read, and the next ticks reuse
    /// their storage.
    pub fn step_shared(
        &mut self,
        orders: &[&[OutgoingOrder]],
        lines: &[&[Line]],
    ) -> Result<Vec<Vec<LocalMessage>>, GymError> {
        self.step_told(orders, lines).map(|tick| tick.step.streams)
    }

    /// Returns a tick's streams from [`Self::step_shared`] or [`Self::advance_shared`] once
    /// read: their buffers, and every snapshot nobody else still holds, are reused for the next
    /// ticks instead of allocated anew. A snapshot still held elsewhere stays as it is; whatever
    /// a reused one held is overwritten before any seat sees it.
    pub fn recycle_streams(&mut self, streams: Vec<Vec<LocalMessage>>) {
        self.local.recycle_streams(streams);
    }

    fn step_told(
        &mut self,
        orders: &[&[OutgoingOrder]],
        lines: &[&[Line]],
    ) -> Result<CompletedTick, GymError> {
        if self.result.is_some() {
            return Err(GymError::MatchOver);
        }
        self.count_orders(orders.len())?;
        if let Some((seat, batch)) = orders
            .iter()
            .enumerate()
            .find(|(_, batch)| batch.len() > MAX_ORDERS_PER_TICK)
        {
            return Err(GymError::OrderBatch {
                seat,
                len: batch.len(),
            });
        }
        let step = self.local.step_shared(orders, lines).map_err(local_error)?;
        let streams = &step.streams;
        self.record();
        let views: [&[LocalMessage]; MAX_SEATS] =
            core::array::from_fn(|seat| streams.get(seat).map_or(&[][..], Vec::as_slice));
        let winner = validate_tick(&views[..self.seats])?;
        if let Some(winner) = winner {
            let stats = streams[0]
                .iter()
                .find_map(|message| match message.as_wire() {
                    Some(ServerMsg::MatchOver { stats, .. }) => Some(stats.clone()),
                    _ => None,
                });
            self.result = Some((winner, stats.expect("a validated ending tells MatchOver")));
        }
        Ok(CompletedTick { step, winner })
    }

    /// Steps up to `ticks` ticks, `orders` given on the first, handing each tick's streams to
    /// `each_tick`; stops early when the match ends, and at the tick limit.
    /// [`Self::advance_batches`] with one order or none per seat.
    pub fn advance<E: From<GymError>>(
        &mut self,
        orders: &[Option<OutgoingOrder>],
        ticks: u32,
        each_tick: impl FnMut(Vec<Vec<ServerMsg>>) -> Result<(), E>,
    ) -> Result<Advance, E> {
        self.at_most_a_seat_each(orders.len())?;
        self.advance_batches(&one_each(orders)[..orders.len()], ticks, each_tick)
    }

    /// [`Self::advance`] with a batch of orders per seat on the first tick, as
    /// [`Self::step_batches`] gives them.
    pub fn advance_batches<E: From<GymError>>(
        &mut self,
        orders: &[&[OutgoingOrder]],
        ticks: u32,
        each_tick: impl FnMut(Vec<Vec<ServerMsg>>) -> Result<(), E>,
    ) -> Result<Advance, E> {
        self.advance_with_lines(orders, &[], ticks, each_tick)
    }

    /// Like [`Self::advance_batches`], also sends each seat's lines on the first tick.
    pub fn advance_with_lines<E: From<GymError>>(
        &mut self,
        orders: &[&[OutgoingOrder]],
        lines: &[&[Line]],
        ticks: u32,
        mut each_tick: impl FnMut(Vec<Vec<ServerMsg>>) -> Result<(), E>,
    ) -> Result<Advance, E> {
        self.advance_ticks(orders, lines, ticks, |step, local| {
            each_tick(on_the_wire(local, step.streams))
        })
    }

    /// Like [`Self::advance_with_lines`], passing immutable team snapshots through to the caller.
    /// The streams are the caller's to keep; [`Self::step_shared`] and
    /// [`Self::recycle_streams`] step with storage reused instead.
    pub fn advance_shared<E: From<GymError>>(
        &mut self,
        orders: &[&[OutgoingOrder]],
        lines: &[&[Line]],
        ticks: u32,
        mut each_tick: impl FnMut(Vec<Vec<LocalMessage>>) -> Result<(), E>,
    ) -> Result<Advance, E> {
        self.advance_ticks(orders, lines, ticks, |step, _| each_tick(step.streams))
    }

    pub(crate) fn advance_ticks<E: From<GymError>>(
        &mut self,
        orders: &[&[OutgoingOrder]],
        lines: &[&[Line]],
        ticks: u32,
        mut each_tick: impl FnMut(LocalSharedStep, &mut LocalMatch) -> Result<(), E>,
    ) -> Result<Advance, E> {
        if !(1..=MAX_ADVANCE_TICKS).contains(&ticks) {
            return Err(GymError::Config("advance ticks must be 1..=MAX_ADVANCE_TICKS").into());
        }
        let none: [&[OutgoingOrder]; MAX_SEATS] = [&[]; MAX_SEATS];
        let mut advance = Advance {
            ticks: 0,
            winner: None,
            limited: false,
        };
        while advance.ticks < ticks {
            let (orders, lines) = if advance.ticks == 0 {
                (orders, lines)
            } else {
                (&none[..orders.len().min(MAX_SEATS)], &[][..])
            };
            let CompletedTick { step, winner } = self.step_told(orders, lines)?;
            advance.ticks += 1;
            advance.winner = winner;
            advance.limited = self.local.is_limited();
            each_tick(step, &mut self.local)?;
            if advance.done() {
                break;
            }
        }
        Ok(advance)
    }

    /// Refuses more seats' orders than any match has; the exact count is checked as a step
    /// begins, after whether the match is over.
    fn at_most_a_seat_each(&self, seats: usize) -> Result<(), GymError> {
        if seats > MAX_SEATS {
            return self.count_orders(seats);
        }
        Ok(())
    }

    fn count_orders(&self, seats: usize) -> Result<(), GymError> {
        if seats != self.seats {
            return Err(GymError::OrderCount {
                expected: self.seats,
                got: seats,
            });
        }
        Ok(())
    }

    pub fn tick(&self) -> u32 {
        self.local.tick()
    }

    pub fn seat_count(&self) -> usize {
        self.seats
    }

    pub const fn tick_limit(&self) -> Option<u32> {
        self.local.tick_limit()
    }

    /// Whether the match sent `MatchOver`.
    pub const fn is_over(&self) -> bool {
        self.result.is_some()
    }

    /// How the match ended, once it did: the winner ([`Team::Neutral`] for a draw) and the final
    /// statistics, exactly as every seat was told them in `MatchOver` (the protocol's end-of-match
    /// message: every seat's kills, deaths, assists, last hits, denies, gold earned and damage).
    /// None while the match runs and for a game cut at its tick limit, which tells no seat.
    pub fn result(&self) -> Option<(Team, &MatchStats)> {
        self.result.as_ref().map(|(winner, stats)| (*winner, stats))
    }

    fn record(&mut self) {
        if !self.recorded {
            return;
        }
        // Drained every tick, recorder or not: a finished recording must not let the match's
        // tape grow.
        let records = self.local.take_records();
        if let Some(recorder) = &mut self.recorder {
            for record in &records {
                recorder.push(record);
            }
        }
    }
}

impl Game<Privileged> {
    /// Builds the match from `spec` and applies `setup` cheats after the opening tick without enabling
    /// match-level cheats afterwards (when `spec.cheats` is `false` and `spec.setup` is empty,
    /// the match remains cheat-free after setup completes and persistent cheat toggles such as
    /// `Wtf`, `AllVision`, `CreepSpawning`, `Invulnerable`, `DemoTowers`, and `DemoCreeps` are
    /// rejected with [`dotaoss_proto::RejectReason::NoCheats`]).
    ///
    /// Unlike [`MatchSpec::setup`], whose cheat targets are projected through the acting seat's
    /// side handles, cheat targets in `setup` use authoritative wire [`EntityId`]s directly.
    /// When `spec.record_meta` is enabled, the setup tick and its events are recorded
    /// contiguously on the replay tape.
    ///
    /// Returns each seat's opening stream (`MatchStart` followed by the restated opening `Tick`).
    pub fn begin_with(
        spec: &MatchSpec,
        setup: &[Cheat],
    ) -> Result<(Self, Vec<Vec<ServerMsg>>), GymError> {
        if setup.len() > MAX_SETUP_CHEATS {
            return Err(GymError::Config("at most MAX_SETUP_CHEATS setup cheats"));
        }
        let (mut game, opening) = Self::new_shared(spec)?;
        if setup.is_empty() {
            return Ok((game, wire_streams(opening)));
        }
        if spec
            .tick_limit
            .is_some_and(|limit| game.local.tick().saturating_add(1) >= limit)
        {
            return Err(GymError::Config(
                "tick_limit leaves no tick after the opening and setup",
            ));
        }
        let slot = spec.picks[0].slot;
        let pairs: Vec<(SlotId, Cheat)> =
            setup.iter().copied().map(|cheat| (slot, cheat)).collect();
        game.local
            .apply_setup_cheats(&pairs)
            .map_err(|error| setup_cheat_error(&game.local, game.seats, &pairs, error))?;
        game.record();
        if game.local.victor().is_some() {
            return Err(GymError::SetupEnded);
        }
        let restated = game.local.restate();
        let mut streams = Vec::with_capacity(game.seats);
        for (seat_opening, seat_restated) in opening.into_iter().zip(restated) {
            let mut stream = Vec::with_capacity(1 + seat_restated.len());
            if let Some(start) = seat_opening.into_iter().next() {
                stream.push(start.into_wire());
            }
            stream.extend(seat_restated);
            streams.push(stream);
        }
        Ok((game, streams))
    }

    /// Applies an atomically validated batch of privileged per-seat setup cheats without turning on
    /// match-level cheats, advancing one trusted tick so items combine and state settles.
    ///
    /// Cheat targets use authoritative wire [`EntityId`]s directly. On rejection, leaves match
    /// state untouched.
    pub fn apply_setup_cheats(&mut self, cheats: &[(SlotId, Cheat)]) -> Result<(), GymError> {
        if cheats.len() > MAX_SETUP_CHEATS {
            return Err(GymError::Config("at most MAX_SETUP_CHEATS setup cheats"));
        }
        self.local
            .apply_setup_cheats(cheats)
            .map_err(|error| setup_cheat_error(&self.local, self.seats, cheats, error))?;
        self.record();
        if self.local.victor().is_some() {
            return Err(GymError::SetupEnded);
        }
        Ok(())
    }

    /// Applies a single privileged cheat to `seat` without advancing the tick or enabling
    /// match-level cheats. Returns whether the cheat was accepted and applied.
    pub fn apply_privileged_cheat(&mut self, seat: usize, cheat: Cheat) -> bool {
        self.local.apply_privileged_cheat(seat, cheat)
    }

    /// Grants `amount` of earned gold to `seat` without advancing the tick or enabling
    /// match-level cheats.
    pub fn grant_earned_gold(&mut self, seat: usize, amount: CheatGold) -> bool {
        self.local.grant_earned_gold(seat, amount)
    }

    /// The whole truth of the match.
    pub fn truth(&self) -> Truth<'_> {
        Truth { local: &self.local }
    }

    /// Like [`Self::advance_batches`], with the world events and orders released each tick.
    /// Ability-slot orders in the released [`SlotOrder`] slice use HUD/view slot numbering matching
    /// the projected bar on the preceding tick (`tick - 1`), not internal ability-book indices.
    pub fn advance_with_facts<E: From<GymError>>(
        &mut self,
        orders: &[&[OutgoingOrder]],
        ticks: u32,
        mut each_tick: impl FnMut(
            Vec<Vec<ServerMsg>>,
            Truth<'_>,
            &[Event],
            &[SlotOrder],
        ) -> Result<(), E>,
    ) -> Result<Advance, E> {
        self.advance_ticks(orders, &[], ticks, |step, local| {
            let streams = on_the_wire(local, step.streams);
            each_tick(streams, Truth { local }, &step.events, &step.orders)
        })
    }

    /// Like [`Self::advance_with_facts`], with each tick's streams as [`Self::step_shared`] tells
    /// them, and each seat's lines on the first tick. Released [`SlotOrder`] ability-slot orders
    /// carry HUD/view slot numbering matching tick `tick - 1`. The streams are lent: what `each_tick`
    /// leaves in them goes back to the match to be reused, so clone a message (a snapshot's is
    /// one reference count) or take it out to keep it.
    pub fn advance_shared_with_facts<E: From<GymError>>(
        &mut self,
        orders: &[&[OutgoingOrder]],
        lines: &[&[Line]],
        ticks: u32,
        mut each_tick: impl FnMut(
            &mut [Vec<LocalMessage>],
            Truth<'_>,
            &[Event],
            &[SlotOrder],
        ) -> Result<(), E>,
    ) -> Result<Advance, E> {
        self.advance_ticks(orders, lines, ticks, |mut step, local| {
            let told = each_tick(
                &mut step.streams,
                Truth { local },
                &step.events,
                &step.orders,
            );
            local.recycle_streams(step.streams);
            told
        })
    }

    /// The match metadata recorded so far, when the spec asked for it: per-minute samples of
    /// every seat (gold, net worth with items, experience, level, kills, last hits, healing…),
    /// kills, purchases, level-ups and fallen buildings, read from the whole map. Ends the
    /// recording; later calls return none.
    pub fn finish(&mut self) -> Result<Option<Meta>, GymError> {
        let Some(recorder) = self.recorder.take() else {
            return Ok(None);
        };
        dotaoss_replay::meta::decode(&recorder.finish())
            .map(Some)
            .map_err(|error| GymError::Meta(format!("{error:?}")))
    }

    /// Mutably borrows the underlying [`LocalMatch`], for privileged harnesses.
    pub fn local_mut(&mut self) -> &mut LocalMatch {
        &mut self.local
    }

    /// Publishes each seat's fresh snapshot of the current tick with no events.
    pub fn restate(&mut self) -> Vec<Vec<ServerMsg>> {
        self.local.restate()
    }
}

/// Everything about a match, hidden or not: for training signals and measurements only.
#[derive(Clone, Copy)]
pub struct Truth<'a> {
    local: &'a LocalMatch,
}

impl<'a> Truth<'a> {
    /// Borrows a lockstep [`LocalMatch`] as a read-only privileged [`Truth`] view.
    pub const fn of(local: &'a LocalMatch) -> Self {
        Self { local }
    }

    /// The underlying lockstep [`LocalMatch`].
    pub const fn local(self) -> &'a LocalMatch {
        self.local
    }

    /// Current simulation tick.
    pub fn tick(self) -> u32 {
        self.local.tick()
    }

    /// Current match clock in ticks (simulation tick plus any game-clock shift).
    pub fn clock(self) -> u32 {
        self.local.clock()
    }

    /// Active match rules.
    pub fn rules(self) -> MatchRules {
        self.local.rules()
    }

    /// The [`SlotId`] of `seat` by index, if in range.
    pub fn seat_slot(self, seat: usize) -> Option<SlotId> {
        self.local.seat_slot(seat)
    }

    /// Scoreboard KDA counts `(kills, deaths, assists)` of `seat`, without allocating a
    /// full [`MatchStats`] snapshot.
    pub fn seat_kda(self, seat: usize) -> Option<(u16, u16, u16)> {
        self.local.seat_kda(seat)
    }

    /// Deterministic hash of the authoritative world state.
    pub fn hash(self) -> u64 {
        self.local.hash()
    }

    /// Winner of the match once finished (`Team::Neutral` is a draw).
    pub fn victor(self) -> Option<Team> {
        self.local.victor()
    }

    /// Simulation tick of the match horn (pregame end).
    pub fn horn_tick(self) -> u32 {
        self.local.horn_tick()
    }

    /// Authoritative wire [`EntityId`] of the hero a seat plays, while it stands.
    pub fn hero_of(self, seat: usize) -> Option<EntityId> {
        self.local.hero_wire_id(seat)
    }

    /// The handle a seat's client knows an authoritative world entity by, once told of it.
    pub fn handle_of(self, seat: usize, world_id: EntityId) -> Option<EntityId> {
        self.local.handle_of_wire(seat, world_id)
    }

    /// The authoritative world entity a seat's client names by `handle`, while that name still
    /// holds: the inverse of [`Self::handle_of`], for training-side diagnosis of what a seat's
    /// order named.
    pub fn entity_named(self, seat: usize, handle: EntityId) -> Option<EntityId> {
        self.local.wire_named(seat, handle)
    }

    /// Authoritative carrier-independent owned net worth of `seat` (credited to the item's owner
    /// rather than its carrier, including stash, courier, and companion bags).
    pub fn owned_net_worth(self, seat: usize) -> i64 {
        self.local.owned_net_worth(seat)
    }

    /// Health currently borrowed by `unit` from an active Unholy Strength toggle (whole points).
    pub fn borrowed_health(self, unit: EntityId) -> i32 {
        self.local.borrowed_health(unit)
    }

    /// Maximum-health increase currently borrowed by `unit` from an active Unholy Strength toggle
    /// (whole points).
    pub fn borrowed_max_health(self, unit: EntityId) -> i32 {
        self.local.borrowed_max_health(unit)
    }

    /// Authoritative wire [`EntityId`] of `seat`'s active companion (such as Spirit Bear), if any.
    pub fn companion(self, seat: usize) -> Option<EntityId> {
        self.local.companion(seat)
    }

    /// Populates `out` with the hero vision audit for `slot`, reusing `out`'s storage.
    pub fn vision_audit(self, slot: SlotId, out: &mut Vec<HeroVisionAudit>) {
        self.local.vision_audit(slot, out);
    }

    /// Populates `out` with hero vision audits for every playable seat, reusing `out`'s storage.
    pub fn vision_audits(self, out: &mut Vec<HeroVisionAudit>) {
        self.local.vision_audits(out);
    }

    /// Edge-to-edge distance in world units between two standing entities, or `None` if either is
    /// absent or has no world position.
    pub fn reach(self, from: EntityId, to: EntityId) -> Option<Fixed> {
        self.local.reach(from, to)
    }

    /// Whether `team` currently sees authoritative entity `unit`.
    pub fn shows(self, team: Team, unit: EntityId) -> bool {
        self.local.shows(team, unit)
    }

    /// Authoritative world position of `unit`, if present.
    pub fn unit_pos(self, unit: EntityId) -> Option<Vec2> {
        self.local.unit_pos(unit)
    }

    /// Whether authoritative entity `unit` currently stands alive.
    pub fn unit_alive(self, unit: EntityId) -> bool {
        self.local.unit_alive(unit)
    }

    /// Whether `seat`'s hero is alive and within shop range.
    pub fn hero_at_shop(self, seat: usize) -> bool {
        self.local.hero_at_shop(seat)
    }

    /// Walk progress state of `seat`'s hero.
    pub fn walk_state(self, seat: usize) -> WalkState {
        self.local.walk_state(seat)
    }

    /// Captures a read-only omniscient [`PrivilegedSnapshot`] into `out`, reusing its buffers.
    pub fn privileged_snapshot_into(self, out: &mut PrivilegedSnapshot) {
        self.local.privileged_snapshot_into(out);
    }

    /// The live scoreboard of every seat, the other side's gold and damage included: hidden
    /// from a player until `MatchOver`.
    pub fn stats(self) -> MatchStats {
        self.local.stats()
    }

    /// The whole map as a spectator of everything sees it.
    pub fn full_view(self) -> WorldView {
        self.local.full_view()
    }
}

/// Each seat's stream as the wire carries it, every seat with a snapshot of its own; the emptied
/// stream buffers go back to the match.
fn on_the_wire(local: &mut LocalMatch, mut streams: Vec<Vec<LocalMessage>>) -> Vec<Vec<ServerMsg>> {
    let told = streams
        .iter_mut()
        .map(|stream| stream.drain(..).map(LocalMessage::into_wire).collect())
        .collect();
    local.recycle_streams(streams);
    told
}

/// One-order-per-seat orders (as many as a match has seats) as batches of one or none.
fn one_each(orders: &[Option<OutgoingOrder>]) -> [&[OutgoingOrder]; MAX_SEATS] {
    let mut given: [&[OutgoingOrder]; MAX_SEATS] = [&[]; MAX_SEATS];
    for (slot, order) in given.iter_mut().zip(orders) {
        *slot = order.as_slice();
    }
    given
}

fn validate(spec: &MatchSpec) -> Result<(), GymError> {
    if spec.picks.is_empty() || spec.picks.len() > MAX_SEATS {
        return Err(GymError::Config("a match needs 1..=MAX_SEATS seats"));
    }
    if let Some(limit) = spec.tick_limit
        && !(1..=MAX_TICK_LIMIT).contains(&limit)
    {
        return Err(GymError::Config("tick_limit must be 1..=MAX_TICK_LIMIT"));
    }
    if spec.setup.len() > MAX_SETUP_CHEATS {
        return Err(GymError::Config("at most MAX_SETUP_CHEATS setup cheats"));
    }
    if spec
        .setup
        .iter()
        .any(|setup| setup.seat >= spec.picks.len())
    {
        return Err(GymError::Config(
            "a setup cheat names a seat the match lacks",
        ));
    }
    for seat in 0..spec.picks.len() {
        let given = spec.setup.iter().filter(|setup| setup.seat == seat).count();
        if given > dotaoss_proto::limits::MAX_ORDERS_PER_TICK {
            return Err(GymError::Config(
                "a seat's setup cheats exceed MAX_ORDERS_PER_TICK",
            ));
        }
    }
    if let Err(error) = dotaoss_world::check_match_rules(
        spec.map,
        spec.rules,
        spec.cheats || !spec.setup.is_empty(),
    ) {
        return Err(match error {
            dotaoss_world::MatchConfigError::UnsupportedMap { .. } => {
                GymError::Config("the map is not one DotaOSS plays")
            }
            dotaoss_world::MatchConfigError::RuleOutOfRange { error } => {
                GymError::Match(error.to_string())
            }
            dotaoss_world::MatchConfigError::NeedsCheats { .. } => {
                GymError::Config("rules require cheats on")
            }
            dotaoss_world::MatchConfigError::WaveLanes { .. } => {
                GymError::Config("match rules name wave lanes absent from the map")
            }
            dotaoss_world::MatchConfigError::Objectives { .. } => {
                GymError::Config("match rules name objectives absent from the map")
            }
            dotaoss_world::MatchConfigError::Runes { .. } => {
                GymError::Config("match rules name runes absent from the map")
            }
            _ => GymError::Config("invalid match rules"),
        });
    }
    if let Some(limit) = spec.death_limit_override
        && !(1..=MAX_DEATH_LIMIT_OVERRIDE).contains(&limit)
    {
        return Err(GymError::Config(
            "death_limit_override must be 1..=MAX_DEATH_LIMIT_OVERRIDE",
        ));
    }
    if let Some(ticks) = spec.fixed_respawn_override
        && !(1..=MAX_TICK_LIMIT).contains(&ticks)
    {
        return Err(GymError::Config(
            "fixed_respawn_override must be 1..=MAX_TICK_LIMIT",
        ));
    }
    Ok(())
}

fn match_config(spec: &MatchSpec) -> MatchConfig {
    let bytes = spec.seed.to_le_bytes();
    MatchConfig {
        match_id: spec.seed,
        master_key: core::array::from_fn(|index| bytes[index % bytes.len()]),
        stream: spec.seed,
        picks: spec.picks.clone(),
        map: spec.map,
        mode: TickMode::Lockstep,
        // Lockstep in-process: nobody acknowledges, and nothing waits on the clock.
        ack_timeout_ticks: 150,
        cheats: spec.cheats || !spec.setup.is_empty(),
        spawn_modifiers: spec.spawn_modifiers.clone(),
        immortal_structures: spec.immortal_structures,
        immortal_heroes: spec.immortal_heroes,
        neutral_items: false,
        death_limit_override: spec.death_limit_override,
        fixed_respawn_override: spec.fixed_respawn_override,
        skip_fountain_linger: false,
        starting_gold_lost: Vec::new(),
        rules: spec.rules,
        catalogue: spec.catalogue,
        economy_events: spec.economy_events.clone(),
    }
}

fn setup_cheat_error(
    local: &LocalMatch,
    seats: usize,
    cheats: &[(SlotId, Cheat)],
    error: SetupCheatError,
) -> GymError {
    match error {
        SetupCheatError::MatchOver => GymError::MatchOver,
        SetupCheatError::TickLimit { tick, limit } => GymError::TickLimit { tick, limit },
        SetupCheatError::Paused => {
            GymError::Config("cannot apply setup cheats while the match is paused")
        }
        SetupCheatError::Rejected { index, reason } => {
            let seat = cheats
                .get(index)
                .and_then(|&(slot, _)| (0..seats).find(|&s| local.seat_slot(s) == Some(slot)))
                .unwrap_or(0);
            GymError::SetupRejected {
                seat,
                index,
                reason,
            }
        }
    }
}

fn local_error(error: LocalError) -> GymError {
    match error {
        LocalError::Config { message } => GymError::Match(message),
        LocalError::OrderCount { expected, got } => GymError::OrderCount { expected, got },
        LocalError::LineCount { expected, got } => GymError::LineCount { expected, got },
        LocalError::LineBatch { seat, len } => GymError::LineBatch { seat, len },
        LocalError::MatchOver => GymError::MatchOver,
        LocalError::TickLimit { tick, limit } => GymError::TickLimit { tick, limit },
    }
}

/// Checks one tick's streams against what a client relies on and returns the winner once the
/// match ended. A seat gets its rejections, then its snapshot, any Workshop observation and
/// the events of that tick. The tick that ends without advancing can omit that sequence.
/// If a `MatchOver` comes, every seat gets the same ending.
fn validate_tick(streams: &[&[LocalMessage]]) -> Result<Option<Team>, GymError> {
    let mut ending: Option<Option<Team>> = None;
    for (seat, messages) in streams.iter().enumerate() {
        let problem = |problem| GymError::Stream { seat, problem };
        let answered = messages
            .iter()
            .take_while(|message| {
                matches!(
                    message.as_wire(),
                    Some(
                        ServerMsg::OrderRejected { .. }
                            | ServerMsg::Heard(_)
                            | ServerMsg::SayRefused { .. }
                    )
                )
            })
            .count();
        let (tick, rest) = match &messages[answered..] {
            [observation, LocalMessage::Tick(record), rest @ ..]
                if record.tick == record.view.tick
                    && matches!(observation.as_wire(), Some(ServerMsg::WorkshopCastability(workshop))
                        if workshop.tick == record.tick && Some(workshop.team) == record.view.viewer) =>
            {
                (Some(record.tick), rest)
            }
            [LocalMessage::Tick(record), rest @ ..] if record.tick == record.view.tick => {
                (Some(record.tick), rest)
            }
            rest => (None, rest),
        };
        let winner = match (rest, rest.first().and_then(LocalMessage::as_wire)) {
            ([], _) if tick.is_some() => None,
            ([_], Some(ServerMsg::MatchOver { winner, stats })) => {
                if tick.is_some_and(|tick| stats.duration.count() != tick.index()) {
                    return Err(problem("MatchOver's duration is not the tick's"));
                }
                Some(*winner)
            }
            _ => {
                return Err(problem("not rejections, Tick, MatchOver"));
            }
        };
        match ending {
            None => ending = Some(winner),
            Some(told) if told != winner => {
                return Err(problem("seats were told different endings"));
            }
            Some(_) => {}
        }
    }
    Ok(ending.flatten())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn validate_wire_tick(streams: &[&[ServerMsg]]) -> Result<Option<Team>, GymError> {
        let local: Vec<Vec<_>> = streams
            .iter()
            .map(|stream| {
                stream
                    .iter()
                    .cloned()
                    .map(|message| match message {
                        ServerMsg::Tick(record) => LocalMessage::Tick(std::sync::Arc::new(*record)),
                        other => LocalMessage::wire(other),
                    })
                    .collect()
            })
            .collect();
        validate_tick(&local.iter().map(Vec::as_slice).collect::<Vec<_>>())
    }

    const NONE: [&[OutgoingOrder]; 10] = [&[]; 10];

    /// Five seats a side on `map`, cut long after any test ends.
    fn five_on_five(
        map: dotaoss_proto::MapId,
        preset: dotaoss_proto::RulePreset,
        seed: u64,
    ) -> MatchSpec {
        let picks = (0..10)
            .map(|slot| dotaoss_proto::Pick {
                slot: dotaoss_proto::SlotId::new(slot).expect("slot"),
                team: if slot < 5 { Team::Radiant } else { Team::Dire },
                hero: dotaoss_proto::HeroId(u16::from(slot)),
            })
            .collect();
        MatchSpec::with_preset(map, preset, picks, seed, 1 << 20)
    }

    fn wired(streams: &[Vec<LocalMessage>]) -> Vec<Vec<ServerMsg>> {
        streams
            .iter()
            .map(|stream| {
                stream
                    .iter()
                    .cloned()
                    .map(LocalMessage::into_wire)
                    .collect()
            })
            .collect()
    }

    fn snapshot(stream: &[LocalMessage]) -> &std::sync::Arc<dotaoss_proto::SideRecord> {
        match stream.first() {
            Some(LocalMessage::Tick(record)) => record,
            _ => panic!("an idle seat's tick begins with its Tick record"),
        }
    }

    #[test]
    fn stepping_shared_and_recycled_tells_every_seat_what_stepping_owned_does() {
        let spec = five_on_five(
            dotaoss_core::DOTA_ID,
            dotaoss_proto::RulePreset::SoloMid,
            17,
        );
        let (mut owned, _) = Game::<Player>::new(&spec).expect("a game");
        let (mut shared, _) = Game::<Player>::new_shared(&spec).expect("a game");
        // Past the horn, so units come into the views that reused storage once held fewer of.
        let until = spec.rules.pregame_ticks.count() + 20 * 30;
        while owned.tick() < until {
            let told = owned.step_batches(&NONE).expect("a tick");
            let streams = shared.step_shared(&NONE, &[]).expect("a tick");
            assert_eq!(wired(&streams), told, "tick {}", owned.tick());
            shared.recycle_streams(streams);
        }
    }

    #[test]
    fn a_sides_seats_share_one_snapshot_of_their_own_side() {
        let (mut game, _) = Game::<Player>::new_shared(&five_on_five(
            dotaoss_core::DOTA_ID,
            dotaoss_proto::RulePreset::SoloMid,
            5,
        ))
        .expect("a game");
        let streams = game.step_shared(&NONE, &[]).expect("a tick");
        for (seat, stream) in streams.iter().enumerate() {
            let (side, first) = if seat < 5 {
                (Team::Radiant, 0)
            } else {
                (Team::Dire, 5)
            };
            assert_eq!(snapshot(stream).view.viewer, Some(side));
            assert!(std::sync::Arc::ptr_eq(
                snapshot(stream),
                snapshot(&streams[first])
            ));
        }
        assert!(
            !std::sync::Arc::ptr_eq(snapshot(&streams[0]), snapshot(&streams[5])),
            "each side is told its own view"
        );
    }

    #[test]
    fn recycled_streams_lend_their_snapshot_storage_to_the_next_tick() {
        let (mut game, _) = Game::<Player>::new_shared(&five_on_five(
            dotaoss_core::DOTA_ID,
            dotaoss_proto::RulePreset::SoloMid,
            5,
        ))
        .expect("a game");
        let players = |streams: &[Vec<LocalMessage>]| {
            [0, 5].map(|seat| snapshot(&streams[seat]).view.players.as_ptr())
        };
        let first = game.step_shared(&NONE, &[]).expect("a tick");
        let storage = players(&first);
        game.recycle_streams(first);
        let second = game.step_shared(&NONE, &[]).expect("a tick");
        assert_eq!(players(&second), storage);
    }

    #[test]
    fn advancing_shared_with_facts_tells_what_advancing_owned_with_facts_does() {
        let spec = five_on_five(
            dotaoss_core::DOTA_ID,
            dotaoss_proto::RulePreset::SoloMid,
            29,
        );
        let (mut owned, _) = Game::<Privileged>::new(&spec).expect("a game");
        let (mut shared, _) = Game::<Privileged>::new(&spec).expect("a game");
        let mut told = Vec::new();
        let owned_end = owned
            .advance_with_facts(&NONE, 90, |streams, truth, events, orders| {
                told.push((
                    streams,
                    truth.stats(),
                    format!("{events:?}"),
                    orders.to_vec(),
                ));
                Ok::<_, GymError>(())
            })
            .expect("ticks");
        let mut ticks = told.into_iter();
        let shared_end = shared
            .advance_shared_with_facts(&NONE, &[], 90, |streams, truth, events, orders| {
                let tick = (wired(streams), truth.stats(), format!("{events:?}"));
                let (streams, stats, events, expected) = ticks.next().expect("as many ticks");
                assert_eq!(tick, (streams, stats, events));
                assert_eq!(orders, expected);
                Ok::<_, GymError>(())
            })
            .expect("ticks");
        assert_eq!(shared_end, owned_end);
        assert!(ticks.next().is_none(), "as many ticks");
    }

    /// The time of one tick of an idle five-on-five once the lanes meet, for each way of stepping
    /// a game: `cargo test --profile test-release -p dotaoss_gym --lib -- --ignored --nocapture
    /// step_cost`.
    #[test]
    #[ignore = "a measurement, not a check"]
    fn step_cost_of_a_five_on_five() {
        const MEASURED: u32 = 900;
        type Stepper = fn(&mut Game<Player>, &[&[OutgoingOrder]]);
        let ways: [(&str, Stepper); 3] = [
            ("owned", |game, none| {
                drop(game.step_batches(none).expect("a tick"))
            }),
            ("shared, dropped", |game, none| {
                drop(game.step_shared(none, &[]).expect("a tick"))
            }),
            ("shared, recycled", |game, none| {
                let streams = game.step_shared(none, &[]).expect("a tick");
                game.recycle_streams(streams);
            }),
        ];
        for (name, step) in ways {
            let spec = five_on_five(
                dotaoss_core::DOTA_ID,
                dotaoss_proto::RulePreset::Default,
                11,
            );
            let (mut game, _) = Game::<Player>::new(&spec).expect("a game");
            let lanes_meet = spec.rules.pregame_ticks.count() + 30 * 30;
            while game.tick() < lanes_meet {
                step(&mut game, &NONE);
            }
            let started = std::time::Instant::now();
            for _ in 0..MEASURED {
                step(&mut game, &NONE);
            }
            println!("{name}: {:?} a tick", started.elapsed() / MEASURED);
        }
    }

    fn tick_of(game: &mut Game<Privileged>) -> Vec<ServerMsg> {
        game.step(&[None, None]).expect("a tick").remove(0)
    }

    #[test]
    fn a_seats_handles_name_the_entities_the_truth_gives_them() {
        let picks = vec![
            dotaoss_proto::Pick {
                slot: dotaoss_proto::SlotId::of::<0>(),
                team: Team::Radiant,
                hero: dotaoss_proto::HeroId::SHADOW_FIEND,
            },
            dotaoss_proto::Pick {
                slot: dotaoss_proto::SlotId::of::<1>(),
                team: Team::Dire,
                hero: dotaoss_proto::HeroId::PUDGE,
            },
        ];
        let spec = MatchSpec::solo_mid(picks, 5, 1_000);
        let (mut game, _) = Game::<Privileged>::new(&spec).expect("a game");
        let tick = tick_of(&mut game);
        let view = tick
            .iter()
            .find_map(|message| match message {
                ServerMsg::Tick(record) => Some(&record.view),
                _ => None,
            })
            .expect("a tick record");
        assert!(!view.units.is_empty());
        let truth = game.truth();
        for unit in &view.units {
            let entity = truth.entity_named(0, unit.id).expect("a named unit stands");
            assert_eq!(truth.handle_of(0, entity), Some(unit.id));
        }
        let hero = truth.hero_of(0).expect("a hero");
        let name = truth.handle_of(0, hero).expect("the seat knows its hero");
        assert_eq!(truth.entity_named(0, name), Some(hero));
        let nobody = dotaoss_proto::EntityId::new(u32::MAX, name.generation());
        assert_eq!(
            truth.entity_named(0, nobody),
            None,
            "a name never given names nothing"
        );
        assert_eq!(truth.entity_named(2, name), None, "no such seat");
    }

    #[test]
    fn a_stream_out_of_its_contract_is_refused() {
        let picks = vec![
            dotaoss_proto::Pick {
                slot: dotaoss_proto::SlotId::of::<0>(),
                team: Team::Radiant,
                hero: dotaoss_proto::HeroId::SHADOW_FIEND,
            },
            dotaoss_proto::Pick {
                slot: dotaoss_proto::SlotId::of::<1>(),
                team: Team::Dire,
                hero: dotaoss_proto::HeroId::PUDGE,
            },
        ];
        let spec = MatchSpec::solo_mid(picks, 5, 1_000);
        let (mut game, _) = Game::<Privileged>::new(&spec).expect("a game");
        let good = tick_of(&mut game);
        assert_eq!(validate_wire_tick(&[&good, &good]), Ok(None));
        let over = ServerMsg::MatchOver {
            winner: Team::Dire,
            stats: game.truth().stats(),
        };
        let mut ended = good.clone();
        ended.push(over.clone());
        assert_eq!(validate_wire_tick(&[&ended, &ended]), Ok(Some(Team::Dire)));
        let refused = |problem| Err(GymError::Stream { seat: 1, problem });
        assert_eq!(
            validate_wire_tick(&[&ended, &good]),
            refused("seats were told different endings")
        );
        let contract = "not rejections, Tick, MatchOver";
        let mut reordered = ended.clone();
        reordered.swap(0, 1);
        assert_eq!(validate_wire_tick(&[&ended, &reordered]), refused(contract));
        let mut wrong_tick = good.clone();
        let ServerMsg::Tick(record) = &mut wrong_tick[0] else {
            panic!("a tick includes its record");
        };
        record.tick = Tick::new(record.tick.index() + 1);
        assert_eq!(validate_wire_tick(&[&good, &wrong_tick]), refused(contract));
        let mut unexpected = good.clone();
        unexpected.insert(0, ServerMsg::Ping);
        assert_eq!(validate_wire_tick(&[&good, &unexpected]), refused(contract));
        assert_eq!(validate_wire_tick(&[&good, &[]]), refused(contract));
        let mut late = good.clone();
        late.push(ServerMsg::MatchOver {
            winner: Team::Dire,
            stats: MatchStats {
                duration: dotaoss_proto::Ticks::new(game.tick() + 1),
                ..game.truth().stats()
            },
        });
        assert_eq!(
            validate_wire_tick(&[&ended, &late]),
            refused("MatchOver's duration is not the tick's")
        );
        // The tick that ends a match without advancing it tells only the ending.
        assert_eq!(
            validate_wire_tick(&[std::slice::from_ref(&over); 2]),
            Ok(Some(Team::Dire))
        );
    }
}
