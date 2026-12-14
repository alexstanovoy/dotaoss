//! A lockstep match inside the caller's process.
//!
//! Every [`LocalMatch::step`] takes each seat's orders, advances the world
//! one tick and returns what each seat's connection would have been
//! sent, through the same side view and event filter the network loop uses:
//! a seat learns nothing here it would not learn from a server.

use core::fmt;
use std::sync::Arc;

use dotaoss_proto::{
    EventKind, Heard, Line, OutgoingOrder, ReplayRecord, ServerMsg, SlotId, Speaker, Team,
    WorkshopCastabilityView, WorldView,
};

use crate::chat::{SeatChat, SeatRates};
#[cfg(any(test, feature = "unstable"))]
use crate::game::Entity;
use crate::game::perspective::{side_events, write_side_view};
use crate::game::{
    Command, DelayLine, Event, Handles, MatchConfig, OrderDelay, ProjectScratch, RefusedOrder,
    World, prepare_recycled_view,
};

mod lobby;
pub use lobby::LocalLobby;

/// Invalid input or lifecycle use of a local match.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LocalError {
    /// The match description or its order delays were refused.
    Config { message: String },
    /// The orders do not hold one slice per seat.
    OrderCount { expected: usize, got: usize },
    /// The lines do not hold one slice per seat.
    LineCount { expected: usize, got: usize },
    /// One seat's line batch exceeds `dotaoss_proto::limits::MAX_ORDERS_PER_TICK`.
    LineBatch { seat: usize, len: usize },
    /// The match already sent `MatchOver`.
    MatchOver,
    /// A training match reached its simulation-tick limit.
    TickLimit { tick: u32, limit: u32 },
}

/// Upper bound on structured chat lines accepted from one seat in one tick.
pub const MAX_LINES_PER_TICK: usize = dotaoss_proto::limits::MAX_ORDERS_PER_TICK;

const RECYCLED_MESSAGES_PER_SEAT: usize = 64;

impl fmt::Display for LocalError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Config { message } => write!(formatter, "match setup was refused: {message}"),
            Self::OrderCount { expected, got } => write!(
                formatter,
                "order count must equal seat count {expected}, got {got}"
            ),
            Self::LineCount { expected, got } => write!(
                formatter,
                "line batch count must equal seat count {expected}, got {got}"
            ),
            Self::LineBatch { seat, len } => write!(
                formatter,
                "seat {seat} gave {len} lines for one tick; at most {MAX_LINES_PER_TICK} are accepted"
            ),
            Self::TickLimit { tick, limit } => {
                write!(
                    formatter,
                    "the training match reached tick {tick} (limit {limit})"
                )
            }
            Self::MatchOver => formatter.write_str("the match cannot step after MatchOver"),
        }
    }
}

impl std::error::Error for LocalError {}

/// A synchronous lockstep match, seats in slot order.
#[derive(Clone)]
pub struct LocalMatch {
    world: Box<World>,
    tick_limit: Option<u32>,
    chat: SeatRates,
    seats: Vec<SlotId>,
    /// The side each seat sees as, in seat order.
    teams: Vec<Team>,
    /// Every seat's orders on their way to the world.
    line: DelayLine,
    /// Orders refused on the tick they came due; drained every step.
    refused: Vec<RefusedOrder>,
    /// What each side calls the entities it is told of.
    handles: Handles,
    /// Snapshot storage returned by the consumer, indexed by viewer.
    snapshots: [WorldView; 2],
    projection: ProjectScratch,
    streams: Vec<Vec<LocalMessage>>,
    /// The records of every tick so far that a server's replay would hold, until
    /// [`Self::take_records`]; absent unless the match was made by
    /// [`Self::new_recorded`].
    tape: Option<Vec<ReplayRecord>>,
}

/// One step's seat streams and the world facts for a local observer.
pub struct LocalStep {
    pub streams: Vec<Vec<ServerMsg>>,
    pub events: Vec<Event>,
    /// Orders released for application, including those refused on application.
    pub orders: Vec<Command>,
}

/// A message for a local seat. Teammates receive the same immutable snapshot allocation.
#[derive(Clone)]
pub enum LocalMessage {
    /// The immutable snapshot shared by the seats of one team.
    Snapshot(Arc<WorldView>),
    /// The events this team was told for the snapshot's tick.
    Events { tick: u32, events: Vec<EventKind> },
    /// A message other than a snapshot or an event batch, as told to this seat.
    Wire(Box<ServerMsg>),
}

impl LocalMessage {
    /// Wraps a message other than a snapshot or an event batch.
    pub fn wire(message: ServerMsg) -> Self {
        debug_assert!(!matches!(
            &message,
            ServerMsg::Snapshot { .. } | ServerMsg::Events { .. }
        ));
        Self::Wire(Box::new(message))
    }

    /// Borrows the message in the [`Self::Wire`] variant, if present.
    pub fn as_wire(&self) -> Option<&ServerMsg> {
        match self {
            Self::Wire(message) => Some(message),
            _ => None,
        }
    }

    /// Converts this to a wire message, cloning a snapshot if it has another owner.
    pub fn into_wire(self) -> ServerMsg {
        match self {
            Self::Snapshot(view) => ServerMsg::Snapshot {
                view: Arc::unwrap_or_clone(view),
            },
            Self::Events { tick, events } => ServerMsg::Events { tick, events },
            Self::Wire(message) => *message,
        }
    }
}

/// A tick's slot-ordered local streams and authoritative facts.
pub struct LocalSharedStep {
    /// Each seat's filtered stream in slot order, including any private messages.
    pub streams: Vec<Vec<LocalMessage>>,
    /// All authoritative world events for the tick.
    pub events: Vec<Event>,
    /// Orders released for application, including those refused on application.
    pub orders: Vec<Command>,
}

impl LocalSharedStep {
    /// Converts the seat streams to wire messages and carries the world facts through.
    pub fn into_wire(self) -> LocalStep {
        LocalStep {
            streams: wire_streams(self.streams),
            events: self.events,
            orders: self.orders,
        }
    }
}

/// Converts local seat streams to wire messages in the same order.
pub fn wire_streams(streams: Vec<Vec<LocalMessage>>) -> Vec<Vec<ServerMsg>> {
    streams
        .into_iter()
        .map(|stream| stream.into_iter().map(LocalMessage::into_wire).collect())
        .collect()
}

impl LocalMatch {
    /// Creates a match and advances it to its first visible tick (tick one),
    /// returning each seat's opening stream: `MatchStart`, `Snapshot`,
    /// `Events`.
    pub fn new(
        cfg: &MatchConfig,
        delays: &[OrderDelay],
    ) -> Result<(Self, Vec<Vec<ServerMsg>>), LocalError> {
        Self::start(cfg, None, delays, false).map(|(local, opening)| (local, wire_streams(opening)))
    }

    /// Like [`Self::new`], and keeps what a server's replay of the match would
    /// hold after its `MatchStart` (which is in the opening stream): the
    /// orders applied, the whole map's snapshot and the events of every tick,
    /// and `MatchOver`. [`Self::take_records`] hands them out.
    pub fn new_recorded(
        cfg: &MatchConfig,
        delays: &[OrderDelay],
    ) -> Result<(Self, Vec<Vec<ServerMsg>>), LocalError> {
        Self::start(cfg, None, delays, true).map(|(local, opening)| (local, wire_streams(opening)))
    }

    /// Creates a local lockstep match in Dota 7.42 Ability Draft mode with explicit per-seat
    /// [`dotaoss_proto::DraftedKit`]s and advances it to tick one.
    pub fn new_ability_draft(
        cfg: &MatchConfig,
        kits: &[dotaoss_proto::DraftedKit],
        delays: &[OrderDelay],
    ) -> Result<(Self, Vec<Vec<ServerMsg>>), LocalError> {
        Self::start(cfg, Some(kits), delays, false)
            .map(|(local, opening)| (local, wire_streams(opening)))
    }

    /// Like [`Self::new_ability_draft`], and records replay records for [`Self::take_records`].
    pub fn new_ability_draft_recorded(
        cfg: &MatchConfig,
        kits: &[dotaoss_proto::DraftedKit],
        delays: &[OrderDelay],
    ) -> Result<(Self, Vec<Vec<ServerMsg>>), LocalError> {
        Self::start(cfg, Some(kits), delays, true)
            .map(|(local, opening)| (local, wire_streams(opening)))
    }

    /// Opens an in-process match and shares the first snapshot among each team's seats.
    pub fn new_shared(
        cfg: &MatchConfig,
        delays: &[OrderDelay],
        recorded: bool,
    ) -> Result<(Self, Vec<Vec<LocalMessage>>), LocalError> {
        Self::start(cfg, None, delays, recorded)
    }

    fn start(
        cfg: &MatchConfig,
        kits: Option<&[dotaoss_proto::DraftedKit]>,
        delays: &[OrderDelay],
        recorded: bool,
    ) -> Result<(Self, Vec<Vec<LocalMessage>>), LocalError> {
        let refused = |error: &dyn fmt::Display| LocalError::Config {
            message: error.to_string(),
        };
        cfg.validate().map_err(|e| refused(&e))?;
        let line = DelayLine::new(cfg, delays).map_err(|e| refused(&e))?;
        let mut world = match kits {
            Some(kits) => Box::new(World::new_ability_draft(cfg, kits).map_err(|e| refused(&e))?),
            None => Box::new(World::for_match(cfg, cfg.rng())),
        };
        let handles = Handles::new(cfg, &world);
        let before = world.tick;
        let events = world.advance_trusted(&[]);
        let mut local = Self {
            world,
            tick_limit: None,
            chat: SeatRates::default(),
            seats: cfg.picks.iter().map(|pick| pick.slot).collect(),
            teams: cfg.picks.iter().map(|pick| pick.team).collect(),
            line,
            refused: Vec::with_capacity(cfg.picks.len()),
            handles,
            snapshots: Default::default(),
            projection: ProjectScratch::default(),
            streams: Vec::new(),
            tape: recorded.then(Vec::new),
        };
        let start = ServerMsg::MatchStart { info: cfg.info() };
        let mut streams = local
            .seats
            .iter()
            .map(|_| vec![LocalMessage::wire(start.clone())])
            .collect::<Vec<_>>();
        let workshop = local.publish(&mut streams, &events);
        local.record_tick(before, &[], &events, workshop);
        Ok((local, streams))
    }

    /// Sets a training cutoff in simulation ticks. Ordinary local matches start uncapped.
    #[must_use]
    pub fn with_tick_limit(mut self, tick_limit: Option<u32>) -> Self {
        self.tick_limit = tick_limit;
        self
    }

    /// The optional training cutoff in simulation ticks.
    pub const fn tick_limit(&self) -> Option<u32> {
        self.tick_limit
    }

    /// Whether training reached its cutoff without a native outcome.
    pub fn is_limited(&self) -> bool {
        self.world.victor().is_none() && self.tick_limit.is_some_and(|limit| self.tick() >= limit)
    }

    /// Gives each seat's orders, in the order given, to the lines, advances
    /// one tick and returns each seat's messages for it: rejections of
    /// orders given now, then of orders that came due or came up in a queue
    /// and no longer held, the snapshot, the events, and `MatchOver` when the
    /// match ended (a neutral winner is a draw).
    pub fn step(&mut self, orders: &[&[OutgoingOrder]]) -> Result<Vec<Vec<ServerMsg>>, LocalError> {
        self.step_with_facts(orders).map(|step| step.streams)
    }

    /// Steps the match and reports the world facts alongside the seat streams.
    pub fn step_with_facts(
        &mut self,
        orders: &[&[OutgoingOrder]],
    ) -> Result<LocalStep, LocalError> {
        self.step_with_lines(orders, &[])
    }

    /// Like [`Self::step_with_facts`], with team pings and calls in slot order.
    /// Supply one batch per seat, or an empty outer slice to send no lines.
    /// Lines are stamped with the tick the seats saw before this step.
    pub fn step_with_lines(
        &mut self,
        orders: &[&[OutgoingOrder]],
        lines: &[&[Line]],
    ) -> Result<LocalStep, LocalError> {
        self.step_shared(orders, lines)
            .map(LocalSharedStep::into_wire)
    }

    /// Steps in process with one shared snapshot allocation per team.
    pub fn step_shared(
        &mut self,
        orders: &[&[OutgoingOrder]],
        lines: &[&[Line]],
    ) -> Result<LocalSharedStep, LocalError> {
        if self.world.victor().is_some() {
            return Err(LocalError::MatchOver);
        }
        if orders.len() != self.seats.len() {
            return Err(LocalError::OrderCount {
                expected: self.seats.len(),
                got: orders.len(),
            });
        }
        if let Some(limit) = self.tick_limit
            && self.tick() >= limit
        {
            return Err(LocalError::TickLimit {
                tick: self.tick(),
                limit,
            });
        }
        if !lines.is_empty() && lines.len() != self.seats.len() {
            return Err(LocalError::LineCount {
                expected: self.seats.len(),
                got: lines.len(),
            });
        }
        if let Some((seat, batch)) = lines
            .iter()
            .enumerate()
            .find(|(_, batch)| batch.len() > MAX_LINES_PER_TICK)
        {
            return Err(LocalError::LineBatch {
                seat,
                len: batch.len(),
            });
        }
        let mut streams = std::mem::take(&mut self.streams);
        if streams.is_empty() {
            streams = orders.iter().map(|_| Vec::with_capacity(4)).collect();
        }
        self.publish_lines(&mut streams, lines);
        if self.world.pause.is_some() {
            for (stream, batch) in streams.iter_mut().zip(orders) {
                stream.extend(batch.iter().map(|order| {
                    LocalMessage::wire(ServerMsg::OrderRejected {
                        seq: order.seq,
                        reason: dotaoss_proto::RejectReason::NotReady,
                    })
                }));
            }
            return Ok(LocalSharedStep {
                streams,
                events: Vec::new(),
                orders: Vec::new(),
            });
        }
        self.give_orders(&mut streams, orders);
        let before = self.world.tick;
        let (commands, events) = self.line.advance(&mut self.world, &mut self.refused);
        if let Some(slot) = self.world.debug_pause_request.take() {
            self.world.pause = Some(dotaoss_proto::PauseView {
                paused_by: Some(slot),
                resume_countdown_ticks: 0,
                unpause_locked_ticks: 0,
            });
        }
        for refusal in self.refused.drain(..) {
            let seat = self
                .seats
                .iter()
                .position(|&slot| slot == refusal.slot)
                .expect("the line holds only seats of the match");
            streams[seat].push(LocalMessage::wire(ServerMsg::OrderRejected {
                seq: refusal.seq,
                reason: refusal.reason,
            }));
        }
        let workshop = if self.world.tick != before {
            self.publish(&mut streams, &events)
        } else {
            self.publish_over(&mut streams);
            Vec::new()
        };
        self.record_tick(before, &commands, &events, workshop);
        Ok(LocalSharedStep {
            streams,
            events,
            orders: commands,
        })
    }

    /// Resumes an in-process simulation paused by a Workshop bot. Its next step advances again.
    pub fn resume_debug_pause(&mut self) {
        self.world.pause = None;
    }

    /// Consumes finished seat streams and makes unshared snapshot storage available
    /// for the next publication. Only bounded Radiant and Dire snapshots are
    /// retained. Any snapshot still held by a consumer stays valid.
    pub fn recycle_snapshots(
        &mut self,
        streams: impl IntoIterator<Item = impl IntoIterator<Item = LocalMessage>>,
    ) {
        for message in streams.into_iter().flatten() {
            if let LocalMessage::Snapshot(shared) = message
                && let Some(mut view) = Arc::into_inner(shared)
                && let Some(side) = view.viewer.and_then(dotaoss_core::side_index)
                && prepare_recycled_view(&mut view)
            {
                self.snapshots[side] = view;
            }
        }
    }

    /// Returns finished seat buffers and any unshared snapshots to the match.
    pub fn recycle_streams(&mut self, mut streams: Vec<Vec<LocalMessage>>) {
        self.recycle_snapshots(streams.iter_mut().map(|stream| stream.drain(..)));
        if streams.len() == self.seats.len()
            && streams.capacity() <= dotaoss_proto::game_limits::MAX_SEATS
            && streams
                .iter()
                .all(|stream| stream.capacity() <= RECYCLED_MESSAGES_PER_SEAT)
        {
            self.streams = streams;
        }
    }

    fn give_orders(&mut self, streams: &mut [Vec<LocalMessage>], orders: &[&[OutgoingOrder]]) {
        let seats = streams.iter_mut().zip(self.seats.iter().zip(&self.teams));
        for ((stream, (&slot, &team)), given) in seats.zip(orders) {
            for order in given.iter() {
                let (unit, order_given) = self.handles.heard(team, order.unit, order.order);
                let cmd = Command {
                    slot,
                    unit,
                    order: order_given,
                    queue: order.queue,
                    seq: order.seq,
                };
                if let Err(reason) = self.line.give(&self.world, cmd, Some(order.seen)) {
                    stream.push(LocalMessage::wire(ServerMsg::OrderRejected {
                        seq: order.seq,
                        reason,
                    }));
                }
            }
        }
    }

    fn publish_lines(&mut self, streams: &mut [Vec<LocalMessage>], lines: &[&[Line]]) {
        let tick = Some(self.world.tick);
        for (seat, batch) in lines.iter().enumerate() {
            let (slot, team) = (self.seats[seat], self.teams[seat]);
            for line in *batch {
                match self.chat.tactical(
                    SeatChat::Pings,
                    slot,
                    team,
                    &self.world,
                    &self.handles,
                    line,
                ) {
                    Ok((line, recorded)) => {
                        let from = Speaker::Seat(slot);
                        let message = ServerMsg::Heard(Heard {
                            tick,
                            from: from.clone(),
                            line,
                        });
                        for (stream, &side) in streams.iter_mut().zip(&self.teams) {
                            if side == team {
                                stream.push(LocalMessage::wire(message.clone()));
                            }
                        }
                        if let Some(tape) = &mut self.tape {
                            tape.push(ReplayRecord::Heard(Heard {
                                tick,
                                from,
                                line: recorded,
                            }));
                        }
                    }
                    Err(reason) => {
                        streams[seat].push(LocalMessage::wire(ServerMsg::SayRefused { reason }))
                    }
                }
            }
        }
    }

    /// The replay records kept since the last call, in the order a server
    /// writes them; empty unless the match was made by [`Self::new_recorded`].
    pub fn take_records(&mut self) -> Vec<ReplayRecord> {
        self.tape.as_mut().map(std::mem::take).unwrap_or_default()
    }

    /// The number of seats.
    pub fn seat_count(&self) -> usize {
        self.seats.len()
    }

    /// Enables or disables idle/hold auto-attack suppression for `seat`'s hero without
    /// applying `ModifierKind::Disarmed`. Explicit attack orders, taunts, and duels still attack.
    pub fn set_seat_no_auto_attack(&mut self, seat: usize, disabled: bool) {
        if let Some(slot) = self.seats.get(seat).copied()
            && let Some(held) = self.world.seats.iter_mut().find(|s| s.slot == slot)
        {
            held.no_auto_attack = disabled;
        }
    }

    /// The tick the world stands on.
    pub fn tick(&self) -> u32 {
        self.world.tick
    }

    /// Deterministic hash of the authoritative world state.
    pub fn hash(&self) -> u64 {
        self.world.hash()
    }

    /// Live scoreboard statistics across every seat.
    pub fn stats(&self) -> dotaoss_proto::MatchStats {
        self.world.match_stats()
    }

    /// Omniscient snapshot of the whole map.
    pub fn full_view(&self) -> WorldView {
        self.world.view_full()
    }

    /// Winner of the match once finished (`Team::Neutral` is a draw).
    pub fn victor(&self) -> Option<Team> {
        self.world.victor()
    }

    /// Simulation tick of the match horn (pregame end).
    pub fn horn_tick(&self) -> u32 {
        self.world.schedule().horn
    }

    /// Authoritative wire [`dotaoss_proto::EntityId`] of the hero `seat` plays, while it stands.
    pub fn hero_wire_id(&self, seat: usize) -> Option<dotaoss_proto::EntityId> {
        self.seat_hero(seat).map(crate::game::wire_id)
    }

    /// Side-projected handle `seat` knows authoritative `world_id` by, once told of it.
    pub fn handle_of_wire(
        &self,
        seat: usize,
        world_id: dotaoss_proto::EntityId,
    ) -> Option<dotaoss_proto::EntityId> {
        let team = *self.teams.get(seat)?;
        self.handles.name_of(team, world_id)
    }

    /// Authoritative wire [`dotaoss_proto::EntityId`] named by `seat`'s projected `handle`,
    /// while that entity still stands.
    pub fn wire_named(
        &self,
        seat: usize,
        handle: dotaoss_proto::EntityId,
    ) -> Option<dotaoss_proto::EntityId> {
        let team = *self.teams.get(seat)?;
        let order = dotaoss_proto::Order::Move {
            target: dotaoss_proto::Target::None,
        };
        let (named, _) = self.handles.heard(team, Some(handle), order);
        self.world.of_wire(named?).map(crate::game::wire_id)
    }

    fn seat_hero(&self, seat: usize) -> Option<crate::game::Entity> {
        let slot = *self.seats.get(seat)?;
        self.world
            .seats
            .iter()
            .find(|held| held.slot == slot)
            .and_then(|held| held.unit)
    }

    #[cfg(any(test, feature = "unstable"))]
    fn seat_handle_of(&self, seat: usize, entity: Entity) -> Option<dotaoss_proto::EntityId> {
        let team = *self.teams.get(seat)?;
        self.handles.name_of(team, crate::game::wire_id(entity))
    }

    #[cfg(any(test, feature = "unstable"))]
    fn seat_entity_named(&self, seat: usize, handle: dotaoss_proto::EntityId) -> Option<Entity> {
        let team = *self.teams.get(seat)?;
        let order = dotaoss_proto::Order::Move {
            target: dotaoss_proto::Target::None,
        };
        let (named, _) = self.handles.heard(team, Some(handle), order);
        self.world.of_wire(named?)
    }

    /// The world, for an external unstable harness to read.
    #[cfg(feature = "unstable")]
    pub const fn world(&self) -> &World {
        &self.world
    }

    /// The world, for an external unstable harness to arrange before the next step.
    #[cfg(feature = "unstable")]
    pub const fn world_mut(&mut self) -> &mut World {
        &mut self.world
    }

    /// The hero a seat plays, while it stands.
    #[cfg(feature = "unstable")]
    pub fn hero_of(&self, seat: usize) -> Option<Entity> {
        self.seat_hero(seat)
    }

    /// The handle a seat's connection knows an entity by, once the seat was told of it.
    #[cfg(feature = "unstable")]
    pub fn handle_of(&self, seat: usize, entity: Entity) -> Option<dotaoss_proto::EntityId> {
        self.seat_handle_of(seat, entity)
    }

    /// The entity a seat's connection names by `handle`, while that name still holds.
    #[cfg(feature = "unstable")]
    pub fn entity_named(&self, seat: usize, handle: dotaoss_proto::EntityId) -> Option<Entity> {
        self.seat_entity_named(seat, handle)
    }

    #[cfg(all(test, not(feature = "unstable")))]
    pub(crate) const fn world(&self) -> &World {
        &self.world
    }

    #[cfg(all(test, not(feature = "unstable")))]
    pub(crate) const fn world_mut(&mut self) -> &mut World {
        &mut self.world
    }

    #[cfg(all(test, not(feature = "unstable")))]
    pub(crate) fn hero_of(&self, seat: usize) -> Option<Entity> {
        self.seat_hero(seat)
    }

    #[cfg(all(test, not(feature = "unstable")))]
    pub(crate) fn handle_of(&self, seat: usize, entity: Entity) -> Option<dotaoss_proto::EntityId> {
        self.seat_handle_of(seat, entity)
    }

    #[cfg(all(test, not(feature = "unstable")))]
    pub(crate) fn entity_named(
        &self,
        seat: usize,
        handle: dotaoss_proto::EntityId,
    ) -> Option<Entity> {
        self.seat_entity_named(seat, handle)
    }

    /// Each seat's snapshot of the current tick with no events, as after a
    /// scenario rearranged the world.
    pub fn restate(&mut self) -> Vec<Vec<ServerMsg>> {
        let mut streams = self
            .seats
            .iter()
            .map(|_| Vec::with_capacity(3))
            .collect::<Vec<_>>();
        self.publish(&mut streams, &[]);
        wire_streams(streams)
    }

    /// Keeps the finished tick for the replay, as the server's loop records it.
    fn record_tick(
        &mut self,
        before: u32,
        commands: &[Command],
        events: &[Event],
        workshop: Vec<WorkshopCastabilityView>,
    ) {
        let Some(tape) = self.tape.as_mut() else {
            return;
        };
        let tick = self.world.tick;
        if tick != before || !commands.is_empty() {
            tape.push(ReplayRecord::Orders {
                tick,
                orders: commands.iter().map(Command::told).collect(),
            });
        }
        if tick != before {
            let mut full = self.world.view_full();
            full.order_delays = self.line.views(None);
            let facts = self.world.side_facts(&full, &mut self.projection);
            if !facts.is_empty() {
                tape.push(ReplayRecord::SideFacts(facts));
            }
            tape.push(ReplayRecord::Msg(ServerMsg::Snapshot { view: full }));
            tape.extend(
                workshop
                    .into_iter()
                    .map(|view| ReplayRecord::Msg(ServerMsg::WorkshopCastability(view))),
            );
            if !events.is_empty() {
                let mut wire_events: Vec<EventKind> =
                    events.iter().map(|event| event.kind()).collect();
                crate::game::perspective::clamp_event_batch(&mut wire_events);
                tape.push(ReplayRecord::Msg(ServerMsg::Events {
                    tick,
                    events: wire_events,
                }));
            }
        }
        if let Some(winner) = self.world.victor() {
            tape.push(ReplayRecord::Msg(ServerMsg::MatchOver {
                winner,
                stats: self.world.match_stats(),
            }));
        }
    }

    /// Appends the finished tick. Every seat of a side is told the same view and events,
    /// projected once in that side's names.
    fn publish(
        &mut self,
        streams: &mut [Vec<LocalMessage>],
        events: &[Event],
    ) -> Vec<WorkshopCastabilityView> {
        for (slot, team) in self.seats.iter().zip(&mut self.teams) {
            if let Some(seat) = self.world.seat(*slot) {
                *team = seat.team;
            }
        }
        let tick = self.world.tick;
        self.handles.learn_disguises(&self.world);
        let mut told = [None, None, None];
        let mut recorded = Vec::new();
        for (stream, &team) in streams.iter_mut().zip(&self.teams) {
            let side = dotaoss_core::side_index(team);
            let (view, events, workshop) = told[side.unwrap_or(2)].get_or_insert_with(|| {
                let mut view = side
                    .map(|side| core::mem::take(&mut self.snapshots[side]))
                    .unwrap_or_default();
                let observation = write_side_view(
                    &self.world,
                    &self.line,
                    &mut self.handles,
                    team,
                    &mut view,
                    &mut self.projection,
                    side.is_some(),
                );
                let workshop = observation.as_ref().map(|raw| {
                    let mut local = raw.clone();
                    local.remap(|id| self.handles.name_of(team, id));
                    ServerMsg::WorkshopCastability(local)
                });
                if self.tape.is_some() {
                    recorded.extend(observation);
                }
                (
                    Arc::new(view),
                    side_events(events, &mut self.handles, team, tick),
                    workshop,
                )
            });
            stream.push(LocalMessage::Snapshot(Arc::clone(view)));
            if let Some(workshop) = workshop {
                stream.push(LocalMessage::wire(workshop.clone()));
            }
            stream.push(LocalMessage::Events {
                tick,
                events: events.clone(),
            });
        }
        self.publish_over(streams);
        recorded
    }

    fn publish_over(&self, streams: &mut [Vec<LocalMessage>]) {
        if let Some(winner) = self.world.victor() {
            let over = ServerMsg::MatchOver {
                winner,
                stats: self.world.match_stats(),
            };
            for stream in streams {
                stream.push(LocalMessage::wire(over.clone()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dotaoss_proto::{ItemId, Order};

    fn first_snapshot(streams: &[Vec<LocalMessage>]) -> &Arc<WorldView> {
        seat_snapshot(&streams[0])
    }

    fn seat_snapshot(stream: &[LocalMessage]) -> &Arc<WorldView> {
        stream
            .iter()
            .find_map(|message| match message {
                LocalMessage::Snapshot(view) => Some(view),
                _ => None,
            })
            .expect("seat has a snapshot")
    }

    fn recycle_view(game: &mut LocalMatch, view: WorldView) {
        game.recycle_snapshots(vec![vec![LocalMessage::Snapshot(Arc::new(view))]]);
    }

    #[test]
    fn repeated_oversized_and_full_recycles_leave_the_projection_pool_bounded() {
        use dotaoss_proto::limits::MAX_VIEW_UNITS;

        let cfg = crate::game::tests::support::config();
        let (mut game, _) = LocalMatch::new_shared(&cfg, &[], false).unwrap();
        let mut unit = game.world.view_full().units.remove(0);
        unit.queue.push(Order::Move {
            target: dotaoss_proto::Target::None,
        });

        for (size, admitted) in [(20_000, 0), (MAX_VIEW_UNITS, MAX_VIEW_UNITS)] {
            let mut counts = [0; 4];
            for count in &mut counts {
                let view = WorldView {
                    viewer: Some(Team::Radiant),
                    units: vec![unit.clone(); size],
                    ..WorldView::default()
                };
                recycle_view(&mut game, view);
                assert_eq!(game.snapshots[0].units.len(), admitted);
                drop(game.step_shared(&[&[]], &[]).unwrap());
                *count = game.projection.pooled_units();
            }

            assert!(
                counts.iter().all(|&count| count <= MAX_VIEW_UNITS),
                "projection scratch grew across recycles of size {size}: {counts:?}",
            );
        }
    }

    #[test]
    fn recycling_rejects_excess_capacity_and_neutral_views() {
        use dotaoss_proto::limits::{MAX_QUEUED_ORDERS, MAX_VIEW_UNITS};

        let cfg = crate::game::tests::support::config();
        let (mut game, _) = LocalMatch::new_shared(&cfg, &[], false).unwrap();
        let mut unit = game.world.view_full().units.remove(0);
        unit.queue = Vec::with_capacity(MAX_QUEUED_ORDERS + 1);
        for (viewer, units) in [
            (Team::Radiant, Vec::with_capacity(MAX_VIEW_UNITS + 1)),
            (Team::Radiant, vec![unit]),
            (Team::Neutral, Vec::new()),
        ] {
            recycle_view(
                &mut game,
                WorldView {
                    viewer: Some(viewer),
                    units,
                    ..WorldView::default()
                },
            );
            assert!(game.snapshots.iter().all(|view| view.viewer.is_none()));
        }
    }

    fn poisoned_snapshot(game: &LocalMatch, viewer: Team) -> WorldView {
        use dotaoss_proto::{
            CheatSwitches, ClockShift, EffectId, EffectView, OrderDelayView, PauseView,
            SkippedTick, Target, Vec2,
        };

        let mut view = game.world.view_full();
        let item = crate::game::ItemStack::bought(ItemId::CIRCLET, SlotId(0), 0).unwrap();
        let item = crate::game::item_view(&item, dotaoss_core::rules::NOMINAL_BP, &[], 0);
        view.tick = u32::MAX;
        view.viewer = Some(viewer);
        view.units.extend_from_within(..);
        for unit in &mut view.units {
            unit.queue = vec![Order::Move {
                target: Target::Unit(unit.id),
            }];
            unit.effects = vec![EffectView {
                effective_controls: 0,
                id: EffectId::DARK_ASCENSION,
                ticks_left: Some(7),
                stacks: Some(9),
                caster: Some(unit.id),
                inflictor: None,
                ticks_total: Some(7),
            }];
            unit.items = vec![Some(item)];
        }
        for player in &mut view.players {
            player.stash = Some(vec![Some(item)]);
        }
        view.players.extend_from_within(..);
        view.clock = Some(ClockShift { game: 7, day: 19 });
        view.cheats = Some(CheatSwitches {
            all_vision: true,
            creeps: true,
            free_spells: true,
            towers: true,
        });
        view.pause = Some(PauseView {
            paused_by: Some(SlotId(0)),
            resume_countdown_ticks: 3,
            unpause_locked_ticks: 5,
        });
        view.predicted_power_rune = Some(Vec2::from_ints(17, 31));
        view.skipped_ticks = vec![SkippedTick {
            tick: 7,
            events: Vec::new(),
        }];
        view.order_delays = vec![OrderDelayView {
            slot: SlotId(0),
            ticks: 9,
            settled: None,
        }];
        view
    }

    #[test]
    fn poisoned_cross_team_recycling_matches_unrecycled_publication() {
        use crate::game::tests::support::{config, fiend_against_fiend};

        let cfg = MatchConfig {
            picks: fiend_against_fiend(),
            ..config()
        };
        let (mut recycled, opening) = LocalMatch::new_shared(&cfg, &[], false).unwrap();
        let mut fresh = recycled.clone();
        let orders: [&[OutgoingOrder]; 2] = [&[]; 2];
        let full = fresh.world.view_full();
        for stream in &opening {
            assert!(seat_snapshot(stream).units.len() < full.units.len());
        }

        for tick in 0..2400 {
            let side = tick % 2;
            let viewer = [Team::Radiant, Team::Dire][side];
            let poison = poisoned_snapshot(&recycled, viewer);
            recycle_view(&mut recycled, poison);
            assert_eq!(
                recycled.snapshots[side].tick,
                u32::MAX,
                "poison was rejected"
            );

            let a = recycled.step_shared(&orders, &[]).unwrap();
            let b = fresh.step_shared(&orders, &[]).unwrap();
            for (seat, (actual, expected)) in a.streams.iter().zip(&b.streams).enumerate() {
                let actual =
                    dotaoss_proto::encode_frame_to_vec(seat_snapshot(actual).as_ref()).unwrap();
                let expected =
                    dotaoss_proto::encode_frame_to_vec(seat_snapshot(expected).as_ref()).unwrap();
                assert_eq!(actual, expected, "tick {tick}, seat {seat}");
            }
            recycled.recycle_snapshots(a.streams);
        }
    }

    #[test]
    fn recycling_reuses_returned_storage_and_preserves_held_snapshots() {
        let cfg = crate::game::tests::support::config();
        let (mut game, _) = LocalMatch::new_shared(&cfg, &[], false).expect("shared match");
        let orders = vec![&[][..]; cfg.picks.len()];

        let step = game.step_shared(&orders, &[]).unwrap();
        let held = Arc::clone(first_snapshot(&step.streams));
        let original = held.as_ref().clone();
        game.recycle_snapshots(step.streams);
        assert_eq!(Arc::strong_count(&held), 1);
        assert_eq!(*held, original);

        let step = game.step_shared(&orders, &[]).unwrap();
        let published = first_snapshot(&step.streams);
        let units = published.units.as_ptr();
        assert!(!published.units.is_empty());
        let released = Arc::downgrade(published);
        game.recycle_snapshots(step.streams);
        assert!(released.upgrade().is_none());

        let step = game.step_shared(&orders, &[]).unwrap();
        assert_eq!(first_snapshot(&step.streams).units.as_ptr(), units);
        assert_eq!(*held, original);
    }

    #[test]
    fn recycling_streams_reuses_empty_seat_buffers_and_discards_oversized_ones() {
        let cfg = crate::game::tests::support::config();
        let (mut game, _) = LocalMatch::new_shared(&cfg, &[], false).expect("shared match");
        let orders = vec![&[][..]; cfg.picks.len()];
        let step = game.step_shared(&orders, &[]).unwrap();
        let seats = step.streams.as_ptr();
        let messages = step.streams[0].as_ptr();
        game.recycle_streams(step.streams);
        assert!(game.streams.iter().all(Vec::is_empty));

        let mut step = game.step_shared(&orders, &[]).unwrap();
        assert_eq!(step.streams.as_ptr(), seats);
        assert_eq!(step.streams[0].as_ptr(), messages);
        step.streams[0].reserve_exact(RECYCLED_MESSAGES_PER_SEAT + 1);
        game.recycle_streams(step.streams);
        assert!(game.streams.is_empty());
    }

    #[test]
    fn an_applied_batch_is_recorded_even_without_another_tick_after_match_over() {
        let cfg = MatchConfig {
            map: dotaoss_core::DOTA_ID,
            rules: dotaoss_core::solo_mid_rules(dotaoss_core::map_of(dotaoss_core::DOTA_ID)),
            ..crate::game::tests::support::config()
        };
        let (mut game, _) = LocalMatch::new_recorded(&cfg, &[]).expect("recorded match");
        game.take_records();
        let purchase = Command {
            slot: SlotId(0),
            unit: None,
            order: Order::Buy {
                item: ItemId::CIRCLET,
            },
            queue: false,
            seq: 42,
        };
        let gold = game.world.seats[0].gold;
        let seen = game.tick();
        game.line
            .give(&game.world, purchase, Some(seen))
            .expect("admitted purchase");
        let (commands, events) = game.line.advance(&mut game.world, &mut game.refused);
        assert!(game.refused.is_empty());
        assert!(game.world.seats[0].gold < gold, "the purchase was applied");
        assert_eq!(commands.len(), 1);
        // An applied batch remains on tape if recording finds the world already complete.
        let tick = game.tick();
        game.world.winner = Some(Team::Neutral);
        assert!(game.world.step().is_empty());
        assert_eq!(game.tick(), tick);
        game.record_tick(tick, &commands, &events, Vec::new());
        let records = game.take_records();
        assert!(
            matches!(
                records.as_slice(),
                [ReplayRecord::Orders { tick: at, orders }, ReplayRecord::Msg(ServerMsg::MatchOver { .. })]
                    if *at == tick && orders == &vec![purchase.told()]
            ),
            "an applied batch keeps its authoritative tick, without repeating a snapshot: {records:?}"
        );
    }

    #[test]
    fn a_tick_with_an_illusion_tapes_its_side_facts_just_before_its_snapshot_and_other_ticks_tape_none()
     {
        use crate::game::{IllusionLifetime, IllusionSpec, wire_id};
        use dotaoss_proto::{Angle, SideFacts};

        let cfg = crate::game::MatchConfig {
            picks: crate::game::tests::support::fiend_against_fiend(),
            ..crate::game::tests::support::config()
        };
        let (mut game, _) = LocalMatch::new_recorded(&cfg, &[]).expect("recorded match");
        game.step(&[&[], &[]]).expect("a tick");
        assert!(
            !game
                .take_records()
                .iter()
                .any(|record| matches!(record, ReplayRecord::SideFacts(_))),
            "a tick with no illusion has nothing to add to its snapshot"
        );

        let template = game.hero_of(0).expect("Radiant hero");
        let controller = game.hero_of(1).expect("Dire hero");
        let pos = game.world().pos(template).expect("hero position");
        let image = game
            .world_mut()
            .spawn_illusion(IllusionSpec {
                owner: controller,
                template_unit: template,
                pos,
                facing: Angle::default(),
                dealt_bp: 10_000,
                taken_bp: 10_000,
                item_potency: dotaoss_core::ItemPotency::ILLUSION,
                inflictor: None,
                lifetime: IllusionLifetime::OnIllusion(300),
                bounty_override: None,
                copy_hp_mana: true,
            })
            .expect("an image of the hero");
        game.step(&[&[], &[]]).expect("a tick");
        let records = game.take_records();
        let facts = records
            .iter()
            .position(|record| matches!(record, ReplayRecord::SideFacts(_)))
            .expect("the image is told to the tape");
        assert_eq!(
            records[facts],
            ReplayRecord::SideFacts(SideFacts {
                tick: game.tick(),
                images: vec![(wire_id(image), wire_id(template))],
                enemy_bars: Vec::new(),
            }),
            "the image names the hero it is of, not the hero that controls it"
        );
        assert!(
            matches!(
                &records[facts + 1],
                ReplayRecord::Msg(ServerMsg::Snapshot { view }) if view.tick == game.tick()
            ),
            "the facts of a tick come right before its snapshot"
        );
    }

    #[test]
    fn seat_no_auto_attack_suppresses_idle_and_hold_without_disarm_and_allows_explicit_attack() {
        use dotaoss_proto::{Cheat, HeroId, Pick, StatusFlags, Target, Vec2};

        let picks = vec![
            Pick {
                slot: SlotId(0),
                team: Team::Radiant,
                hero: HeroId::SVEN,
            },
            Pick {
                slot: SlotId(1),
                team: Team::Dire,
                hero: HeroId::SNIPER,
            },
        ];
        let cfg = MatchConfig {
            map: dotaoss_core::DOTA_ID,
            cheats: true,
            picks,
            ..crate::game::tests::support::config_on(dotaoss_core::DOTA_ID)
        };
        let (mut game, _) = LocalMatch::new(&cfg, &[]).expect("local match");
        let default_hash = game.world().hash();
        let (fresh, _) = LocalMatch::new(&cfg, &[]).expect("fresh match");
        assert_eq!(default_hash, fresh.world().hash());

        game.set_seat_no_auto_attack(0, true);
        game.set_seat_no_auto_attack(1, true);
        assert_ne!(
            game.world().hash(),
            default_hash,
            "no_auto_attack=true enters world state hash"
        );

        let p0 = Vec2::from_ints(8000, 5000);
        let p1 = Vec2::from_ints(8150, 5000);
        let tp = |seq: u32, seen: u32, at: Vec2| OutgoingOrder {
            seq,
            unit: None,
            order: Order::Cheat {
                cheat: Cheat::Teleport { at },
            },
            seen,
            queue: false,
        };
        let seen = game.tick();
        game.step(&[&[tp(1, seen, p0)], &[tp(1, seen, p1)]])
            .expect("teleport");
        let hold = |seq: u32, seen: u32| OutgoingOrder {
            seq,
            unit: None,
            order: Order::Attack {
                target: Target::None,
            },
            seen,
            queue: false,
        };
        let seen = game.tick();
        game.step(&[&[hold(2, seen)], &[hold(2, seen)]])
            .expect("hold");

        let h0 = game.hero_of(0).expect("sven");
        let h1 = game.hero_of(1).expect("sniper");
        let hp0 = game.world().health.get(h0).expect("hp0").hp;
        let hp1 = game.world().health.get(h1).expect("hp1").hp;

        // 60 ticks (2s) adjacent on Hold: zero auto-attacks and NOT disarmed.
        for _ in 0..60 {
            game.step(&[&[], &[]]).expect("idle step");
        }
        assert_eq!(game.world().health.get(h0).expect("hp0").hp, hp0);
        assert_eq!(game.world().health.get(h1).expect("hp1").hp, hp1);
        let full = game.world().view_full();
        for u in full.units.iter().filter(|u| u.hero.is_some()) {
            assert_eq!(
                u.statuses.bits & StatusFlags::DISARMED,
                0,
                "no_auto_attack must not set StatusFlags::DISARMED"
            );
        }

        // Explicit attack order still attacks and deals damage.
        let sniper_handle = game.handle_of(0, h1).expect("sniper handle");
        let seen = game.tick();
        let atk = OutgoingOrder {
            seq: 3,
            unit: None,
            order: Order::Attack {
                target: Target::Unit(sniper_handle),
            },
            seen,
            queue: false,
        };
        game.step(&[&[atk], &[]]).expect("explicit attack");
        let mut dealt = false;
        for _ in 0..45 {
            game.step(&[&[], &[]]).expect("attack step");
            if game.world().health.get(h1).expect("hp1").hp < hp1 {
                dealt = true;
                break;
            }
        }
        assert!(dealt, "explicit Order::Attack must still land damage");
        assert_eq!(
            game.world().health.get(h0).expect("hp0").hp,
            hp0,
            "passive Sniper must not auto-retaliate"
        );
    }

    #[test]
    fn embedded_local_match_steps_with_offline_client_api() {
        use crate::game::{MatchSecrets, terrain_of, tree_positions};

        let map = dotaoss_core::map_of(dotaoss_core::DOTA_ID);
        let terrain = terrain_of(map);
        let trees = tree_positions(map, terrain);
        assert!(!trees.is_empty());

        let secrets = MatchSecrets::seeded(7);
        let cfg = MatchConfig {
            map: map.id,
            rules: dotaoss_core::solo_mid_rules(dotaoss_core::map_of(dotaoss_core::DOTA_ID)),
            match_id: secrets.match_id,
            master_key: secrets.master_key,
            stream: secrets.stream,
            ..crate::game::tests::support::config()
        };
        let (mut game, opening) =
            LocalMatch::new_shared(&cfg, &[OrderDelay::NONE], false).expect("local match starts");
        assert!(matches!(
            opening[0].first().and_then(LocalMessage::as_wire),
            Some(ServerMsg::MatchStart { .. })
        ));
        let seen = seat_snapshot(&opening[0]).tick;
        assert_eq!(seen, 1);

        let mismatch = game.step_shared(&[], &[]);
        assert!(matches!(
            mismatch,
            Err(LocalError::OrderCount {
                expected: 1,
                got: 0
            })
        ));

        let buy = OutgoingOrder {
            seq: 1,
            unit: None,
            order: Order::Buy {
                item: ItemId::CIRCLET,
            },
            seen,
            queue: false,
        };
        let step = game
            .step_shared(&[std::slice::from_ref(&buy)], &[])
            .expect("step with order");
        assert_eq!(seat_snapshot(&step.streams[0]).tick, 2);
        assert!(step.streams[0].iter().any(|msg| matches!(
            msg,
            LocalMessage::Events { events, .. }
                if events.iter().any(|ev| matches!(
                    ev,
                    EventKind::ItemBought {
                        slot: SlotId(0),
                        item: ItemId::CIRCLET
                    }
                ))
        )));
    }

    #[test]
    fn an_arranged_world_is_told_to_every_seat_as_a_fresh_snapshot() {
        let cfg = crate::game::tests::support::config();
        let (mut local, _) = LocalMatch::new(&cfg, &[OrderDelay::NONE]).expect("match");
        let tick = local.tick();
        local.world_mut().seats[0].gold = 4321;
        let told = local.restate();
        let ServerMsg::Snapshot { view } = &told[0][0] else {
            panic!("a restated tick opens with the snapshot");
        };
        assert_eq!(view.tick, tick);
        let gold = view
            .players
            .iter()
            .find(|p| p.slot.0 == 0)
            .and_then(|p| p.gold);
        assert_eq!(gold, Some(4321));
        assert!(matches!(&told[0][1], ServerMsg::Events { events, .. } if events.is_empty()));
    }

    #[test]
    fn projected_control_bits_equal_the_authoritative_predicates_instead_of_effect_icons() {
        use crate::game::Modifier;
        use dotaoss_core::{Control, ModifierKind};
        use dotaoss_proto::{EffectId, HeroId, Pick, RulePreset, TickMode};

        let cfg = MatchConfig {
            match_id: 7,
            master_key: [7; 32],
            stream: 1,
            picks: vec![
                Pick {
                    slot: SlotId(0),
                    team: Team::Radiant,
                    hero: HeroId::SHADOW_FIEND,
                },
                Pick {
                    slot: SlotId(1),
                    team: Team::Dire,
                    hero: HeroId::SHADOW_FIEND,
                },
            ],
            map: dotaoss_core::DOTA_ID,
            rules: dotaoss_core::rules_for(dotaoss_core::DOTA_ID, RulePreset::SoloMid),
            mode: TickMode::Lockstep,
            ack_timeout_ticks: 150,
            cheats: false,
            spawn_modifiers: Vec::new(),
            immortal_structures: false,
            immortal_heroes: false,
            neutral_items: false,
            death_limit_override: None,
            fixed_respawn_override: None,
            skip_fountain_linger: false,
            starting_gold_lost: Vec::new(),
            catalogue: dotaoss_core::Catalogue::FULL,
            economy_events: Vec::new(),
        };
        let (mut local, _) = LocalMatch::new(&cfg, &[OrderDelay::NONE]).expect("match");
        let hero = local.hero_of(0).expect("hero");
        let hero_handle = local.handle_of(0, hero).expect("handle");
        for (control, expected) in [
            (Control::Silence, 1u32 << 13),
            (Control::Root, 1u32 << 14),
            (Control::Disarm, 1u32 << 15),
        ] {
            local.world_mut().put_modifier(
                hero,
                Modifier::new(
                    ModifierKind::Control {
                        control,
                        effect: EffectId::STUNNED,
                    },
                    None,
                    None,
                    Some(3),
                ),
            );
            let mut last_bits = 0u32;
            for _ in 0..4 {
                let streams = local.step(&[&[], &[]]).expect("step");
                let view = streams[0]
                    .iter()
                    .find_map(|msg| match msg {
                        ServerMsg::Snapshot { view } => Some(view),
                        _ => None,
                    })
                    .expect("snapshot");
                let sheet = view.unit(hero_handle).expect("own hero");
                last_bits = sheet.statuses.bits;
                let world = local.world();
                let predicates = [
                    world.silenced(hero),
                    world.rooted(hero),
                    world.disarmed(hero),
                ];
                for (index, on) in predicates.into_iter().enumerate() {
                    assert_eq!(sheet.statuses.bits & (1 << (13 + index)) != 0, on);
                }
            }
            assert_eq!(last_bits & expected, 0, "expired control is cleared");
        }
    }

    #[test]
    fn a_visible_attack_phase_does_not_identify_which_hidden_neutral_is_attacked() {
        use crate::game::{ActionPhase, ActionState, wire_id};
        use dotaoss_proto::{
            Cheat, HeroId, Pick, RulePreset, Target, TickMode, UnitActionPhase, Vec2,
        };

        let side_of = |i: usize| if i == 0 { Team::Radiant } else { Team::Dire };
        let at = |observer: usize, x: i32, y: i32| {
            if observer == 0 {
                Vec2::from_ints(x, y)
            } else {
                Vec2::from_ints(
                    dotaoss_core::rules::MAP_SIZE - x - 3000,
                    dotaoss_core::rules::MAP_SIZE - y - 3000,
                )
            }
        };
        for observer in [0usize, 1] {
            let actor = 1 - observer;
            let cfg = MatchConfig {
                match_id: 7,
                master_key: [7; 32],
                stream: 1,
                picks: vec![
                    Pick {
                        slot: SlotId(0),
                        team: Team::Radiant,
                        hero: HeroId::SHADOW_FIEND,
                    },
                    Pick {
                        slot: SlotId(1),
                        team: Team::Dire,
                        hero: HeroId::SHADOW_FIEND,
                    },
                ],
                map: dotaoss_core::DOTA_ID,
                rules: dotaoss_core::rules_for(dotaoss_core::DOTA_ID, RulePreset::SoloMid),
                mode: TickMode::Lockstep,
                ack_timeout_ticks: 150,
                cheats: true,
                spawn_modifiers: Vec::new(),
                immortal_structures: false,
                immortal_heroes: false,
                neutral_items: false,
                death_limit_override: None,
                fixed_respawn_override: None,
                skip_fountain_linger: false,
                starting_gold_lost: Vec::new(),
                catalogue: dotaoss_core::Catalogue::FULL,
                economy_events: Vec::new(),
            };
            let (mut local, _) = LocalMatch::new(&cfg, &[OrderDelay::NONE]).expect("match");
            let (neutral, alternative);
            {
                let world = local.world_mut();
                world.cheat(SlotId(0), None, Cheat::StartGame, &mut Vec::new());
                world.cheat(
                    SlotId(0),
                    None,
                    Cheat::AllVision { on: true },
                    &mut Vec::new(),
                );
                neutral = world.spawn_neutral(
                    dotaoss_core::NeutralKind::Kobold,
                    at(observer, 9450, 9450),
                    0,
                    0,
                );
                alternative = world.spawn_neutral(
                    dotaoss_core::NeutralKind::Kobold,
                    at(observer, 9500, 9500),
                    0,
                    0,
                );
                for (index, position) in [
                    (observer, at(observer, 8000, 8000)),
                    (actor, at(observer, 9100, 9100)),
                ] {
                    let hero = world.seats[index].unit.expect("hero");
                    world.cheat(
                        SlotId(index as u8),
                        Some(hero),
                        Cheat::Teleport { at: position },
                        &mut Vec::new(),
                    );
                }
            }
            let _ = local.step(&[&[], &[]]).expect("step");
            let neutral_handle = local.handle_of(actor, neutral).expect("actor sees neutral");
            let seen = local.tick();
            let stop = OutgoingOrder {
                seq: 1,
                unit: None,
                order: Order::Move {
                    target: Target::None,
                },
                seen,
                queue: false,
            };
            let attack = OutgoingOrder {
                seq: 1,
                unit: None,
                order: Order::Attack {
                    target: Target::Unit(neutral_handle),
                },
                seen,
                queue: false,
            };
            {
                let world = local.world_mut();
                world.cheat(
                    SlotId(0),
                    None,
                    Cheat::AllVision { on: false },
                    &mut Vec::new(),
                );
                let body = world.seats[actor].unit.expect("actor");
                let actor_pos = world.transform.get(body).expect("actor pos").pos;
                world.add_ground_fow_viewer(
                    side_of(observer),
                    actor_pos,
                    dotaoss_core::rules::SENTRY_PLACEMENT_VISION_RADIUS,
                    dotaoss_core::rules::SENTRY_PLACEMENT_VISION_TICKS,
                );
            }
            let mut cmds: [Vec<OutgoingOrder>; 2] = [Vec::new(), Vec::new()];
            cmds[observer].push(stop);
            cmds[actor].push(attack);
            let mut last_streams = local.step(&[&cmds[0], &cmds[1]]).expect("attack step");
            let mut reached = false;
            for _ in 0..24 {
                let body = local.world().seats[actor].unit.expect("actor");
                if matches!(
                    local.world().action.get(body).map(|a| a.state),
                    Some(ActionState::Attack {
                        target,
                        phase: ActionPhase::Before { .. }
                    }) if target == neutral
                ) {
                    reached = true;
                    break;
                }
                last_streams = local.step(&[&[], &[]]).expect("wait windup");
            }
            assert!(reached, "ordinary attack reaches wind-up");
            let body = local.world().seats[actor].unit.expect("body");
            assert!(local.world().shows(side_of(observer), body));
            assert!(!local.world().shows(side_of(observer), neutral));
            assert!(!local.world().shows(side_of(observer), alternative));
            let view = last_streams[observer]
                .iter()
                .find_map(|msg| match msg {
                    ServerMsg::Snapshot { view } => Some(view),
                    _ => None,
                })
                .expect("observer view");
            let attacker = view
                .units
                .iter()
                .find(|u| u.hero.is_some() && u.team == side_of(actor))
                .expect("visible enemy body")
                .id;
            let raw_view = local.world().view(side_of(observer));
            assert!(raw_view.unit(wire_id(neutral)).is_none());
            assert!(raw_view.unit(wire_id(alternative)).is_none());
            assert!(
                view.aggro
                    .iter()
                    .find(|row| row.unit == attacker)
                    .is_none_or(|row| row.swing.is_none()),
                "target identity stays withheld"
            );
            let phase = view
                .unit(attacker)
                .expect("attacker")
                .action_phase
                .expect("visible phase");
            assert_eq!(phase.phase, UnitActionPhase::AttackWindup);
            assert_eq!(phase.elapsed, 0);

            let before = local.world().hash();
            let full_before = local.world().view_full();
            let mut changed = local.clone();
            let frame: Vec<u8> = local.restate()[observer]
                .iter()
                .flat_map(|m| dotaoss_proto::encode_frame_to_vec(m).expect("encode"))
                .collect();
            let ActionState::Attack { target, .. } = &mut changed
                .world_mut()
                .action
                .get_mut(body)
                .expect("action")
                .state
            else {
                panic!("attack");
            };
            *target = alternative;
            assert_ne!(changed.world().hash(), before);
            assert_ne!(changed.world().view_full(), full_before);
            let after: Vec<u8> = changed.restate()[observer]
                .iter()
                .flat_map(|m| dotaoss_proto::encode_frame_to_vec(m).expect("encode"))
                .collect();
            assert_eq!(
                frame, after,
                "complete observer snapshot stream must stay identical"
            );
        }
    }
}
