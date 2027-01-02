//! Unified in-process match runner: [`Match`], [`play`], [`Start`], [`Checkpoint`], [`Report`].

use std::collections::BTreeMap;
use std::num::NonZeroUsize;
use std::sync::Arc;

use dotaoss_bot_sdk::orders::{Delivery, delivery};
use dotaoss_bot_sdk::{
    Bot, BotError, BotOrder, BotRng, BotSeat, BotSession, Commands, LocalStreamMsg, Refusal,
    Roster, SeatView, Turn, fold_local_streams,
};
use dotaoss_client_sdk::{AckPolicy, IssuedOrder, MatchStatic, SessionOptions};
use dotaoss_proto::{
    AbortReason, Cheat, CheatGold, Line, MatchAction, MatchInfo, MatchStats, Order, OutgoingOrder,
    RejectReason, ReplayRecord, SeatOrder, ServerMsg, SlotId, SlotOrder, Team, Tick, Ticks,
};
use dotaoss_replay::meta::Meta;
use dotaoss_world::Event;
use dotaoss_world::local::{LocalMatch, LocalMessage};

use crate::{
    Access, CriticView, End, Game, GymError, MAX_LINES_PER_TICK, MAX_ORDERS_PER_TICK, MAX_SEATS,
    MatchSpec, Player, Privileged, Progress, SetupCheat, seat_seed,
};

/// Maximum non-fatal faults retained in [`Report::faults`] per match.
const MAX_FAULTS: usize = 1024;

/// How a [`Match`] begins.
#[derive(Clone)]
pub enum Start {
    /// Start cleanly from tick 1 of `spec`.
    Fresh,
    /// Start from `spec` and apply privileged setup cheats before the first decision without
    /// leaving match-level cheats enabled (`info.cheats` remains `spec.cheats`).
    Late(Vec<SetupCheat>),
    /// Resume from an immutable [`Checkpoint`] captured from a [`Match<Privileged>`].
    ///
    /// `spec` must match the checkpoint's match terms (`seed`, `map`, `picks`, `tick_limit`,
    /// effective `rules`, `catalogue`, `neutral_items`, `cheats`, `order_delays`,
    /// `immortal_heroes`, `immortal_structures`, `spawn_modifiers`, and `economy_events`);
    /// mismatches—or enabling `record_meta` / `record_replay` when the checkpoint did not record
    /// them—are rejected with [`GymError::Config`]. Forked matches cannot stream replays via
    /// [`Match::record`].
    From(Arc<Checkpoint>),
}

/// Opaque snapshot of a [`Match<Privileged>`] that can be resumed into any [`Match<A>`].
#[derive(Clone)]
pub struct Checkpoint {
    game: Game<Privileged>,
    sessions: Vec<BotSession>,
    orders: Vec<Vec<OutgoingOrder>>,
    lines: Vec<Vec<Line>>,
    seed: u64,
    controllers: Vec<Controller>,
    seen_refusals: Vec<u64>,
    refusals: Refusals,
    faults: Vec<Fault>,
    digest: DigestState,
    stopped: bool,
    poisoned: bool,
}

/// One `(order_kind, reason)` bucket of refused bot orders, retaining the first example.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefusalBucket {
    pub order_kind: &'static str,
    pub reason: RejectReason,
    pub count: u64,
    pub first: Refusal,
}

/// Refused bot orders across a match, grouped by order kind and [`RejectReason`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Refusals {
    pub total: u64,
    buckets: BTreeMap<(&'static str, u16), RefusalBucket>,
}

impl Refusals {
    pub(crate) fn record(&mut self, refusal: Refusal) {
        self.total = self.total.saturating_add(1);
        let order_kind = bot_order_kind(refusal.order);
        let key = (order_kind, reject_reason_key(refusal.reason));
        self.buckets
            .entry(key)
            .and_modify(|bucket| bucket.count = bucket.count.saturating_add(1))
            .or_insert_with(|| RefusalBucket {
                order_kind,
                reason: refusal.reason,
                count: 1,
                first: refusal,
            });
    }

    /// Total refused orders recorded.
    #[must_use]
    pub const fn total(&self) -> u64 {
        self.total
    }

    /// Whether zero refusals were recorded.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.total == 0
    }

    /// Grouped refusal counts and first examples in deterministic `(order_kind, reason)` order.
    pub fn buckets(&self) -> impl Iterator<Item = &RefusalBucket> {
        self.buckets.values()
    }

    /// Number of refusals matching `(order_kind, reason)`.
    #[must_use]
    pub fn count(&self, order_kind: &'static str, reason: RejectReason) -> u64 {
        self.buckets
            .get(&(order_kind, reject_reason_key(reason)))
            .map_or(0, |bucket| bucket.count)
    }
}

/// A non-fatal fault recorded during a match.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fault {
    pub tick: u32,
    pub seat: usize,
    pub message: String,
}

/// Complete summary of a match, including its deterministic order-and-outcome digest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub end: End,
    pub ticks: u32,
    pub stats: MatchStats,
    pub refusals: Refusals,
    pub faults: Vec<Fault>,
    pub digest: u64,
    /// Recorded match metadata when `spec.record_meta = true` on a `Privileged` match finalized
    /// via [`Envs::step`](crate::Envs::step) or [`Match::stop`].
    pub meta: Option<Meta>,
}

/// Sink receiving authoritative [`ReplayRecord`] frames from [`Match<Privileged>::record`].
pub trait ReplaySink: Send {
    fn push(&mut self, record: &ReplayRecord) -> Result<(), String>;
    fn finish(&mut self) -> Result<(), String> {
        Ok(())
    }
}

impl<F> ReplaySink for F
where
    F: FnMut(&ReplayRecord) -> Result<(), String> + Send,
{
    fn push(&mut self, record: &ReplayRecord) -> Result<(), String> {
        self(record)
    }
}

/// Factory function that seats one team's bot given its [`Roster`].
pub type Sit<'a> = &'a mut dyn FnMut(Roster<'_>) -> Result<Box<dyn Bot>, BotError>;

/// Plays a complete match between two team factories `[radiant, dire]` and returns its [`Report`].
pub fn play(spec: &MatchSpec, players: [Sit<'_>; 2]) -> Result<Report, GymError> {
    let [radiant_sit, dire_sit] = players;
    let radiant_seats: Vec<BotSeat> = spec
        .picks
        .iter()
        .filter(|pick| pick.team == Team::Radiant)
        .map(|pick| BotSeat {
            slot: pick.slot,
            hero: pick.hero,
        })
        .collect();
    let dire_seats: Vec<BotSeat> = spec
        .picks
        .iter()
        .filter(|pick| pick.team == Team::Dire)
        .map(|pick| BotSeat {
            slot: pick.slot,
            hero: pick.hero,
        })
        .collect();
    let radiant = radiant_sit(Roster {
        team: Team::Radiant,
        seats: &radiant_seats,
    })
    .map_err(|err| GymError::Bot(err.to_string()))?;
    let dire = dire_sit(Roster {
        team: Team::Dire,
        seats: &dire_seats,
    })
    .map_err(|err| GymError::Bot(err.to_string()))?;

    let required_stack = [radiant.stack_size(), dire.stack_size()]
        .into_iter()
        .flatten()
        .map(NonZeroUsize::get)
        .max();

    let run = move |mut radiant: Box<dyn Bot>, mut dire: Box<dyn Bot>, stack: Option<usize>| {
        if let Some(bytes) = stack {
            radiant.set_stack_bytes(bytes);
            dire.set_stack_bytes(bytes);
        }
        let mut m = Match::<Player>::start(spec, Start::Fresh)?;
        m.play_bots(&mut [radiant.as_mut(), dire.as_mut()])
    };

    if let Some(bytes) = required_stack {
        std::thread::scope(|scope| {
            std::thread::Builder::new()
                .name("dotaoss-play".to_owned())
                .stack_size(bytes)
                .spawn_scoped(scope, move || run(radiant, dire, Some(bytes)))
                .map_err(|err| GymError::Match(err.to_string()))?
                .join()
                .map_err(|_| GymError::Panicked { position: 0 })?
        })
    } else {
        run(radiant, dire, None)
    }
}

/// Deterministic FNV-1a 64-bit accumulator for [`Report::digest`].
#[derive(Clone, Copy, Debug)]
struct DigestState(u64);

impl DigestState {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;

    fn new(info: &MatchInfo) -> Self {
        let mut state = Self(Self::OFFSET);
        state.u64(info.match_id);
        state.u16(info.map.0);
        state.u16(info.tick_rate);
        state.u64(info.picks.len() as u64);
        for pick in &info.picks {
            state.u8(pick.slot.index());
            state.u8(team_tag(pick.team));
            state.u16(pick.hero.0);
        }
        state
    }

    fn bytes(&mut self, data: &[u8]) {
        for &byte in data {
            self.0 ^= u64::from(byte);
            self.0 = self.0.wrapping_mul(Self::PRIME);
        }
    }

    fn u8(&mut self, value: u8) {
        self.bytes(&[value]);
    }

    fn u16(&mut self, value: u16) {
        self.bytes(&value.to_le_bytes());
    }

    fn u32(&mut self, value: u32) {
        self.bytes(&value.to_le_bytes());
    }

    fn u64(&mut self, value: u64) {
        self.bytes(&value.to_le_bytes());
    }

    fn i32(&mut self, value: i32) {
        self.bytes(&value.to_le_bytes());
    }

    fn record_orders(&mut self, tick: u32, orders: &[SlotOrder]) {
        if orders.is_empty() {
            return;
        }
        self.u32(tick);
        self.u64(orders.len() as u64);
        for entry in orders {
            self.u8(entry.slot.index());
            if let Ok(encoded) = dotaoss_proto::encode_frame_to_vec(&entry.order) {
                self.u64(encoded.len() as u64);
                self.bytes(&encoded);
            }
        }
    }

    fn finish(mut self, end: End, ticks: u32, stats: &MatchStats) -> u64 {
        self.u8(match end {
            End::Won(Team::Radiant) => 1,
            End::Won(Team::Dire) => 2,
            End::Won(_) => 3,
            End::Draw => 4,
            End::Cut => 5,
            End::Stopped => 6,
        });
        self.u32(ticks);
        self.u32(stats.duration.count());
        self.u64(stats.slots.len() as u64);
        for slot in &stats.slots {
            self.u8(slot.slot.index());
            self.u16(slot.kills);
            self.u16(slot.deaths);
            self.u16(slot.assists);
            self.u16(slot.last_hits);
            self.u16(slot.denies);
            self.i32(slot.net_worth);
            self.i32(slot.current_net_worth);
            self.i32(slot.hero_damage);
            self.i32(slot.structure_damage);
        }
        self.0
    }
}

/// One in-process match with per-seat filtered client sessions and typed views.
pub struct Match<A: Access = Player> {
    pub(crate) game: Game<A>,
    sessions: Vec<BotSession>,
    orders: Vec<Vec<OutgoingOrder>>,
    lines: Vec<Vec<Line>>,
    seed: u64,
    controllers: Vec<Controller>,
    seen_refusals: Vec<u64>,
    refusals: Refusals,
    faults: Vec<Fault>,
    digest: DigestState,
    stopped: bool,
    poisoned: bool,
    replay_sink: Option<Box<dyn ReplaySink>>,
    replay_closed: bool,
}

#[derive(Clone)]
struct Controller {
    seats: Vec<SlotId>,
    rng: BotRng,
}

impl Controller {
    fn for_seats(seats: &[SlotId], match_seed: u64) -> Self {
        let seed = seat_seed(match_seed, usize::from(seats[0].index()));
        Self {
            seats: seats.to_vec(),
            rng: BotRng::new(seed),
        }
    }

    fn ask(
        &mut self,
        bot: &mut dyn Bot,
        sessions: &[BotSession],
        tick: u32,
    ) -> Result<Commands, GymError> {
        let mut commands = Commands::for_seats(&self.seats)
            .map_err(|_| GymError::Config("invalid bot seat set"))?;
        let mut controlled = [&sessions[0]; MAX_SEATS / 2];
        let count = self.seats.len();
        for (view, &slot) in controlled.iter_mut().zip(&self.seats) {
            *view = sessions
                .iter()
                .find(|s| s.slot() == Some(slot))
                .ok_or(GymError::Config("missing controlled seat"))?;
        }
        let turn = Turn {
            tick: Tick::new(tick),
            sessions: &controlled[..count],
            rng: &mut self.rng,
        };
        bot.think(turn, &mut commands)
            .map_err(|e| GymError::Bot(e.to_string()))?;
        if bot.seats() != self.seats.as_slice() {
            return Err(GymError::Config("bot seat plan changed"));
        }
        Ok(commands)
    }
}

impl<A: Access> Match<A> {
    /// Starts a match from `spec` according to `start`.
    pub fn start(spec: &MatchSpec, start: Start) -> Result<Self, GymError> {
        match start {
            Start::Fresh => {
                let (game, opening) = Game::<A>::new_shared(spec)?;
                Self::open(game, opening, spec.seed).map(|(m, _)| m)
            }
            Start::Late(setup) => {
                let (game, opening) = Game::<A>::new_late(spec, &setup)?;
                Self::open(game, opening, spec.seed).map(|(m, _)| m)
            }
            Start::From(checkpoint) => {
                validate_checkpoint_spec(spec, &checkpoint)?;
                let mut game = checkpoint.game.clone_for_access::<A>();
                if !spec.record_meta {
                    game.clear_recorder();
                }
                Ok(Self {
                    game,
                    sessions: checkpoint.sessions.clone(),
                    orders: checkpoint.orders.clone(),
                    lines: checkpoint.lines.clone(),
                    seed: checkpoint.seed,
                    controllers: checkpoint.controllers.clone(),
                    seen_refusals: checkpoint.seen_refusals.clone(),
                    refusals: checkpoint.refusals.clone(),
                    faults: checkpoint.faults.clone(),
                    digest: checkpoint.digest,
                    stopped: checkpoint.stopped,
                    poisoned: checkpoint.poisoned,
                    replay_sink: None,
                    replay_closed: false,
                })
            }
        }
    }

    /// Convenience constructor for [`Match::start(spec, Start::Fresh)`](Match::start).
    pub fn new(spec: &MatchSpec) -> Result<Self, GymError> {
        Self::start(spec, Start::Fresh)
    }

    /// Starts a match from an already-drafted [`crate::LocalLobby`].
    pub fn from_lobby(
        lobby: crate::LocalLobby,
        seed: u64,
        limit: u32,
    ) -> Result<(Self, MatchInfo), GymError> {
        let (game, opening) = Game::<A>::from_lobby(lobby, limit)?;
        Self::open(game, opening, seed)
    }

    fn open(
        game: Game<A>,
        mut opening: Vec<Vec<LocalMessage>>,
        seed: u64,
    ) -> Result<(Self, MatchInfo), GymError> {
        let info = match opening
            .first()
            .and_then(|stream| stream.first())
            .and_then(LocalMessage::as_wire)
        {
            Some(ServerMsg::MatchStart { info }) => info,
            _ => {
                return Err(GymError::Stream {
                    seat: 0,
                    problem: "the opening does not begin with MatchStart",
                });
            }
        };
        let statics = MatchStatic::new(info).map_err(|error| session_error(0, error))?;
        let options = SessionOptions {
            ack: AckPolicy::Never,
            ..SessionOptions::default()
        };
        let mut sessions = info
            .picks
            .iter()
            .enumerate()
            .map(|(seat, pick)| {
                BotSession::seat(Arc::clone(&statics), pick.slot, None, options)
                    .map_err(|error| session_error(seat, error))
            })
            .collect::<Result<Vec<_>, _>>()?;
        if sessions.len() != opening.len()
            || opening.iter().any(|stream| {
                !matches!(stream.first().and_then(LocalMessage::as_wire), Some(ServerMsg::MatchStart { info: other }) if other == info)
            })
        {
            return Err(GymError::Config(
                "local seats received different match terms",
            ));
        }
        let info = (**info).clone();
        for stream in &mut opening {
            stream.remove(0);
        }
        fold_local(&mut sessions, &mut opening)?;
        let seats = sessions.len();
        let digest = DigestState::new(&info);
        let mut m = Self {
            game,
            sessions,
            orders: vec![Vec::new(); seats],
            lines: vec![Vec::new(); seats],
            seed,
            controllers: Vec::new(),
            seen_refusals: vec![0; seats],
            refusals: Refusals::default(),
            faults: Vec::new(),
            digest,
            stopped: false,
            poisoned: false,
            replay_sink: None,
            replay_closed: false,
        };
        m.harvest_refusals();
        Ok((m, info))
    }

    /// Disclosed match metadata from `MatchStart`.
    #[must_use]
    pub fn info(&self) -> &MatchInfo {
        self.game.info()
    }

    /// Current simulation tick.
    #[must_use]
    pub fn tick(&self) -> u32 {
        self.game.tick()
    }

    /// Number of playable seats in this match.
    #[must_use]
    pub fn seat_count(&self) -> usize {
        self.sessions.len()
    }

    /// Winning side if the match ended natively (`Team::Neutral` is a draw).
    #[must_use]
    pub fn outcome(&self) -> Option<Team> {
        self.game.result().map(|(team, _)| team)
    }

    /// Whether the match ended natively (`MatchOver`).
    #[must_use]
    pub const fn is_over(&self) -> bool {
        self.game.is_over()
    }

    /// Whether the match is currently paused.
    #[must_use]
    pub const fn is_paused(&self) -> bool {
        self.game.is_paused()
    }

    /// Creates an empty [`Commands`] pre-sized for every seat of this match (sorted by slot).
    #[must_use]
    pub fn commands(&self) -> Commands {
        let mut slots: Vec<SlotId> = self
            .sessions
            .iter()
            .filter_map(|session| session.slot())
            .collect();
        slots.sort_unstable_by_key(|slot| slot.index());
        Commands::for_match(&slots).expect("match slots are distinct and bounded")
    }

    /// Read-only [`SeatView`] for every seat of this match, in roster order.
    pub fn seats(&self) -> impl Iterator<Item = SeatView<'_>> {
        self.sessions.iter().filter_map(SeatView::from_session)
    }

    /// Read-only [`SeatView`] for one seat by [`SlotId`].
    pub fn seat(&self, slot: SlotId) -> Result<SeatView<'_>, GymError> {
        let session = self.session(slot)?;
        SeatView::from_session(session).ok_or(GymError::Config("seat has no snapshot"))
    }

    /// Underlying filtered [`BotSession`] for `slot`.
    pub fn session(&self, slot: SlotId) -> Result<&BotSession, GymError> {
        Ok(&self.sessions[self.position(slot)?])
    }

    /// Recent refusals across all seats in roster order.
    #[must_use]
    pub fn refusals(&self) -> &Refusals {
        &self.refusals
    }

    /// Non-fatal faults observed during this match.
    #[must_use]
    pub fn faults(&self) -> &[Fault] {
        &self.faults
    }

    fn position(&self, slot: SlotId) -> Result<usize, GymError> {
        self.sessions
            .iter()
            .position(|s| s.slot() == Some(slot))
            .ok_or(GymError::Config("unknown match seat"))
    }

    fn ready(&self) -> Result<(), GymError> {
        if self.poisoned {
            return Err(GymError::Poisoned);
        }
        if self.stopped {
            return Err(GymError::MatchStopped);
        }
        if self.game.is_over() {
            return Err(GymError::MatchOver);
        }
        if let Some(limit) = self.game.tick_limit()
            && self.tick() >= limit
        {
            return Err(GymError::TickLimit {
                tick: self.tick(),
                limit,
            });
        }
        Ok(())
    }

    /// Asks `bot` for its turn on the current tick without submitting its orders.
    ///
    /// Multiple bots controlling disjoint single-team seat sets may be asked before passing their
    /// returned [`Commands`] to [`Match::give`].
    pub fn ask(&mut self, bot: &mut dyn Bot) -> Result<Commands, GymError> {
        self.ready()?;
        let controller_idx = self.controller_for(bot.seats())?;
        let tick = self.game.tick();
        self.controllers[controller_idx].ask(bot, &self.sessions, tick)
    }

    /// Stages the orders, chat lines, and match actions from `commands` for the next tick,
    /// returning the number of orders queued after repeat suppression.
    ///
    /// Bot orders pass through the shared repeat-suppression delivery rule (`delivery`), while
    /// match actions (such as `MatchAction::DebugPause`) apply immediately. Refused match actions
    /// are recorded in [`Match::faults`] and [`Report::faults`].
    pub fn give(&mut self, commands: &Commands) -> Result<usize, GymError> {
        self.ready()?;
        self.give_inner(commands, true)
    }

    /// Like [`Match::give`], submitting every order in `commands` directly without repeat
    /// suppression (for external batched policies in [`crate::Envs`]).
    pub(crate) fn give_direct(&mut self, commands: &Commands) -> Result<usize, GymError> {
        self.ready()?;
        self.give_inner(commands, false)
    }

    fn give_inner(&mut self, commands: &Commands, filter_repeats: bool) -> Result<usize, GymError> {
        // Validate every slot and batch bound before mutating any session ledger.
        let mut add_orders = [0usize; MAX_SEATS];
        let mut add_lines = [0usize; MAX_SEATS];
        for (slot, _) in commands.iter() {
            let seat = self.position(slot)?;
            add_orders[seat] += 1;
            if self.orders[seat].len() + add_orders[seat] > MAX_ORDERS_PER_TICK {
                return Err(GymError::OrderBatch {
                    seat,
                    len: self.orders[seat].len() + add_orders[seat],
                });
            }
        }
        for (slot, _) in commands.lines() {
            let seat = self.position(slot)?;
            add_lines[seat] += 1;
            if self.lines[seat].len() + add_lines[seat] > MAX_LINES_PER_TICK {
                return Err(GymError::LineBatch {
                    seat,
                    len: self.lines[seat].len() + add_lines[seat],
                });
            }
        }
        for (slot, _) in commands.actions() {
            let _ = self.position(slot)?;
        }

        for (slot, line) in commands.lines() {
            let seat = self.position(slot)?;
            self.lines[seat].push(line.clone());
        }
        let mut queued = 0usize;
        for (slot, order) in commands.iter() {
            let seat = self.position(slot)?;
            let session = &mut self.sessions[seat];
            if !filter_repeats || delivery(session, order.clone()) == Delivery::Send {
                let mut seat_ref = session.seated().map_err(|e| session_error(seat, e))?;
                let seen = seat_ref.latest();
                let orders = &mut self.orders[seat];
                seat_ref
                    .issue_unchecked(order.clone(), seen, |outgoing| {
                        orders.push(outgoing.clone());
                        Ok::<_, core::convert::Infallible>(())
                    })
                    .map_err(|e| session_error(seat, e))?;
                queued += 1;
            }
        }
        let mut actions = Vec::new();
        for (slot, action) in commands.actions() {
            actions.push((slot, *action));
        }
        for (slot, action) in actions {
            let seat = self.position(slot)?;
            match self.game.match_action(slot, action) {
                Ok(streams) => {
                    for (seat_idx, (session, stream)) in
                        self.sessions.iter_mut().zip(streams).enumerate()
                    {
                        for message in stream {
                            session
                                .ingest(message, &mut ())
                                .map_err(|error| session_error(seat_idx, error))?;
                        }
                    }
                }
                Err(error) => {
                    self.push_fault(seat, format!("match action {action:?} refused: {error}"));
                }
            }
        }
        self.harvest_refusals();
        Ok(queued)
    }

    /// Directly issues a single order for `slot` on the next tick and returns its sequence number.
    pub fn issue(&mut self, slot: SlotId, order: IssuedOrder) -> Result<u32, GymError> {
        self.ready()?;
        let seat = self.position(slot)?;
        if self.orders[seat].len() >= MAX_ORDERS_PER_TICK {
            return Err(GymError::OrderBatch {
                seat,
                len: self.orders[seat].len() + 1,
            });
        }
        let (sessions, orders) = (&mut self.sessions, &mut self.orders);
        let mut seat_ref = sessions[seat]
            .seated()
            .map_err(|e| session_error(seat, e))?;
        let seen = seat_ref.latest();
        let seq = seat_ref
            .issue_unchecked(order, seen, |outgoing| {
                orders[seat].push(outgoing.clone());
                Ok::<_, core::convert::Infallible>(())
            })
            .map_err(|e| session_error(seat, e))?;
        Ok(seq)
    }

    /// Submits a match-level action (e.g. `MatchAction::DebugPause`, `Pause`, `Unpause`) for
    /// `slot` and folds the resulting pause snapshot into every seat's session.
    pub fn match_action(&mut self, slot: SlotId, action: MatchAction) -> Result<(), GymError> {
        if self.poisoned {
            return Err(GymError::Poisoned);
        }
        if self.stopped {
            return Err(GymError::MatchStopped);
        }
        if self.game.is_over() {
            return Err(GymError::MatchOver);
        }
        let _ = self.position(slot)?;
        let streams = self.game.match_action(slot, action)?;
        for (seat, (session, stream)) in self.sessions.iter_mut().zip(streams).enumerate() {
            for message in stream {
                session
                    .ingest(message, &mut ())
                    .map_err(|error| session_error(seat, error))?;
            }
        }
        Ok(())
    }

    /// Resumes a match paused by `MatchAction::DebugPause`.
    ///
    /// Has no effect if the match was permanently stopped (for example when [`Match::play_bots`]
    /// returned an [`End::Stopped`] report).
    pub fn resume_debug_pause(&mut self) {
        if self.stopped {
            return;
        }
        self.game.resume_debug_pause();
    }

    /// Advances the match up to `ticks` ticks (`1..=MAX_ADVANCE_TICKS`), applying staged orders
    /// and lines on the first tick and folding every seat's shared stream.
    pub fn advance(&mut self, ticks: u32) -> Result<Progress, GymError> {
        self.advance_observed(ticks, |_, _| {})
    }

    pub(crate) fn advance_observed(
        &mut self,
        ticks: u32,
        mut on_step: impl FnMut(&dotaoss_world::local::LocalSharedStep, &[Vec<LocalMessage>]),
    ) -> Result<Progress, GymError> {
        if self.game.is_paused() {
            self.ready()?;
            self.refuse_paused_orders();
            self.harvest_refusals();
            return Ok(Progress {
                ticks: 0,
                end: None,
                paused: true,
            });
        }
        self.ready()?;
        let seats = self.seat_count();
        let batches: [&[OutgoingOrder]; MAX_SEATS] =
            std::array::from_fn(|i| self.orders.get(i).map_or(&[][..], Vec::as_slice));
        let lines: [&[Line]; MAX_SEATS] =
            std::array::from_fn(|i| self.lines.get(i).map_or(&[][..], Vec::as_slice));
        let mut digest = self.digest;
        let buffer_replay = self.game.buffer_replay();
        let mut pre_sink_buffer: Vec<ReplayRecord> = Vec::new();
        let replay_sink = &mut self.replay_sink;
        let replay_closed = &mut self.replay_closed;
        let result = self.game.advance_ticks(
            &batches[..seats],
            &lines[..seats],
            ticks,
            |step, records, end, local, _info| {
                digest.record_orders(local.tick(), &step.orders);
                on_step(&step, &step.streams);
                fold_tick(&mut self.sessions, step.streams, local)?;
                if let Some(sink) = replay_sink.as_mut() {
                    for record in &records {
                        if let Err(err) = sink.push(record) {
                            let _ = replay_sink.take();
                            *replay_closed = true;
                            return Err(GymError::Meta(err));
                        }
                    }
                    if let Some(end_kind) = end {
                        if matches!(end_kind, End::Cut | End::Stopped) {
                            let reason = if end_kind == End::Cut {
                                AbortReason::TimeLimit
                            } else {
                                AbortReason::Stopped
                            };
                            if let Err(err) =
                                sink.push(&ReplayRecord::Msg(ServerMsg::MatchAborted {
                                    reason,
                                    stats: Some(local.stats()),
                                }))
                            {
                                let _ = replay_sink.take();
                                *replay_closed = true;
                                return Err(GymError::Meta(err));
                            }
                        }
                        let mut owned = replay_sink.take().expect("sink present");
                        *replay_closed = true;
                        owned.finish().map_err(GymError::Meta)?;
                    }
                } else if buffer_replay {
                    pre_sink_buffer.extend(records);
                }
                Ok(())
            },
        );
        self.digest = digest;
        if self.replay_closed {
            self.game.set_buffer_replay(false);
        } else if !pre_sink_buffer.is_empty() {
            self.game.push_buffered_records(pre_sink_buffer);
        }
        self.orders.iter_mut().for_each(Vec::clear);
        self.lines.iter_mut().for_each(Vec::clear);
        self.harvest_refusals();
        result
    }

    /// Asks all `bots`, submits their commands, and advances one tick.
    ///
    /// Validates every bot's seat assignment before calling any policy; if any bot returns an
    /// error, no commands from that tick are submitted, earlier bots receive [`Bot::unsent`], and
    /// the match is marked poisoned.
    pub fn step_bots(&mut self, bots: &mut [&mut dyn Bot]) -> Result<Progress, GymError> {
        self.ready()?;
        self.validate_bot_set(bots)?;
        if self.game.is_paused() {
            self.refuse_paused_orders();
            self.harvest_refusals();
            return Ok(Progress {
                ticks: 0,
                end: None,
                paused: true,
            });
        }
        self.poisoned = true;
        let mut staged = Vec::with_capacity(bots.len());
        let tick = self.game.tick();
        for (idx, bot) in bots.iter_mut().enumerate() {
            let controller_idx = self.controller_for(bot.seats())?;
            match self.controllers[controller_idx].ask(*bot, &self.sessions, tick) {
                Ok(commands) => staged.push(commands),
                Err(err) => {
                    for earlier in bots.iter_mut().take(idx) {
                        earlier.unsent();
                    }
                    return Err(err);
                }
            }
        }
        // Check that no staged bot seat already has manual orders queued.
        for commands in &staged {
            for &slot in commands.seats() {
                let seat = self.position(slot)?;
                if !self.orders[seat].is_empty() || !self.lines[seat].is_empty() {
                    for bot in bots.iter_mut() {
                        bot.unsent();
                    }
                    return Err(GymError::Config("cannot issue for a bot-controlled seat"));
                }
            }
        }
        for commands in &staged {
            self.give_inner(commands, true)?;
        }
        self.poisoned = false;
        if self.game.is_paused() {
            for (bot, commands) in bots.iter_mut().zip(&staged) {
                if !commands.is_empty() {
                    bot.unsent();
                }
            }
        }
        self.advance(1)
    }

    /// Plays this match to completion (`Won`, `Draw`, `Cut`, or `Stopped`) using `bots`, which may
    /// split the seats in any valid single-team partition (two teams, ten single seats, or a mix).
    ///
    /// If a bot triggers `MatchAction::DebugPause`, the match is permanently stopped before
    /// returning an [`End::Stopped`] [`Report`], so it cannot be resumed after statistics are
    /// disclosed.
    pub fn play_bots(&mut self, bots: &mut [&mut dyn Bot]) -> Result<Report, GymError> {
        self.validate_bot_set(bots)?;
        let covered: usize = bots.iter().map(|bot| bot.seats().len()).sum();
        if covered != self.seat_count() {
            return Err(GymError::Config("every match seat needs a bot"));
        }
        for _ in 0..=crate::MAX_TICK_LIMIT {
            match self.ready() {
                Ok(()) => {}
                Err(GymError::TickLimit { .. } | GymError::MatchOver | GymError::MatchStopped) => {
                    if self.replay_sink.is_some() {
                        self.close_replay_sink()?;
                    }
                    return Ok(self.report().expect("terminal match has a report"));
                }
                Err(error) => return Err(error),
            }
            let progress = self.step_bots(bots)?;
            if progress.paused {
                self.stopped = true;
                self.close_replay_sink()?;
                return Ok(self.report().expect("stopped match has a report"));
            }
            if progress.done() {
                return Ok(self.report().expect("finished match has a report"));
            }
        }
        Err(GymError::TickLimit {
            tick: self.tick(),
            limit: crate::MAX_TICK_LIMIT,
        })
    }

    /// Returns the final [`Report`] once the match has ended (`MatchOver`, reached its configured
    /// `tick_limit`, or been permanently stopped by [`Match::play_bots`]).
    ///
    /// Returns `None` while the match is still running, including while paused via
    /// `MatchAction::DebugPause` or `MatchAction::Pause`, so a `Match<Player>` caller cannot read
    /// hidden scoreboard statistics and keep playing. To end a match early and collect its
    /// [`Report`], consume it with [`Match::stop`].
    ///
    /// Once a match reaches `tick_limit`, it cannot advance further (`End::Cut`) and
    /// `Report::stats` carries the final scoreboard statistics at the cutoff tick.
    #[must_use]
    pub fn report(&self) -> Option<Report> {
        let (end, stats) = match self.game.result() {
            Some((Team::Neutral, stats)) => (End::Draw, stats.clone()),
            Some((team, stats)) => (End::Won(team), stats.clone()),
            None if self.game.is_limited() => (End::Cut, self.game.stats()),
            None if self.stopped => (End::Stopped, self.game.stats()),
            None => return None,
        };
        Some(self.build_report(end, stats, None))
    }

    /// Consumes the match and returns its final [`Report`].
    ///
    /// Reports [`End::Won`] / [`End::Draw`] if the match already ended natively, [`End::Cut`] if
    /// it reached its configured `tick_limit`, or [`End::Stopped`] if stopped early before the
    /// limit. Consuming `self` ensures a `Match<Player>` caller cannot inspect hidden scoreboard
    /// statistics and continue playing.
    ///
    /// Finalizes any attached [`ReplaySink`] (emitting `MatchAborted` when the match did not end
    /// natively and calling [`ReplaySink::finish`]), recording any sink error in
    /// [`Report::faults`].
    ///
    /// For a `Match<Privileged>` with `spec.record_meta = true` whose metadata has not already
    /// been taken via [`Match::finish_meta`], populates [`Report::meta`].
    #[must_use]
    pub fn stop(mut self) -> Report {
        if let Err(error) = self.close_replay_sink() {
            self.push_fault(0, format!("replay sink failed on stop: {error}"));
        }
        let meta = match A::take_meta(&mut self.game) {
            Ok(meta) => meta,
            Err(error) => {
                self.push_fault(0, format!("match metadata failed on stop: {error}"));
                None
            }
        };
        let (end, stats) = match self.game.result() {
            Some((Team::Neutral, stats)) => (End::Draw, stats.clone()),
            Some((team, stats)) => (End::Won(team), stats.clone()),
            None if self.game.is_limited() => (End::Cut, self.game.stats()),
            None => (End::Stopped, self.game.stats()),
        };
        self.build_report(end, stats, meta)
    }

    fn push_fault(&mut self, seat: usize, message: String) {
        if self.faults.len() < MAX_FAULTS {
            self.faults.push(Fault {
                tick: self.tick(),
                seat,
                message,
            });
        }
    }

    fn close_replay_sink(&mut self) -> Result<(), GymError> {
        self.game.set_buffer_replay(false);
        let _ = self.game.drain_buffered_records();
        if self.replay_closed {
            return Ok(());
        }
        self.replay_closed = true;
        let Some(mut sink) = self.replay_sink.take() else {
            return Ok(());
        };
        let abort_reason = if self.game.is_over() {
            None
        } else if self.game.is_limited() {
            Some(AbortReason::TimeLimit)
        } else {
            Some(AbortReason::Stopped)
        };
        if let Some(reason) = abort_reason {
            sink.push(&ReplayRecord::Msg(ServerMsg::MatchAborted {
                reason,
                stats: Some(self.game.stats()),
            }))
            .map_err(GymError::Meta)?;
        }
        sink.finish().map_err(GymError::Meta)
    }

    fn build_report(&self, end: End, stats: MatchStats, meta: Option<Meta>) -> Report {
        let ticks = self.tick();
        let digest = self.digest.finish(end, ticks, &stats);
        Report {
            end,
            ticks,
            stats,
            refusals: self.refusals.clone(),
            faults: self.faults.clone(),
            digest,
            meta,
        }
    }

    fn refuse_paused_orders(&mut self) {
        for (session, orders) in self.sessions.iter_mut().zip(&mut self.orders) {
            for order in orders.drain(..) {
                session.ingest_rejection(order.seq, RejectReason::NotReady);
            }
        }
        self.lines.iter_mut().for_each(Vec::clear);
    }

    fn harvest_refusals(&mut self) {
        for (seat, session) in self.sessions.iter().enumerate() {
            let total = session.order_refusals_total();
            let seen = self.seen_refusals[seat];
            if total > seen {
                let delta = (total - seen) as usize;
                let buf = session.order_refusals();
                let start = buf.len().saturating_sub(delta);
                for &refusal in &buf[start..] {
                    self.refusals.record(refusal);
                }
                self.seen_refusals[seat] = total;
            }
        }
    }

    fn controller_for(&mut self, slots: &[SlotId]) -> Result<usize, GymError> {
        if let Some(pos) = self
            .controllers
            .iter()
            .position(|controller| controller.seats.as_slice() == slots)
        {
            return Ok(pos);
        }
        let _ = Commands::for_seats(slots).map_err(|_| GymError::Config("invalid bot seat set"))?;
        let team = self.session(slots[0])?.team();
        for &slot in slots {
            if self.session(slot)?.team() != team {
                return Err(GymError::Config("a bot cannot control both teams"));
            }
            if self
                .controllers
                .iter()
                .any(|controller| controller.seats.contains(&slot))
            {
                return Err(GymError::Config("bot seats overlap"));
            }
        }
        self.controllers
            .push(Controller::for_seats(slots, self.seed));
        Ok(self.controllers.len() - 1)
    }

    fn validate_bot_set(&mut self, bots: &[&mut dyn Bot]) -> Result<(), GymError> {
        if bots.is_empty() || bots.len() > self.seat_count() {
            return Err(GymError::Config(
                "expected between one controller and the number of seats",
            ));
        }
        let mut used = [false; MAX_SEATS];
        for bot in bots {
            let slots = bot.seats();
            let _ =
                Commands::for_seats(slots).map_err(|_| GymError::Config("invalid bot seat set"))?;
            let team = self.session(slots[0])?.team();
            for &slot in slots {
                if self.session(slot)?.team() != team {
                    return Err(GymError::Config("a bot cannot control both teams"));
                }
                if std::mem::replace(&mut used[usize::from(slot.index())], true) {
                    return Err(GymError::Config("bot seats overlap"));
                }
            }
        }
        for bot in bots {
            let _ = self.controller_for(bot.seats())?;
        }
        Ok(())
    }
}

impl Match<Privileged> {
    /// Omniscient read-only view for critics, rewards, and harness measurements.
    #[must_use]
    pub fn critic(&self) -> CriticView<'_> {
        self.game.critic()
    }

    /// Captures an immutable [`Checkpoint`] that can restart a [`Match<Player>`] or
    /// [`Match<Privileged>`] at this exact tick via [`Start::From`].
    #[must_use]
    pub fn checkpoint(&self) -> Checkpoint {
        Checkpoint {
            game: self.game.clone(),
            sessions: self.sessions.clone(),
            orders: self.orders.clone(),
            lines: self.lines.clone(),
            seed: self.seed,
            controllers: self.controllers.clone(),
            seen_refusals: self.seen_refusals.clone(),
            refusals: self.refusals.clone(),
            faults: self.faults.clone(),
            digest: self.digest,
            stopped: self.stopped,
            poisoned: self.poisoned,
        }
    }

    /// Finishes and returns the match metadata recorded when `spec.record_meta` was enabled.
    pub fn finish_meta(&mut self) -> Result<Option<Meta>, GymError> {
        self.game.finish()
    }

    /// Attaches a [`ReplaySink`] to stream authoritative [`ReplayRecord`] frames from the
    /// underlying match tape (`MatchStart`, opening tick, every stepped tick, and `MatchOver` or
    /// `MatchAborted`).
    ///
    /// Requires [`MatchSpec::record_replay`] to be enabled when the match was created, and may
    /// only be attached once. Forked ([`Start::From`]) matches cannot be recorded because their
    /// pre-checkpoint history is not retained on the fork; calling `record` on a forked match
    /// returns [`GymError::Config`].
    pub fn record(&mut self, mut sink: impl ReplaySink + 'static) -> Result<(), GymError> {
        if self.game.is_forked() {
            return Err(GymError::Config(
                "forked (Start::From) matches cannot be recorded",
            ));
        }
        if !self.game.replay_enabled() {
            return Err(GymError::Config(
                "Match::record requires MatchSpec::record_replay = true",
            ));
        }
        if self.replay_sink.is_some() || self.replay_closed {
            return Err(GymError::Config(
                "replay recording is already attached or finished",
            ));
        }
        let start_msg = ReplayRecord::Msg(ServerMsg::MatchStart {
            info: Box::new(self.game.info().clone()),
        });
        sink.push(&start_msg).map_err(GymError::Meta)?;
        self.game.set_buffer_replay(false);
        for record in self.game.drain_buffered_records() {
            if let Err(err) = sink.push(&record) {
                self.replay_closed = true;
                return Err(GymError::Meta(err));
            }
        }
        self.replay_sink = Some(Box::new(sink));
        Ok(())
    }

    /// Finalizes and drops an attached [`ReplaySink`], emitting `MatchAborted` if the match has
    /// not ended natively (`AbortReason::TimeLimit` only when `tick >= tick_limit`, otherwise
    /// `AbortReason::Stopped`). Subsequent ticks never push to or buffer for the closed sink.
    pub fn finish_recording(&mut self) -> Result<(), GymError> {
        self.close_replay_sink()
    }

    /// Steps up to `ticks` ticks while reporting each tick's released orders, authoritative
    /// events, and per-seat rejection counts to `observe`.
    pub fn advance_with_facts(
        &mut self,
        ticks: u32,
        mut observe: impl FnMut(&[SlotOrder], &[Event], &[usize]),
    ) -> Result<Progress, GymError> {
        self.advance_observed(ticks, |step, streams| {
            let mut rejected = [0usize; MAX_SEATS];
            for (seat, stream) in streams.iter().enumerate() {
                rejected[seat] = stream
                    .iter()
                    .filter(|msg| matches!(msg.as_wire(), Some(ServerMsg::OrderRejected { .. })))
                    .count();
            }
            observe(&step.orders, &step.events, &rejected[..streams.len()]);
        })
    }

    /// Applies an atomically validated batch of privileged per-seat setup cheats and restates all
    /// seat sessions.
    pub fn apply_setup_cheats(&mut self, cheats: &[(SlotId, Cheat)]) -> Result<(), GymError> {
        let records = self.game.apply_setup_cheats_with_records(cheats)?;
        let mut sink_err = None;
        if let Some(sink) = self.replay_sink.as_mut() {
            for record in &records {
                if let Err(err) = sink.push(record) {
                    self.replay_sink = None;
                    self.replay_closed = true;
                    self.game.set_buffer_replay(false);
                    sink_err = Some(GymError::Meta(err));
                    break;
                }
            }
        } else if self.game.buffer_replay() {
            self.game.push_buffered_records(records);
        }
        let restated = self.game.restate();
        for (seat, (session, stream)) in self.sessions.iter_mut().zip(restated).enumerate() {
            for message in stream {
                session
                    .ingest(message, &mut ())
                    .map_err(|error| session_error(seat, error))?;
            }
        }
        if let Some(err) = sink_err {
            return Err(err);
        }
        Ok(())
    }

    /// Applies a single privileged cheat to `seat` without advancing the tick or enabling cheats.
    pub fn apply_privileged_cheat(&mut self, seat: usize, cheat: Cheat) -> bool {
        self.game.apply_privileged_cheat(seat, cheat)
    }

    /// Grants `amount` of earned gold to `seat` without advancing the tick or enabling cheats.
    pub fn grant_earned_gold(&mut self, seat: usize, amount: CheatGold) -> bool {
        self.game.grant_earned_gold(seat, amount)
    }

    /// Restates the current world tick into every seat's session.
    pub fn restate(&mut self) -> Result<(), GymError> {
        let restated = self.game.restate();
        for (seat, (session, stream)) in self.sessions.iter_mut().zip(restated).enumerate() {
            for message in stream {
                session
                    .ingest(message, &mut ())
                    .map_err(|error| session_error(seat, error))?;
            }
        }
        Ok(())
    }
}

fn validate_checkpoint_spec(spec: &MatchSpec, checkpoint: &Checkpoint) -> Result<(), GymError> {
    let info = checkpoint.game.info();
    if spec.seed != checkpoint.seed {
        return Err(GymError::Config(
            "Start::From spec seed does not match checkpoint",
        ));
    }
    if spec.map != info.map {
        return Err(GymError::Config(
            "Start::From spec map does not match checkpoint",
        ));
    }
    if spec.tick_limit != checkpoint.game.tick_limit() {
        return Err(GymError::Config(
            "Start::From spec tick_limit does not match checkpoint",
        ));
    }
    let mut expected_picks = spec.picks.clone();
    expected_picks.sort_unstable_by_key(|pick| pick.slot.index());
    if expected_picks != info.picks {
        return Err(GymError::Config(
            "Start::From spec picks do not match checkpoint",
        ));
    }
    let mut expected_rules = spec.rules;
    if let Some(limit) = spec.death_limit_override {
        expected_rules.death_limit = limit;
    }
    if let Some(respawn) = spec.fixed_respawn_override {
        expected_rules.fixed_respawn_ticks = Some(Ticks::new(respawn));
    }
    if expected_rules != info.rules {
        return Err(GymError::Config(
            "Start::From spec rules do not match checkpoint",
        ));
    }
    if spec.catalogue.items() != info.catalogue {
        return Err(GymError::Config(
            "Start::From spec catalogue does not match checkpoint",
        ));
    }
    if spec.neutral_items != info.neutral_items {
        return Err(GymError::Config(
            "Start::From spec neutral_items does not match checkpoint",
        ));
    }
    if (spec.cheats || !spec.setup.is_empty()) != info.cheats {
        return Err(GymError::Config(
            "Start::From spec cheats do not match checkpoint",
        ));
    }
    if spec.order_delays != checkpoint.game.order_delays() {
        return Err(GymError::Config(
            "Start::From spec order_delays do not match checkpoint",
        ));
    }
    if spec.immortal_heroes != checkpoint.game.immortal_heroes() {
        return Err(GymError::Config(
            "Start::From spec immortal_heroes does not match checkpoint",
        ));
    }
    if spec.immortal_structures != checkpoint.game.immortal_structures() {
        return Err(GymError::Config(
            "Start::From spec immortal_structures does not match checkpoint",
        ));
    }
    if spec.economy_events != checkpoint.game.economy_events() {
        return Err(GymError::Config(
            "Start::From spec economy_events do not match checkpoint",
        ));
    }
    if spec.spawn_modifiers != checkpoint.game.spawn_modifiers() {
        return Err(GymError::Config(
            "Start::From spec spawn_modifiers do not match checkpoint",
        ));
    }
    if spec.record_meta && !checkpoint.game.has_recorder() {
        return Err(GymError::Config(
            "Start::From spec enables record_meta, which the checkpoint was not recording",
        ));
    }
    if spec.record_replay && !checkpoint.game.replay_requested() {
        return Err(GymError::Config(
            "Start::From spec enables record_replay, but forked matches cannot be recorded",
        ));
    }
    Ok(())
}

fn fold_tick(
    sessions: &mut [BotSession],
    mut streams: Vec<Vec<LocalMessage>>,
    local: &mut LocalMatch,
) -> Result<(), GymError> {
    let mut retired = [None, None];
    for record in sessions.iter().filter_map(|s| s.previous_arc()) {
        if let Some(side) = record.view.viewer.and_then(dotaoss_core::side_index) {
            retired[side].get_or_insert_with(|| Arc::clone(record));
        }
    }
    fold_local(sessions, &mut streams)?;
    local.recycle_streams(streams);
    local.recycle_snapshots(retired.map(|record| record.map(LocalMessage::Tick)));
    Ok(())
}

fn fold_local(
    sessions: &mut [BotSession],
    streams: &mut [Vec<LocalMessage>],
) -> Result<(), GymError> {
    fold_local_streams(sessions, streams, |msg| match msg {
        LocalMessage::Tick(record) => LocalStreamMsg::Tick(record),
        LocalMessage::Wire(wire) => LocalStreamMsg::Wire(wire),
    })
    .map_err(|(seat, error)| session_error(seat, error))?;
    for stream in streams.iter_mut() {
        stream.clear();
    }
    Ok(())
}

fn session_error(seat: usize, error: impl core::fmt::Display) -> GymError {
    GymError::Session {
        seat,
        error: error.to_string(),
    }
}

const fn team_tag(team: Team) -> u8 {
    match team {
        Team::Radiant => 0,
        Team::Dire => 1,
        Team::Neutral => 2,
        Team::Demo => 3,
    }
}

const fn bot_order_kind(order: BotOrder) -> &'static str {
    match order {
        BotOrder::Unit { order, .. } => match order {
            Order::Move { .. } => "Move",
            Order::Attack { .. } => "Attack",
            Order::Cast { .. } => "Cast",
            Order::Use { .. } => "Use",
            Order::Put { .. } => "Put",
            Order::Take { .. } => "Take",
            Order::Buy { .. } => "Buy",
            Order::Sell { .. } => "Sell",
            Order::Swap { .. } => "Swap",
            Order::Learn { .. } => "Learn",
            Order::LearnTalent { .. } => "LearnTalent",
            Order::LearnAttributeBonus => "LearnAttributeBonus",
            Order::SwitchWard { .. } => "SwitchWard",
            Order::MoveDirection { .. } => "MoveDirection",
            Order::Disassemble { .. } => "Disassemble",
            Order::SetCombineLock { .. } => "SetCombineLock",
            Order::CraftNeutral { .. } => "CraftNeutral",
            Order::ToggleAuto { .. } => "ToggleAuto",
            Order::ConsumeEdda { .. } => "ConsumeEdda",
            Order::Patrol { .. } => "Patrol",
            Order::ChooseUpgrade { .. } => "ChooseUpgrade",
        },
        BotOrder::Seat(seat_order) => match seat_order {
            SeatOrder::Glyph => "Glyph",
            SeatOrder::Buyback => "Buyback",
            SeatOrder::Scan { .. } => "Scan",
            SeatOrder::EjectFromStash { .. } => "EjectFromStash",
        },
    }
}

fn reject_reason_key(reason: RejectReason) -> u16 {
    dotaoss_proto::encode_frame_to_vec(&reason)
        .ok()
        .map_or(u16::MAX, |bytes| {
            let payload = bytes.get(dotaoss_proto::LEN_PREFIX..).unwrap_or(&bytes);
            let lo = u16::from(*payload.first().unwrap_or(&0));
            let hi = u16::from(*payload.get(1).unwrap_or(&0));
            lo | (hi << 8)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dotaoss_bot_sdk::attack;
    use dotaoss_proto::{AttackTarget, CheatGold, HeroId, ItemId, Pick};
    use std::sync::Mutex;

    fn solo_spec(seed: u64, limit: u32) -> MatchSpec {
        let picks = vec![
            Pick {
                slot: SlotId::of::<0>(),
                team: Team::Radiant,
                hero: HeroId::SHADOW_FIEND,
            },
            Pick {
                slot: SlotId::of::<1>(),
                team: Team::Dire,
                hero: HeroId::PUDGE,
            },
        ];
        MatchSpec::solo_mid(picks, seed, limit)
    }

    struct MarchBot(Vec<SlotId>);

    impl Bot for MarchBot {
        fn seats(&self) -> &[SlotId] {
            &self.0
        }

        fn think(&mut self, turn: Turn<'_>, out: &mut Commands) -> Result<(), BotError> {
            for seat in turn.seats() {
                if seat.hero().is_some() {
                    let order = attack(AttackTarget::Pos(seat.enemy_fountain()));
                    out.push(seat.slot(), order).map_err(BotError::new)?;
                }
            }
            Ok(())
        }
    }

    #[test]
    fn play_returns_deterministic_digest_and_mirrored_runs_cleanly() {
        let spec = solo_spec(42, 30);
        let sit = |roster: Roster<'_>| -> Result<Box<dyn Bot>, BotError> {
            Ok(Box::new(MarchBot(
                roster.seats.iter().map(|s| s.slot).collect(),
            )))
        };
        let first = play(&spec, [&mut |r| sit(r), &mut |r| sit(r)]).expect("first play");
        let second = play(&spec, [&mut |r| sit(r), &mut |r| sit(r)]).expect("second play");
        assert_eq!(first.end, End::Cut);
        assert_eq!(first.ticks, 30);
        assert_eq!(first.digest, second.digest);

        let mirrored = spec.mirrored();
        let swapped = play(&mirrored, [&mut |r| sit(r), &mut |r| sit(r)]).expect("mirrored play");
        assert_eq!(swapped.end, End::Cut);
        assert_eq!(swapped.ticks, 30);
    }

    #[test]
    fn start_late_and_checkpoint_and_replay_sink_work_end_to_end() {
        let mut spec = solo_spec(7, 40);
        spec.record_replay = true;
        let mut late = Match::<Privileged>::start(
            &spec,
            Start::Late(vec![SetupCheat {
                seat: 0,
                cheat: Cheat::Gold {
                    amount: CheatGold::of::<1500>(),
                },
            }]),
        )
        .expect("late start");
        assert!(!late.info().cheats, "Start::Late keeps match cheat-free");
        let mut snap = crate::PrivilegedSnapshot::default();
        late.critic().snapshot_into(&mut snap);
        assert!(snap.seats[0].gold >= 2000);

        let cp = Arc::new(late.checkpoint());
        let mut resumed = Match::<Player>::start(&spec, Start::From(cp)).expect("from checkpoint");
        assert_eq!(resumed.tick(), late.tick());
        assert!(
            resumed.report().is_none(),
            "running Player match has no report"
        );

        // Attach a ReplaySink and advance to cutoff, verifying MatchStart + ticks + MatchAborted.
        let records = Arc::new(Mutex::new(Vec::<ReplayRecord>::new()));
        let sink_buf = Arc::clone(&records);
        late.record(move |rec: &ReplayRecord| {
            sink_buf.lock().expect("lock").push(rec.clone());
            Ok(())
        })
        .expect("attach replay sink");

        // Trigger one refusal to verify Report::refusals counts and keeps the first example.
        late.issue(
            SlotId::of::<0>(),
            IssuedOrder::hero(Order::Buy {
                item: ItemId::DEMON_EDGE,
            }),
        )
        .expect("issue unaffordable buy");
        let prog = late.advance(50).expect("advance to cutoff");
        assert_eq!(prog.end, Some(End::Cut));
        let report = late.report().expect("cut match has report");
        assert_eq!(report.end, End::Cut);
        assert_eq!(report.refusals.total(), 1);
        assert_eq!(report.refusals.count("Buy", RejectReason::NotEnoughGold), 1);

        let recorded = records.lock().expect("lock");
        assert!(matches!(
            recorded.first(),
            Some(ReplayRecord::Msg(ServerMsg::MatchStart { .. }))
        ));
        assert!(matches!(
            recorded.last(),
            Some(ReplayRecord::Msg(ServerMsg::MatchAborted {
                reason: AbortReason::TimeLimit,
                stats: Some(_),
            }))
        ));

        // Player resume advances identically to tick limit.
        let resumed_prog = resumed.advance(50).expect("resumed advance");
        assert_eq!(resumed_prog.end, Some(End::Cut));
        assert_eq!(resumed.report().expect("resumed cut report").end, End::Cut);
    }

    #[test]
    fn local_view_fanout_keeps_only_the_current_and_previous_team_frames() {
        let picks = (0..10)
            .map(|slot| Pick {
                slot: SlotId::new(slot).expect("slot"),
                team: if slot < 5 { Team::Radiant } else { Team::Dire },
                hero: HeroId::PUDGE,
            })
            .collect();
        let spec = MatchSpec::solo_mid(picks, 13, 60);
        let (mut game, opening) = Game::<Player>::new_shared(&spec).expect("shared game");
        let Some(ServerMsg::MatchStart { info }) = opening[0][0].as_wire() else {
            panic!("expected opening match terms");
        };
        let statics = MatchStatic::new(info).expect("statics");
        let mut sessions: Vec<_> = info
            .picks
            .iter()
            .map(|pick| {
                BotSession::seat(statics.clone(), pick.slot, None, SessionOptions::default())
                    .expect("session")
            })
            .collect();
        let mut history = Vec::new();
        let mut buffers = Vec::new();
        let mut tick = 0;
        game.advance_ticks(
            &[&[][..]; 10],
            &[],
            8,
            |step, _records, _end, local, _info| {
                let views = [0, 5].map(|seat| {
                    let LocalMessage::Tick(record) = &step.streams[seat][0] else {
                        panic!("idle seat received a Tick record");
                    };
                    assert!(!record.view.units.is_empty());
                    (Arc::downgrade(record), record.view.units.as_ptr())
                });
                fold_tick(&mut sessions, step.streams, local)?;
                let pointers = views.each_ref().map(|(_, ptr)| *ptr);
                if tick >= 3 {
                    assert_eq!(pointers, buffers[tick - 3]);
                }
                buffers.push(pointers);
                for (view, _) in views {
                    // 5 per-seat ClientSession::current references + 1 shared TeamMemory::record.
                    assert_eq!(view.strong_count(), 6);
                    history.push((tick, view));
                }
                for side in [0..5, 5..10] {
                    let first_mem = sessions[side.start].team_memory().expect("team memory");
                    for seat in side {
                        assert!(Arc::ptr_eq(
                            first_mem,
                            sessions[seat].team_memory().expect("team memory")
                        ));
                    }
                }
                assert!(history.iter().all(|(at, view)| {
                    let expected = if *at == tick {
                        6
                    } else if *at + 1 == tick {
                        5
                    } else {
                        0
                    };
                    view.strong_count() == expected
                }));
                tick += 1;
                Ok::<_, GymError>(())
            },
        )
        .expect("advance ticks");
        drop(sessions);
        assert!(history.iter().all(|(_, view)| view.upgrade().is_none()));
    }

    #[test]
    fn recorded_match_sink_and_player_fork_keep_buffers_and_tape_empty() {
        // 1. Player fork of a recorded checkpoint drains and discards LocalMatch's tape.
        let mut spec = solo_spec(19, 10_000);
        spec.record_meta = true;
        spec.record_replay = true;
        let m = Match::<Privileged>::new(&spec).expect("recorded match");
        let cp = Arc::new(m.checkpoint());
        drop(m);

        let mut fork =
            Match::<Player>::start(&spec, Start::From(Arc::clone(&cp))).expect("player fork");
        assert_eq!(fork.game.buffered_records_len(), 0);
        assert!(fork.game.local_tape_empty());
        fork.advance(1_500).expect("1500 ticks");
        assert_eq!(fork.game.buffered_records_len(), 0);
        assert!(fork.game.local_tape_empty());

        // 1b. Privileged fork of a recorded checkpoint refuses record() and drains LocalMatch's tape.
        let mut priv_fork =
            Match::<Privileged>::start(&spec, Start::From(cp)).expect("privileged fork");
        assert!(matches!(
            priv_fork.record(|_: &ReplayRecord| Ok(())),
            Err(GymError::Config(msg)) if msg.contains("fork")
        ));
        assert_eq!(priv_fork.game.buffered_records_len(), 0);
        assert!(priv_fork.game.local_tape_empty());
        priv_fork.advance(1_500).expect("1500 ticks on priv fork");
        assert_eq!(priv_fork.game.buffered_records_len(), 0);
        assert!(priv_fork.game.local_tape_empty());

        // 2. Attached ReplaySink streams per-tick without buffering, and post-finish ticks stay empty.
        let mut long_spec = solo_spec(29, 20_000);
        long_spec.record_replay = true;
        let mut recorded = Match::<Privileged>::new(&long_spec).expect("long match");
        let count = Arc::new(Mutex::new(0usize));
        let sink_count = Arc::clone(&count);
        recorded
            .record(move |_rec: &ReplayRecord| {
                *sink_count.lock().expect("lock") += 1;
                Ok(())
            })
            .expect("attach sink");
        assert_eq!(recorded.game.buffered_records_len(), 0);
        recorded.advance(500).expect("advance 500");
        assert_eq!(recorded.game.buffered_records_len(), 0);
        assert!(recorded.game.local_tape_empty());
        recorded.finish_recording().expect("finish recording");
        let at_close = *count.lock().expect("lock");
        recorded.advance(20).expect("post-finish ticks");
        assert_eq!(*count.lock().expect("lock"), at_close);
        assert_eq!(recorded.game.buffered_records_len(), 0);
        assert!(recorded.game.local_tape_empty());
    }
}
