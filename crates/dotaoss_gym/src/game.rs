//! One in-process lockstep match and its typed actor/critic access split.
//!
//! A [`Game`] hands every seat exactly the stream its connection to a server would carry: its
//! side's view and events, the answers to its own orders, and `MatchOver`. Nothing hidden leaves
//! through it. Omniscient state lives behind [`CriticView`], which exists only on
//! `Game<Privileged>` and `Match<Privileged>`, and never converts into [`dotaoss_proto::WorldView`]
//! or [`dotaoss_bot_sdk::SeatView`]:
//!
//! ```compile_fail,E0599
//! # fn read(game: &dotaoss_gym::Game) {
//! let _ = game.critic(); // only `Game<Privileged>` exposes CriticView
//! # }
//! ```
//!
//! ```compile_fail,E0599
//! # fn read(game: &mut dotaoss_gym::Game) {
//! let _ = game.finish(); // the recorder reads the whole map: privileged only
//! # }
//! ```
//!
//! ```compile_fail,E0308
//! # fn fork(game: &dotaoss_gym::Game) {
//! let _: dotaoss_gym::Game = game.clone(); // a fork knows the future: privileged only
//! # }
//! ```
//!
//! ```compile_fail,E0599
//! # fn read(m: &dotaoss_gym::Match) {
//! let _ = m.critic(); // only `Match<Privileged>` exposes CriticView
//! # }
//! ```
//!
//! ```compile_fail,E0599
//! # fn fork(m: &dotaoss_gym::Match) {
//! let _ = m.checkpoint(); // only `Match<Privileged>` can checkpoint
//! # }
//! ```
//!
//! ```compile_fail,E0599
//! # fn read(envs: &dotaoss_gym::Envs) {
//! let _ = envs.games()[0].critic(); // `Envs<Player>` has no critic
//! # }
//! ```
//!
//! ```compile_fail,E0308
//! # fn leak(critic: dotaoss_gym::CriticView<'_>) -> dotaoss_proto::WorldView {
//! dotaoss_proto::WorldView::from(critic) // CriticView does not convert into WorldView
//! # }
//! ```
//!
//! ```compile_fail,E0308
//! # fn leak<'a>(critic: &'a dotaoss_gym::CriticView<'a>) -> &'a dotaoss_proto::WorldView {
//! critic // CriticView does not deref to WorldView
//! # }
//! ```
//!
//! ```compile_fail,E0308
//! # fn leak(critic: dotaoss_gym::CriticView<'_>) -> dotaoss_bot_sdk::SeatView<'_> {
//! dotaoss_bot_sdk::SeatView::from(critic) // CriticView cannot pass as SeatView
//! # }
//! ```
//!
//! ```compile_fail,E0308
//! # fn leak<'a>(seat: dotaoss_bot_sdk::SeatView<'a>) -> dotaoss_gym::CriticView<'a> {
//! dotaoss_gym::CriticView::from(seat) // SeatView cannot pass as CriticView
//! # }
//! ```
//!
//! ```compile_fail,E0599
//! # fn leak(critic: dotaoss_gym::CriticView<'_>, statics: &dotaoss_client_sdk::MatchStatic) {
//! let _ = critic.omniscient().facts_for(dotaoss_proto::SlotId::of::<0>(), statics);
//! # }
//! ```
//!
//! ```compile_fail,E0599
//! # fn leak(critic: dotaoss_gym::CriticView<'_>) {
//! let _ = critic.local(); // LocalMatch is never exposed through CriticView
//! # }
//! ```
//!
//! ```compile_fail,E0599
//! # fn leak(critic: dotaoss_gym::CriticView<'_>) {
//! let _ = critic.world(); // raw ECS World is never exposed through CriticView
//! # }
//! ```
//!
//! ```compile_fail,E0599
//! # fn leak(critic: dotaoss_gym::CriticView<'_>) {
//! let _ = critic.full_view(); // CriticView exposes OmniscientView, never raw WorldView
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
//! [`Game::result`], the `MatchOver` statistics every seat receives when the match ends.
//!
//! ```
//! # fn read(game: &dotaoss_gym::Game<dotaoss_gym::Privileged>) {
//! let _ = game.critic().omniscient(); // omniscient view without converting to WorldView
//! # }
//! ```

use core::marker::PhantomData;
use std::sync::Arc;

use dotaoss_bot_sdk::OmniscientView;
use dotaoss_proto::{
    Cheat, CheatGold, EntityId, Fixed, Line, MatchInfo, MatchRules, MatchStats, OutgoingOrder,
    RecordedOrder, ReplayRecord, ServerMsg, SlotId, SlotOrder, Team, Tick, TickMode, Vec2,
};
use dotaoss_replay::meta::{Meta, Recorder};
use dotaoss_world::LocalMatchKits as _;
use dotaoss_world::local::{
    LocalError, LocalMatch, LocalMessage, LocalSharedStep, PrivilegedSnapshot, SetupCheatError,
    WalkState, wire_streams,
};
use dotaoss_world::{EconomyEvent, Event, HeroVisionAudit, MatchConfig, OrderDelay, SpawnModifier};

use crate::GymError;
use crate::spec::{
    MAX_DEATH_LIMIT_OVERRIDE, MAX_SETUP_CHEATS, MAX_TICK_LIMIT, MatchSpec, SetupCheat,
};

/// Upper bound on the ticks of one [`Game::advance`].
pub const MAX_ADVANCE_TICKS: u32 = 1 << 16;
/// Upper bound on the seats of a match.
pub const MAX_SEATS: usize = dotaoss_proto::limits::MAX_SEATS;
/// Upper bound on one seat's order batch for one tick.
pub const MAX_ORDERS_PER_TICK: usize = dotaoss_proto::limits::MAX_ORDERS_PER_TICK;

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

/// What a [`Game`] or [`Match`](crate::Match) holder may know: [`Player`] or [`Privileged`].
pub trait Access: sealed::Sealed + Send + Sync + 'static {}

/// Only what the seats' connections carry: what a real client could know.
pub enum Player {}
/// The whole truth besides: [`CriticView`], recording, and checkpoints.
pub enum Privileged {}

impl sealed::Sealed for Player {
    const PRIVILEGED: bool = false;

    fn take_meta(_: &mut Game<Self>) -> Result<Option<Meta>, GymError> {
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

/// How a match ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum End {
    /// One side won the match.
    Won(Team),
    /// The match ended in a draw.
    Draw,
    /// The match reached its configured tick limit without ending under game rules.
    Cut,
    /// The caller or a pause action stopped the match early.
    Stopped,
}

impl End {
    pub(crate) const fn from_outcome(
        winner: Option<Team>,
        limited: bool,
        paused: bool,
    ) -> Option<Self> {
        match winner {
            Some(Team::Neutral) => Some(Self::Draw),
            Some(team) => Some(Self::Won(team)),
            None if limited => Some(Self::Cut),
            None if paused => Some(Self::Stopped),
            None => None,
        }
    }
}

/// How one [`Game::advance`] or [`Match::advance`](crate::Match::advance) went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    /// Simulation ticks stepped in this call.
    pub ticks: u32,
    /// Terminal state if the match ended, reached its tick limit, or stopped.
    pub end: Option<End>,
    /// Whether the match is currently paused (for example via `MatchAction::DebugPause`).
    pub paused: bool,
}

impl Progress {
    /// Whether the match reached a terminal state (`Won`, `Draw`, `Cut`, or `Stopped`).
    #[must_use]
    pub const fn done(&self) -> bool {
        self.end.is_some()
    }

    /// The winning side once the match ended natively (`Team::Neutral` for a draw).
    #[must_use]
    pub const fn winner(&self) -> Option<Team> {
        match self.end {
            Some(End::Won(team)) => Some(team),
            Some(End::Draw) => Some(Team::Neutral),
            _ => None,
        }
    }

    /// Whether the match stopped at its tick limit without a native winner.
    #[must_use]
    pub const fn limited(&self) -> bool {
        matches!(self.end, Some(End::Cut))
    }
}

struct CompletedTick {
    step: LocalSharedStep,
    winner: Option<Team>,
    records: Vec<ReplayRecord>,
}

/// One in-process lockstep match with shared per-team tick snapshots.
pub struct Game<A: Access = Player> {
    local: LocalMatch,
    info: Arc<MatchInfo>,
    seats: usize,
    /// The ending every seat was told in `MatchOver`, once the match ended.
    result: Option<(Team, MatchStats)>,
    /// Whether the match is currently paused (e.g. via `MatchAction::DebugPause`).
    paused: bool,
    /// Whether `LocalMatch` keeps an authoritative replay tape, which must be drained every tick
    /// even after `finish()` or on a `Player` fork so the tape never grows unboundedly.
    recorded: bool,
    /// Whether `MatchSpec::record_replay` was requested for `Match::record`.
    replay_enabled: bool,
    /// Whether the original `MatchSpec` had `record_replay = true` (preserved across checkpoints
    /// for `Start::From` spec validation even though forks disable `replay_enabled`).
    replay_requested: bool,
    /// Whether pre-sink replay records should be buffered until `Match::record` attaches a sink.
    buffer_replay: bool,
    /// Whether this game was forked from a checkpoint (`Start::From`).
    forked: bool,
    recorder: Option<Recorder>,
    /// Buffered authoritative replay records emitted before `Match::record` attaches a sink.
    buffered_records: Vec<ReplayRecord>,
    /// Non-wire `MatchSpec` fields stored for `Start::From` checkpoint spec validation.
    order_delays: Vec<OrderDelay>,
    immortal_heroes: bool,
    immortal_structures: bool,
    spawn_modifiers: Vec<SpawnModifier>,
    economy_events: Vec<EconomyEvent>,
    access: PhantomData<A>,
}

/// A fork knows the future of the match: only a privileged game may be forked.
impl Clone for Game<Privileged> {
    fn clone(&self) -> Self {
        self.clone_for_access::<Privileged>()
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
        let info = opening_match_info(&opening)?;
        let game = Self {
            seats: local.seat_count(),
            local: local.with_tick_limit(Some(limit)),
            info,
            recorded: false,
            replay_enabled: false,
            replay_requested: false,
            buffer_replay: false,
            forked: false,
            result: None,
            paused: false,
            recorder: None,
            buffered_records: Vec::new(),
            order_delays: Vec::new(),
            immortal_heroes: false,
            immortal_structures: false,
            spawn_modifiers: Vec::new(),
            economy_events: Vec::new(),
            access: PhantomData,
        };
        Ok((game, opening))
    }

    /// Builds the match and advances it to its first visible tick, then through its setup
    /// cheats; returns each seat's stream so far as owned wire messages.
    pub fn new(spec: &MatchSpec) -> Result<(Self, Vec<Vec<ServerMsg>>), GymError> {
        Self::new_shared(spec).map(|(game, opening)| (game, wire_streams(opening)))
    }

    /// Opens a game with one immutable snapshot per team on each opening and setup tick.
    pub(crate) fn new_shared(spec: &MatchSpec) -> Result<(Self, Vec<Vec<LocalMessage>>), GymError> {
        validate(spec)?;
        if spec.record_meta && !A::PRIVILEGED {
            return Err(GymError::Config(
                "record_meta reads the whole map: only a Game<Privileged> records",
            ));
        }
        if spec.record_replay && !A::PRIVILEGED {
            return Err(GymError::Config(
                "record_replay reads the whole map: only a Game<Privileged> records",
            ));
        }
        let recorded = spec.record_meta || spec.record_replay;
        let config = match_config(spec);
        let (local, mut opening) =
            LocalMatch::new_shared(&config, &spec.order_delays, recorded).map_err(local_error)?;
        let info = opening_match_info(&opening)?;
        let mut recorder = spec
            .record_meta
            .then(|| Recorder::new().with_rules_identity(dotaoss_world::SIM_FINGERPRINT));
        if let Some(recorder) = &mut recorder
            && let LocalMessage::Wire(start) = &opening[0][0]
        {
            recorder.push(&ReplayRecord::Msg((**start).clone()));
        }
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
            info,
            result: None,
            paused: false,
            recorded,
            replay_enabled: spec.record_replay,
            replay_requested: spec.record_replay,
            buffer_replay: spec.record_replay,
            forked: false,
            recorder,
            buffered_records: Vec::new(),
            order_delays: spec.order_delays.clone(),
            immortal_heroes: spec.immortal_heroes,
            immortal_structures: spec.immortal_structures,
            spawn_modifiers: spec.spawn_modifiers.clone(),
            economy_events: spec.economy_events.clone(),
            access: PhantomData,
        };
        game.drain_records_to_buffer();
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

    /// Starts a match from `spec` and applies `setup` cheats before the first decision without
    /// enabling match-level cheats afterwards (for [`crate::Start::Late`]).
    pub(crate) fn new_late(
        spec: &MatchSpec,
        setup: &[SetupCheat],
    ) -> Result<(Self, Vec<Vec<LocalMessage>>), GymError> {
        if setup.len() > MAX_SETUP_CHEATS {
            return Err(GymError::Config("at most MAX_SETUP_CHEATS setup cheats"));
        }
        if setup.iter().any(|entry| entry.seat >= spec.picks.len()) {
            return Err(GymError::Config(
                "a setup cheat names a seat the match lacks",
            ));
        }
        let (mut game, opening) = Self::new_shared(spec)?;
        if setup.is_empty() {
            return Ok((game, opening));
        }
        if spec
            .tick_limit
            .is_some_and(|limit| game.local.tick().saturating_add(1) >= limit)
        {
            return Err(GymError::Config(
                "tick_limit leaves no tick after the opening and setup",
            ));
        }
        let pairs: Vec<(SlotId, Cheat)> = setup
            .iter()
            .map(|entry| (spec.picks[entry.seat].slot, entry.cheat))
            .collect();
        game.local
            .apply_setup_cheats(&pairs)
            .map_err(|error| setup_cheat_error(&game.local, game.seats, &pairs, error))?;
        game.drain_records_to_buffer();
        if game.local.victor().is_some() {
            return Err(GymError::SetupEnded);
        }
        let restated = game.local.restate();
        let mut streams = Vec::with_capacity(game.seats);
        for (seat_opening, seat_restated) in opening.into_iter().zip(restated) {
            let mut stream = Vec::with_capacity(1 + seat_restated.len());
            if let Some(start) = seat_opening.into_iter().next() {
                stream.push(start);
            }
            for message in seat_restated {
                match message {
                    ServerMsg::Tick(record) => stream.push(LocalMessage::Tick(Arc::new(*record))),
                    other => stream.push(LocalMessage::wire(other)),
                }
            }
            streams.push(stream);
        }
        Ok((game, streams))
    }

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
            self.drain_records_to_buffer();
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

    /// Match terms disclosed to every seat in `MatchStart`.
    #[must_use]
    pub fn info(&self) -> &MatchInfo {
        &self.info
    }

    /// Whether the match is currently paused.
    #[must_use]
    pub const fn is_paused(&self) -> bool {
        self.paused
    }

    /// Submits a match-level action (e.g. `MatchAction::DebugPause`, `Pause`, `Unpause`) for
    /// `seat` and returns each seat's updated pause snapshot.
    pub fn match_action(
        &mut self,
        seat: SlotId,
        action: dotaoss_proto::MatchAction,
    ) -> Result<Vec<Vec<ServerMsg>>, GymError> {
        if self.result.is_some() {
            return Err(GymError::MatchOver);
        }
        let streams = self
            .local
            .match_action(seat, action)
            .map_err(|err| GymError::Match(err.to_string()))?;
        self.paused = streams
            .first()
            .and_then(|stream| stream.last())
            .is_some_and(|msg| matches!(msg, ServerMsg::Tick(rec) if rec.view.pause.is_some()));
        Ok(streams)
    }

    /// Resumes a match paused by `MatchAction::DebugPause`. The next step advances again.
    pub fn resume_debug_pause(&mut self) {
        self.local.resume_debug_pause();
        self.paused = false;
    }

    /// Steps up to `ticks` ticks (`1..=MAX_ADVANCE_TICKS`), applying `orders` and `lines` on the
    /// first tick and lending each tick's shared per-seat streams to `each_tick`.
    ///
    /// Pass `&[]` for `lines` to send no chat lines. Streams left in the slice after `each_tick`
    /// returns are recycled automatically. Stops early on `MatchOver` or at the tick limit.
    pub fn advance<E: From<GymError>>(
        &mut self,
        orders: &[&[OutgoingOrder]],
        lines: &[&[Line]],
        ticks: u32,
        mut each_tick: impl FnMut(&mut [Vec<LocalMessage>]) -> Result<(), E>,
    ) -> Result<Progress, E> {
        self.advance_ticks(
            orders,
            lines,
            ticks,
            |mut step, _records, _end, local, _info| {
                let told = each_tick(&mut step.streams);
                local.recycle_streams(step.streams);
                told
            },
        )
    }

    fn step_told(
        &mut self,
        orders: &[&[OutgoingOrder]],
        lines: &[&[Line]],
    ) -> Result<CompletedTick, GymError> {
        if self.result.is_some() {
            return Err(GymError::MatchOver);
        }
        if orders.len() != self.seats {
            return Err(GymError::OrderCount {
                expected: self.seats,
                got: orders.len(),
            });
        }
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
        let records = self.take_and_record();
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
        Ok(CompletedTick {
            step,
            winner,
            records,
        })
    }

    pub(crate) fn advance_ticks<E: From<GymError>>(
        &mut self,
        orders: &[&[OutgoingOrder]],
        lines: &[&[Line]],
        ticks: u32,
        mut each_tick: impl FnMut(
            LocalSharedStep,
            Vec<ReplayRecord>,
            Option<End>,
            &mut LocalMatch,
            &MatchInfo,
        ) -> Result<(), E>,
    ) -> Result<Progress, E> {
        if !(1..=MAX_ADVANCE_TICKS).contains(&ticks) {
            return Err(GymError::Config("advance ticks must be 1..=MAX_ADVANCE_TICKS").into());
        }
        let none: [&[OutgoingOrder]; MAX_SEATS] = [&[]; MAX_SEATS];
        let mut stepped = 0u32;
        let mut end = None;
        while stepped < ticks {
            let (orders, lines) = if stepped == 0 {
                (orders, lines)
            } else {
                (&none[..orders.len().min(MAX_SEATS)], &[][..])
            };
            let CompletedTick {
                step,
                winner,
                records,
            } = self.step_told(orders, lines)?;
            stepped += 1;
            let limited = self.local.is_limited();
            end = End::from_outcome(winner, limited, false);
            let info = Arc::clone(&self.info);
            each_tick(step, records, end, &mut self.local, &info)?;
            if end.is_some() {
                break;
            }
        }
        Ok(Progress {
            ticks: stepped,
            end,
            paused: self.paused,
        })
    }

    #[must_use]
    pub fn tick(&self) -> u32 {
        self.local.tick()
    }

    #[must_use]
    pub fn seat_count(&self) -> usize {
        self.seats
    }

    #[must_use]
    pub const fn tick_limit(&self) -> Option<u32> {
        self.local.tick_limit()
    }

    /// Whether the match reached its configured tick limit without ending natively.
    #[must_use]
    pub fn is_limited(&self) -> bool {
        self.local.is_limited()
    }

    /// Whether the match sent `MatchOver`.
    #[must_use]
    pub const fn is_over(&self) -> bool {
        self.result.is_some()
    }

    /// How the match ended, once it did: the winner (`Team::Neutral` for a draw) and the final
    /// statistics told in `MatchOver`. None while the match runs and for a cut game.
    #[must_use]
    pub fn result(&self) -> Option<(Team, &MatchStats)> {
        self.result.as_ref().map(|(winner, stats)| (*winner, stats))
    }

    pub(crate) fn stats(&self) -> MatchStats {
        self.local.stats()
    }

    pub(crate) const fn replay_enabled(&self) -> bool {
        self.replay_enabled
    }

    pub(crate) const fn replay_requested(&self) -> bool {
        self.replay_requested
    }

    pub(crate) const fn is_forked(&self) -> bool {
        self.forked
    }

    pub(crate) const fn has_recorder(&self) -> bool {
        self.recorder.is_some()
    }

    pub(crate) fn clear_recorder(&mut self) {
        self.recorder = None;
    }

    pub(crate) fn order_delays(&self) -> &[OrderDelay] {
        &self.order_delays
    }

    pub(crate) const fn immortal_heroes(&self) -> bool {
        self.immortal_heroes
    }

    pub(crate) const fn immortal_structures(&self) -> bool {
        self.immortal_structures
    }

    pub(crate) fn spawn_modifiers(&self) -> &[SpawnModifier] {
        &self.spawn_modifiers
    }

    pub(crate) fn economy_events(&self) -> &[EconomyEvent] {
        &self.economy_events
    }

    pub(crate) const fn buffer_replay(&self) -> bool {
        self.buffer_replay
    }

    pub(crate) fn set_buffer_replay(&mut self, buffer: bool) {
        self.buffer_replay = buffer;
    }

    pub(crate) fn push_buffered_records(&mut self, records: Vec<ReplayRecord>) {
        if self.buffer_replay {
            self.buffered_records.extend(records);
        }
    }

    pub(crate) fn drain_buffered_records(&mut self) -> Vec<ReplayRecord> {
        std::mem::take(&mut self.buffered_records)
    }

    #[cfg(test)]
    pub(crate) fn buffered_records_len(&self) -> usize {
        self.buffered_records.len()
    }

    #[cfg(test)]
    pub(crate) fn local_tape_empty(&mut self) -> bool {
        self.local.take_records().is_empty()
    }

    fn take_and_record(&mut self) -> Vec<ReplayRecord> {
        if !self.recorded {
            return Vec::new();
        }
        // Always drain LocalMatch's tape even after `finish()` or on a `Player` fork:
        // a finished or unprivileged match must not let the underlying tape grow unboundedly.
        let records = self.local.take_records();
        if let Some(recorder) = &mut self.recorder {
            for record in &records {
                recorder.push(record);
            }
        }
        records
    }

    fn drain_records_to_buffer(&mut self) {
        let records = self.take_and_record();
        if A::PRIVILEGED && self.buffer_replay {
            self.buffered_records.extend(records);
        }
    }
}

impl Game<Privileged> {
    /// Clones this privileged game into any access level (used by [`crate::Checkpoint`]).
    pub(crate) fn clone_for_access<B: Access>(&self) -> Game<B> {
        Game {
            local: self.local.clone(),
            info: Arc::clone(&self.info),
            seats: self.seats,
            result: self.result.clone(),
            paused: self.paused,
            // Keep `recorded: self.recorded` even for forks so `take_and_record`
            // keeps draining and discarding `LocalMatch`'s tape instead of leaking it.
            recorded: self.recorded,
            replay_enabled: false,
            replay_requested: self.replay_requested,
            buffer_replay: false,
            forked: true,
            recorder: if B::PRIVILEGED {
                self.recorder.clone()
            } else {
                None
            },
            buffered_records: Vec::new(),
            order_delays: self.order_delays.clone(),
            immortal_heroes: self.immortal_heroes,
            immortal_structures: self.immortal_structures,
            spawn_modifiers: self.spawn_modifiers.clone(),
            economy_events: self.economy_events.clone(),
            access: PhantomData,
        }
    }

    /// Applies an atomically validated batch of privileged per-seat setup cheats without turning on
    /// match-level cheats, advancing one trusted tick so items combine and state settles.
    pub fn apply_setup_cheats(&mut self, cheats: &[(SlotId, Cheat)]) -> Result<(), GymError> {
        let records = self.apply_setup_cheats_with_records(cheats)?;
        if self.buffer_replay {
            self.buffered_records.extend(records);
        }
        Ok(())
    }

    pub(crate) fn apply_setup_cheats_with_records(
        &mut self,
        cheats: &[(SlotId, Cheat)],
    ) -> Result<Vec<ReplayRecord>, GymError> {
        if cheats.len() > MAX_SETUP_CHEATS {
            return Err(GymError::Config("at most MAX_SETUP_CHEATS setup cheats"));
        }
        self.local
            .apply_setup_cheats(cheats)
            .map_err(|error| setup_cheat_error(&self.local, self.seats, cheats, error))?;
        let records = self.take_and_record();
        if self.local.victor().is_some() {
            return Err(GymError::SetupEnded);
        }
        Ok(records)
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

    /// Omniscient read-only view for critics, rewards, and measurements.
    #[must_use]
    pub fn critic(&self) -> CriticView<'_> {
        CriticView {
            local: &self.local,
            info: &self.info,
        }
    }

    /// Like [`Game::advance`], also handing each tick's [`CriticView`], authoritative world
    /// events, and released [`SlotOrder`]s to `each_tick`.
    pub fn advance_with_facts<E: From<GymError>>(
        &mut self,
        orders: &[&[OutgoingOrder]],
        lines: &[&[Line]],
        ticks: u32,
        mut each_tick: impl FnMut(
            &mut [Vec<LocalMessage>],
            CriticView<'_>,
            &[Event],
            &[SlotOrder],
        ) -> Result<(), E>,
    ) -> Result<Progress, E> {
        self.advance_ticks(
            orders,
            lines,
            ticks,
            |mut step, _records, _end, local, info| {
                let told = each_tick(
                    &mut step.streams,
                    CriticView { local, info },
                    &step.events,
                    &step.orders,
                );
                local.recycle_streams(step.streams);
                told
            },
        )
    }

    /// The match metadata recorded so far, when the spec asked for it (`spec.record_meta = true`).
    /// Ends the metadata recording; later calls return `Ok(None)`.
    pub fn finish(&mut self) -> Result<Option<Meta>, GymError> {
        let Some(recorder) = self.recorder.take() else {
            return Ok(None);
        };
        dotaoss_replay::meta::decode(&recorder.finish())
            .map(Some)
            .map_err(|error| GymError::Meta(format!("{error:?}")))
    }

    /// Publishes each seat's fresh snapshot of the current tick with no events.
    pub fn restate(&mut self) -> Vec<Vec<ServerMsg>> {
        self.local.restate()
    }
}

/// Omniscient read-only view for critics, reward shaping, and harness measurements.
///
/// Intentionally does not convert into [`WorldView`], [`dotaoss_bot_sdk::SeatView`], or
/// [`dotaoss_bot_sdk::BotSession`], and never exposes `LocalMatch` or raw ECS state.
#[derive(Clone, Copy)]
pub struct CriticView<'a> {
    local: &'a LocalMatch,
    info: &'a MatchInfo,
}

impl<'a> CriticView<'a> {
    /// Static match terms disclosed at match start.
    #[must_use]
    pub const fn info(self) -> &'a MatchInfo {
        self.info
    }

    /// Captures a read-only omniscient [`PrivilegedSnapshot`] into `out`, reusing its buffers.
    pub fn snapshot_into(self, out: &mut PrivilegedSnapshot) {
        self.local.privileged_snapshot_into(out);
    }

    /// Full-map omniscient view wrapped so it cannot be passed as an actor's [`WorldView`].
    #[must_use]
    pub fn omniscient(self) -> OmniscientView<'static> {
        OmniscientView::from_owned(self.local.full_view())
            .expect("LocalMatch::full_view always has viewer == None")
    }

    /// Live scoreboard of every seat, including hidden gold and damage.
    #[must_use]
    pub fn stats(self) -> MatchStats {
        self.local.stats()
    }

    /// Current simulation tick.
    #[must_use]
    pub fn tick(self) -> u32 {
        self.local.tick()
    }

    /// Current match clock in ticks (simulation tick plus any game-clock shift).
    #[must_use]
    pub fn clock(self) -> u32 {
        self.local.clock()
    }

    /// Active match rules.
    #[must_use]
    pub fn rules(self) -> MatchRules {
        self.local.rules()
    }

    /// The [`SlotId`] of `seat` by index, if in range.
    #[must_use]
    pub fn seat_slot(self, seat: usize) -> Option<SlotId> {
        self.local.seat_slot(seat)
    }

    /// Scoreboard KDA counts `(kills, deaths, assists)` of `seat`.
    #[must_use]
    pub fn seat_kda(self, seat: usize) -> Option<(u16, u16, u16)> {
        self.local.seat_kda(seat)
    }

    /// Deterministic hash of the authoritative world state.
    #[must_use]
    pub fn hash(self) -> u64 {
        self.local.hash()
    }

    /// Winner of the match once finished (`Team::Neutral` is a draw).
    #[must_use]
    pub fn victor(self) -> Option<Team> {
        self.local.victor()
    }

    /// Simulation tick of the match horn (pregame end).
    #[must_use]
    pub fn horn_tick(self) -> u32 {
        self.local.horn_tick()
    }

    /// Authoritative wire [`EntityId`] of the hero a seat plays, while it stands.
    #[must_use]
    pub fn hero_of(self, seat: usize) -> Option<EntityId> {
        self.local.hero_wire_id(seat)
    }

    /// The handle a seat's client knows an authoritative world entity by, once told of it.
    #[must_use]
    pub fn handle_of(self, seat: usize, world_id: EntityId) -> Option<EntityId> {
        self.local.handle_of_wire(seat, world_id)
    }

    /// The authoritative world entity a seat's client names by `handle`, while that name still
    /// holds: the inverse of [`Self::handle_of`].
    #[must_use]
    pub fn entity_named(self, seat: usize, handle: EntityId) -> Option<EntityId> {
        self.local.wire_named(seat, handle)
    }

    /// Authoritative carrier-independent owned net worth of `seat`.
    #[must_use]
    pub fn owned_net_worth(self, seat: usize) -> i64 {
        self.local.owned_net_worth(seat)
    }

    /// Health currently borrowed by `unit` from an active Unholy Strength toggle (whole points).
    #[must_use]
    pub fn borrowed_health(self, unit: EntityId) -> i32 {
        self.local.borrowed_health(unit)
    }

    /// Maximum-health increase currently borrowed by `unit` from an active Unholy Strength toggle.
    #[must_use]
    pub fn borrowed_max_health(self, unit: EntityId) -> i32 {
        self.local.borrowed_max_health(unit)
    }

    /// Authoritative wire [`EntityId`] of `seat`'s active companion (such as Spirit Bear), if any.
    #[must_use]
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

    /// Edge-to-edge distance in world units between two standing entities.
    #[must_use]
    pub fn reach(self, from: EntityId, to: EntityId) -> Option<Fixed> {
        self.local.reach(from, to)
    }

    /// Whether `team` currently sees authoritative entity `unit`.
    #[must_use]
    pub fn shows(self, team: Team, unit: EntityId) -> bool {
        self.local.shows(team, unit)
    }

    /// Authoritative world position of `unit`, if present.
    #[must_use]
    pub fn unit_pos(self, unit: EntityId) -> Option<Vec2> {
        self.local.unit_pos(unit)
    }

    /// Whether authoritative entity `unit` currently stands alive.
    #[must_use]
    pub fn unit_alive(self, unit: EntityId) -> bool {
        self.local.unit_alive(unit)
    }

    /// Whether `seat`'s hero is alive and within shop range.
    #[must_use]
    pub fn hero_at_shop(self, seat: usize) -> bool {
        self.local.hero_at_shop(seat)
    }

    /// Walk progress state of `seat`'s hero.
    #[must_use]
    pub fn walk_state(self, seat: usize) -> WalkState {
        self.local.walk_state(seat)
    }
}

fn opening_match_info(opening: &[Vec<LocalMessage>]) -> Result<Arc<MatchInfo>, GymError> {
    match opening
        .first()
        .and_then(|stream| stream.first())
        .and_then(LocalMessage::as_wire)
    {
        Some(ServerMsg::MatchStart { info }) => Ok(Arc::new((**info).clone())),
        _ => Err(GymError::Stream {
            seat: 0,
            problem: "the opening does not begin with MatchStart",
        }),
    }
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
    let secrets = dotaoss_world::MatchSecrets::seeded(spec.seed);
    MatchConfig {
        match_id: secrets.match_id,
        master_key: secrets.master_key,
        stream: secrets.stream,
        picks: spec.picks.clone(),
        map: spec.map,
        mode: TickMode::Lockstep,
        ack_timeout_ticks: 150,
        cheats: spec.cheats || !spec.setup.is_empty(),
        spawn_modifiers: spec.spawn_modifiers.clone(),
        immortal_structures: spec.immortal_structures,
        immortal_heroes: spec.immortal_heroes,
        neutral_items: spec.neutral_items,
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
                        ServerMsg::Tick(record) => LocalMessage::Tick(Arc::new(*record)),
                        other => LocalMessage::wire(other),
                    })
                    .collect()
            })
            .collect();
        validate_tick(&local.iter().map(Vec::as_slice).collect::<Vec<_>>())
    }

    const NONE: [&[OutgoingOrder]; 10] = [&[]; 10];

    fn five_on_five(
        map: dotaoss_proto::MapId,
        preset: dotaoss_proto::RulePreset,
        seed: u64,
    ) -> MatchSpec {
        let picks = (0..10)
            .map(|slot| dotaoss_proto::Pick {
                slot: SlotId::new(slot).expect("slot"),
                team: if slot < 5 { Team::Radiant } else { Team::Dire },
                hero: dotaoss_proto::HeroId(u16::from(slot)),
            })
            .collect();
        MatchSpec::with_preset(map, preset, picks, seed, 1 << 20)
    }

    fn snapshot(stream: &[LocalMessage]) -> &Arc<dotaoss_proto::SideRecord> {
        match stream.first() {
            Some(LocalMessage::Tick(record)) => record,
            _ => panic!("an idle seat's tick begins with its Tick record"),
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
        game.advance::<GymError>(&NONE, &[], 1, |streams| {
            for (seat, stream) in streams.iter().enumerate() {
                let (side, first) = if seat < 5 {
                    (Team::Radiant, 0)
                } else {
                    (Team::Dire, 5)
                };
                assert_eq!(snapshot(stream).view.viewer, Some(side));
                assert!(Arc::ptr_eq(snapshot(stream), snapshot(&streams[first])));
            }
            assert!(
                !Arc::ptr_eq(snapshot(&streams[0]), snapshot(&streams[5])),
                "each side is told its own view"
            );
            Ok(())
        })
        .expect("a tick");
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
        let mut seen = Vec::new();
        game.advance::<GymError>(&NONE, &[], 2, |streams| {
            seen.push(players(streams));
            Ok(())
        })
        .expect("two ticks");
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[1], seen[0]);
    }

    #[test]
    fn recorded_meta_game_never_buffers_replay_records_before_or_after_finish() {
        let mut spec = five_on_five(
            dotaoss_core::DOTA_ID,
            dotaoss_proto::RulePreset::Default,
            11,
        );
        spec.record_meta = true;
        let (mut game, _) = Game::<Privileged>::new(&spec).expect("recorded game");
        assert_eq!(game.buffered_records_len(), 0);
        assert!(game.local_tape_empty());

        game.advance::<GymError>(&NONE, &[], 1_500, |_| Ok(()))
            .expect("1500 ticks");
        assert_eq!(game.buffered_records_len(), 0);
        assert!(game.local_tape_empty());

        let meta = game.finish().expect("finish").expect("meta recorded");
        assert!(!meta.records.is_empty());

        game.advance::<GymError>(&NONE, &[], 1_500, |_| Ok(()))
            .expect("post-finish ticks");
        assert_eq!(game.buffered_records_len(), 0);
        assert!(game.local_tape_empty());
    }

    #[test]
    fn a_seats_handles_name_the_entities_critic_gives_them() {
        let picks = vec![
            dotaoss_proto::Pick {
                slot: SlotId::of::<0>(),
                team: Team::Radiant,
                hero: dotaoss_proto::HeroId::SHADOW_FIEND,
            },
            dotaoss_proto::Pick {
                slot: SlotId::of::<1>(),
                team: Team::Dire,
                hero: dotaoss_proto::HeroId::PUDGE,
            },
        ];
        let spec = MatchSpec::solo_mid(picks, 5, 1_000);
        let (mut game, _) = Game::<Privileged>::new(&spec).expect("a game");
        let mut units = Vec::new();
        game.advance::<GymError>(&[&[], &[]], &[], 1, |streams| {
            units = snapshot(&streams[0]).view.units.clone();
            Ok(())
        })
        .expect("a tick");
        assert!(!units.is_empty());
        let critic = game.critic();
        for unit in &units {
            let entity = critic
                .entity_named(0, unit.id)
                .expect("a named unit stands");
            assert_eq!(critic.handle_of(0, entity), Some(unit.id));
        }
        let hero = critic.hero_of(0).expect("a hero");
        let name = critic.handle_of(0, hero).expect("the seat knows its hero");
        assert_eq!(critic.entity_named(0, name), Some(hero));
        let nobody = EntityId::new(u32::MAX, name.generation());
        assert_eq!(critic.entity_named(0, nobody), None);
        assert_eq!(critic.entity_named(2, name), None);
    }

    #[test]
    fn a_stream_out_of_its_contract_is_refused() {
        let picks = vec![
            dotaoss_proto::Pick {
                slot: SlotId::of::<0>(),
                team: Team::Radiant,
                hero: dotaoss_proto::HeroId::SHADOW_FIEND,
            },
            dotaoss_proto::Pick {
                slot: SlotId::of::<1>(),
                team: Team::Dire,
                hero: dotaoss_proto::HeroId::PUDGE,
            },
        ];
        let spec = MatchSpec::solo_mid(picks, 5, 1_000);
        let (mut game, _) = Game::<Privileged>::new(&spec).expect("a game");
        let mut good = Vec::new();
        game.advance::<GymError>(&[&[], &[]], &[], 1, |streams| {
            good = streams[0]
                .iter()
                .cloned()
                .map(LocalMessage::into_wire)
                .collect();
            Ok(())
        })
        .expect("a tick");
        assert_eq!(validate_wire_tick(&[&good, &good]), Ok(None));
        let over = ServerMsg::MatchOver {
            winner: Team::Dire,
            stats: game.critic().stats(),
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
                ..game.critic().stats()
            },
        });
        assert_eq!(
            validate_wire_tick(&[&ended, &late]),
            refused("MatchOver's duration is not the tick's")
        );
        assert_eq!(
            validate_wire_tick(&[std::slice::from_ref(&over); 2]),
            Ok(Some(Team::Dire))
        );
    }
}
