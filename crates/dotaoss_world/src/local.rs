//! A lockstep match inside the caller's process.
//!
//! Every [`LocalMatch::step`] takes each seat's orders, advances the world
//! one tick and returns what each seat's connection would have been
//! sent, through the same side view and event filter the network loop uses:
//! a seat learns nothing here it would not learn from a server.

use core::fmt;
use std::sync::Arc;

use dotaoss_core::{ModifierKind, ScanLedger};
use dotaoss_proto::{
    Cheat, CheatGold, EntityId, Fixed, FullRecord, GatheringView, Heard, HeroId, HeroUpgrades,
    ItemId, Line, MapId, MatchRules, ObjectiveKind, ObjectiveSet, OutgoingOrder, RejectReason,
    ReplayRecord, RuneKind, RuneSet, ServerMsg, SideRecord, SlotId, SlotOrder, Speaker, Team, Tick,
    Ticks, UnitKind, Vec2, WorkshopCastabilityView, WorldView,
};

use crate::chat::SeatChat;
#[cfg(any(test, feature = "unstable", feature = "test-support"))]
use crate::game::{Entity, World};
use crate::game::{Event, HeroVisionAudit, MatchConfig, OrderDelay, prepare_recycled_view};
use crate::session::{Match, MatchCommand, Side, SubmitError};

mod lobby;
pub use lobby::LocalLobby;

/// Walk progress state of a seat's hero, for read-only harness measurements.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WalkState {
    /// Whether the hero still has an unfinished walk order.
    pub unfinished: bool,
    /// Whether the hero is currently turning in place toward its walk heading.
    pub turning_on_the_spot: bool,
}

/// Compact privileged view of one hero ability book slot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PrivilegedAbility {
    pub level: u8,
    pub cooldown: u32,
}

/// Compact privileged view of one item stack slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PrivilegedItem {
    pub id: ItemId,
    pub cooldown: u32,
}

/// Compact privileged view of one side's Glyph of Fortification state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PrivilegedGlyph {
    pub charges: u8,
    pub structures_active: bool,
    pub ready_after: u32,
}

/// Compact privileged view of a boss lair or Tormentor respawn clock.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PrivilegedBossClock {
    pub home: Vec2,
    pub alive: bool,
    pub respawn_at: u32,
    pub falls: u32,
}

/// Compact privileged view of one match seat, read without exposing ECS internals.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrivilegedSeat {
    pub slot: SlotId,
    pub team: Team,
    pub hero: HeroId,
    pub unit: Option<EntityId>,
    pub pos: Option<Vec2>,
    pub alive: bool,
    pub dead: bool,
    pub respawn_left: u32,
    pub hp: Fixed,
    pub max_hp: Fixed,
    pub mana: Fixed,
    pub max_mana: Fixed,
    pub borrowed_hp: Fixed,
    pub borrowed_max_hp: Fixed,
    pub level: u8,
    pub xp: i32,
    pub gold: i32,
    pub earned_gold: i32,
    pub owned_net_worth: i64,
    pub kills: u16,
    pub deaths: u16,
    pub assists: u16,
    pub last_hits: u16,
    pub denies: u16,
    pub abandoned: bool,
    pub buyback_ready_at: u32,
    pub buyback_respawn_penalty: u32,
    pub stash_count: u8,
    pub courier_alive: bool,
    pub courier_respawn_left: u32,
    pub teleport_live: bool,
    pub upgrades: HeroUpgrades,
    pub abilities: [Option<PrivilegedAbility>; 8],
    pub bag_items: [Option<PrivilegedItem>; 9],
    pub stash_items: [Option<PrivilegedItem>; 6],
    pub town_portal: Option<PrivilegedItem>,
    pub has_neutral_item: bool,
    pub item_slot_active: [bool; 6],
    pub neutral_item_active: bool,
}

/// Compact privileged view of one map structure or objective unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PrivilegedObjective {
    pub kind: UnitKind,
    pub team: Team,
    pub pos: Vec2,
    pub hp: Fixed,
    pub max_hp: Fixed,
    pub alive: bool,
    pub lane: Option<u8>,
    pub tier: Option<u8>,
    pub ranged_barracks: bool,
    pub invulnerable: bool,
    pub backdoor_protection: bool,
    pub fortified: bool,
    pub capture_guard: bool,
    pub lit_for: Option<Team>,
    pub lamp_off: bool,
    pub shrine_ready: bool,
    pub twin_gate_active: bool,
    pub lotuses: u8,
    pub gathering: Option<GatheringView>,
}

/// Reusable, read-only omniscient snapshot of match state for training critics and shaping.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrivilegedSnapshot {
    pub tick: u32,
    pub clock: u32,
    pub horn_tick: u32,
    pub night: bool,
    pub map: MapId,
    pub rules: MatchRules,
    pub death_limit: u16,
    pub objectives_mask: ObjectiveSet,
    pub runes_mask: RuneSet,
    pub glyphs: [PrivilegedGlyph; 2],
    pub scan_charges: [u8; 2],
    pub shop_stock_left: [u32; 2],
    pub fountains: [Option<Vec2>; 2],
    pub standing_structures: u16,
    pub seats: Vec<PrivilegedSeat>,
    pub objectives: Vec<PrivilegedObjective>,
    pub runes: Vec<(Vec2, RuneKind)>,
    pub lairs: Vec<PrivilegedBossClock>,
    pub tormentor: Option<PrivilegedBossClock>,
    pub audits: Vec<HeroVisionAudit>,
}

impl Default for PrivilegedSnapshot {
    fn default() -> Self {
        Self {
            tick: 0,
            clock: 0,
            horn_tick: 0,
            night: false,
            map: dotaoss_core::DOTA_ID,
            rules: dotaoss_core::rules_for(
                dotaoss_core::DOTA_ID,
                dotaoss_proto::RulePreset::Default,
            ),
            death_limit: 0,
            objectives_mask: ObjectiveSet::NONE,
            runes_mask: RuneSet::NONE,
            glyphs: [PrivilegedGlyph::default(); 2],
            scan_charges: [0; 2],
            shop_stock_left: [0; 2],
            fountains: [None; 2],
            standing_structures: 0,
            seats: Vec::new(),
            objectives: Vec::new(),
            runes: Vec::new(),
            lairs: Vec::new(),
            tormentor: None,
            audits: Vec::new(),
        }
    }
}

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

/// Why [`LocalMatch::apply_setup_cheats`] refused a privileged setup batch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SetupCheatError {
    /// The match already sent `MatchOver`.
    MatchOver,
    /// The match reached its simulation-tick limit.
    TickLimit { tick: u32, limit: u32 },
    /// The match is currently paused and cannot advance a setup tick.
    Paused,
    /// Cheat at `index` in the batch failed validation; no state was mutated.
    Rejected { index: usize, reason: RejectReason },
}

impl fmt::Display for SetupCheatError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MatchOver => {
                formatter.write_str("the match cannot apply setup cheats after MatchOver")
            }
            Self::TickLimit { tick, limit } => write!(
                formatter,
                "the training match reached tick {tick} (limit {limit})"
            ),
            Self::Paused => formatter.write_str("the match cannot apply setup cheats while paused"),
            Self::Rejected { index, reason } => {
                write!(formatter, "setup cheat {index} was rejected: {reason:?}")
            }
        }
    }
}

impl std::error::Error for SetupCheatError {}

/// A synchronous lockstep match, seats in slot order.
///
/// Thin lockstep wrapper around [`Match`]: drives seat streams from [`Match::project_side`] and
/// the optional replay tape from [`Match::record`] so local and served matches run one host state
/// machine.
#[cfg_attr(
    not(any(feature = "unstable", feature = "test-support")),
    doc = "\n```compile_fail,E0599\n# fn leak(local: &dotaoss_world::local::LocalMatch) {\nlet _ = local.world(); // raw ECS World is not exposed without unstable/test-support\n# }\n```"
)]
#[derive(Clone)]
pub struct LocalMatch {
    machine: Match,
    tick_limit: Option<u32>,
    seats: Vec<SlotId>,
    /// The side each seat sees as, in seat order.
    teams: Vec<Team>,
    /// Snapshot storage returned by the consumer, indexed by viewer.
    snapshots: [WorldView; 2],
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
    /// Ability-slot orders use HUD/view slot numbering matching the projected
    /// bar on the preceding tick (`tick - 1`), not internal ability-book indices.
    pub orders: Vec<SlotOrder>,
}

/// A message for a local seat. Teammates receive the same immutable atomic tick allocation.
#[derive(Clone)]
pub enum LocalMessage {
    /// The immutable atomic tick record shared by the seats of one team.
    Tick(Arc<SideRecord>),
    /// A message other than a per-tick team record, as told to this seat.
    Wire(Box<ServerMsg>),
}

impl LocalMessage {
    /// Wraps a message other than a per-tick team record.
    pub fn wire(message: ServerMsg) -> Self {
        debug_assert!(!matches!(&message, ServerMsg::Tick(_)));
        Self::Wire(Box::new(message))
    }

    /// Borrows the message in the [`Self::Wire`] variant, if present.
    pub fn as_wire(&self) -> Option<&ServerMsg> {
        match self {
            Self::Wire(message) => Some(message),
            _ => None,
        }
    }

    /// Converts this to a wire message, cloning a tick record if it has another owner.
    pub fn into_wire(self) -> ServerMsg {
        match self {
            Self::Tick(record) => ServerMsg::Tick(Box::new(Arc::unwrap_or_clone(record))),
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
    /// Ability-slot orders use HUD/view slot numbering matching the projected
    /// bar on the preceding tick (`tick - 1`), not internal ability-book indices.
    pub orders: Vec<SlotOrder>,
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
        let machine = match kits {
            Some(kits) => Match::from_ability_draft_kits(cfg, kits, delays, SeatChat::Pings),
            None => Match::from_config(cfg, delays, SeatChat::Pings),
        }
        .map_err(|error| LocalError::Config {
            message: error.to_string(),
        })?;
        Ok(Self::from_spawned(machine, recorded))
    }

    pub(crate) fn from_spawned(
        mut machine: Match,
        recorded: bool,
    ) -> (Self, Vec<Vec<LocalMessage>>) {
        let before = machine.sim_tick().map_or(0, Tick::index);
        let _ = machine.step();
        let start = ServerMsg::MatchStart {
            info: Box::new(machine.info().clone()),
        };
        let seats = machine.info().picks.iter().map(|pick| pick.slot).collect();
        let teams = machine.info().picks.iter().map(|pick| pick.team).collect();
        let mut local = Self {
            machine,
            tick_limit: None,
            seats,
            teams,
            snapshots: Default::default(),
            streams: Vec::new(),
            tape: recorded.then(Vec::new),
        };
        let mut streams = local
            .seats
            .iter()
            .map(|_| vec![LocalMessage::wire(start.clone())])
            .collect::<Vec<_>>();
        let workshop = local.publish(&mut streams, true);
        local.record_tick(before, workshop);
        (local, streams)
    }

    /// Borrow the underlying host-agnostic [`Match`] state machine.
    #[inline]
    pub fn machine(&self) -> &Match {
        &self.machine
    }

    /// Mutably borrow the underlying host-agnostic [`Match`] state machine.
    #[inline]
    pub fn machine_mut(&mut self) -> &mut Match {
        &mut self.machine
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
        self.machine.victor().is_none() && self.tick_limit.is_some_and(|limit| self.tick() >= limit)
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
        if self.machine.victor().is_some() {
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
        if self.machine.pause().is_some() {
            for (stream, batch) in streams.iter_mut().zip(orders) {
                stream.extend(batch.iter().map(|order| {
                    LocalMessage::wire(ServerMsg::OrderRejected {
                        seq: order.seq,
                        reason: RejectReason::NotReady,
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
        let before = self.tick();
        let _ = self.machine.step();
        if self.machine.pause().is_some() {
            self.machine.clear_pause_lock();
        }
        for refusal in self.machine.last_refused() {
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
        let workshop = if self.tick() != before {
            self.publish(&mut streams, true)
        } else {
            self.publish_over(&mut streams);
            Vec::new()
        };
        self.record_tick(before, workshop);
        Ok(LocalSharedStep {
            streams,
            events: self.machine.last_events().to_vec(),
            orders: self.machine.last_taken_orders().to_vec(),
        })
    }

    /// Resumes an in-process simulation paused by a Workshop bot. Its next step advances again.
    pub fn resume_debug_pause(&mut self) {
        self.machine.resume_debug_pause();
    }

    /// Submits a match-level action (e.g. `MatchAction::DebugPause`, `Pause`, `Unpause`) for
    /// `seat` and returns each seat's updated pause snapshot.
    pub fn match_action(
        &mut self,
        seat: SlotId,
        action: dotaoss_proto::MatchAction,
    ) -> Result<Vec<Vec<ServerMsg>>, crate::SubmitError> {
        self.machine
            .submit(seat, 0, None, MatchCommand::Match(action))?;
        if action == dotaoss_proto::MatchAction::DebugPause && self.machine.pause().is_some() {
            self.machine.clear_pause_lock();
        }
        self.machine.invalidate_projections();
        let tick = Tick::new(self.tick());
        let mut streams = Vec::with_capacity(self.seats.len());
        for &team in &self.teams {
            let view = match Side::from_team(team) {
                Some(side) => {
                    let recycled = core::mem::take(&mut self.snapshots[side.index()]);
                    self.machine.project_side_view_only(side, recycled).0
                }
                None => self.machine.project_other_team(team, false).0,
            };
            streams.push(vec![ServerMsg::Tick(Box::new(SideRecord::new(
                tick,
                team,
                view,
                Vec::new(),
                Vec::new(),
            )))]);
        }
        Ok(streams)
    }

    /// Consumes finished seat streams and makes unshared snapshot storage available
    /// for the next publication. Only bounded Radiant and Dire snapshots are
    /// retained. Any snapshot still held by a consumer stays valid.
    pub fn recycle_snapshots(
        &mut self,
        streams: impl IntoIterator<Item = impl IntoIterator<Item = LocalMessage>>,
    ) {
        for message in streams.into_iter().flatten() {
            if let LocalMessage::Tick(shared) = message
                && let Some(mut record) = Arc::into_inner(shared)
                && let Some(side) = record.view.viewer.and_then(dotaoss_core::side_index)
                && prepare_recycled_view(&mut record.view)
            {
                self.snapshots[side] = record.view;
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
        for ((stream, &slot), given) in streams.iter_mut().zip(&self.seats).zip(orders) {
            for order in given.iter() {
                if let Err(SubmitError::Order(reason)) = self.machine.submit(
                    slot,
                    order.seq,
                    Some(order.seen),
                    MatchCommand::from_recorded(order.order.clone()),
                ) {
                    stream.push(LocalMessage::wire(ServerMsg::OrderRejected {
                        seq: order.seq,
                        reason,
                    }));
                }
            }
        }
    }

    fn publish_lines(&mut self, streams: &mut [Vec<LocalMessage>], lines: &[&[Line]]) {
        let tick = Some(Tick::new(self.tick()));
        for (seat, batch) in lines.iter().enumerate() {
            let (slot, team) = (self.seats[seat], self.teams[seat]);
            for line in *batch {
                match self
                    .machine
                    .admit_tactical(SeatChat::Pings, slot, team, line)
                {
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
            && let Some(world) = self.machine.world.as_deref_mut()
            && let Some(held) = world.seats.iter_mut().find(|s| s.slot == slot)
        {
            held.no_auto_attack = disabled;
        }
    }

    /// The tick the world stands on.
    pub fn tick(&self) -> u32 {
        self.machine.sim_tick().map_or(0, Tick::index)
    }

    /// Deterministic hash of the authoritative world state.
    pub fn hash(&self) -> u64 {
        self.machine.hash().0
    }

    /// Live scoreboard statistics across every seat.
    pub fn stats(&self) -> dotaoss_proto::MatchStats {
        self.machine.stats()
    }

    /// Omniscient snapshot of the whole map.
    pub fn full_view(&self) -> WorldView {
        self.machine
            .world
            .as_deref()
            .expect("LocalMatch always has a spawned world")
            .view_full()
    }

    /// Winner of the match once finished (`Team::Neutral` is a draw).
    pub fn victor(&self) -> Option<Team> {
        self.machine.victor()
    }

    /// Simulation tick of the match horn (pregame end).
    pub fn horn_tick(&self) -> u32 {
        self.machine.horn_tick()
    }

    /// The match clock in ticks (simulation tick plus any game-clock shift).
    pub fn clock(&self) -> u32 {
        self.machine.clock()
    }

    /// Active match rules of this match.
    pub fn rules(&self) -> MatchRules {
        self.machine
            .world
            .as_deref()
            .expect("LocalMatch always has a spawned world")
            .rules
    }

    /// The [`SlotId`] of `seat` by index, if in range.
    pub fn seat_slot(&self, seat: usize) -> Option<SlotId> {
        self.seats.get(seat).copied()
    }

    /// Scoreboard KDA counts `(kills, deaths, assists)` of `seat`, without allocating a
    /// full [`dotaoss_proto::MatchStats`] snapshot.
    pub fn seat_kda(&self, seat: usize) -> Option<(u16, u16, u16)> {
        let slot = self.seats.get(seat).copied()?;
        let world = self.machine.world.as_deref()?;
        world
            .seats
            .iter()
            .find(|held| held.slot == slot)
            .map(|held| (held.kills, held.deaths, held.assists))
    }

    /// Authoritative carrier-independent owned net worth of `seat` (item owner's worth,
    /// including stash, courier, and specialist/stashed companion bags).
    pub fn owned_net_worth(&self, seat: usize) -> i64 {
        let Some(world) = self.machine.world.as_deref() else {
            return 0;
        };
        let Some(slot) = self.seats.get(seat).copied() else {
            return 0;
        };
        world
            .seats
            .iter()
            .find(|held| held.slot == slot)
            .map_or(0, |held| i64::from(world.owned_net_worth(held)))
    }

    /// Health currently lent to `unit` by an active Unholy Strength toggle (whole points),
    /// or zero if inactive, dead, or unknown.
    pub fn borrowed_health(&self, unit: EntityId) -> i32 {
        let Some(world) = self.machine.world.as_deref() else {
            return 0;
        };
        world
            .of_wire(unit)
            .map_or(0, |entity| world.unholy_borrowed_hp(entity).to_int())
    }

    /// Maximum-health increase currently lent to `unit` by an active Unholy Strength toggle
    /// (whole points), accounting for fractional base strength crossing a whole point.
    pub fn borrowed_max_health(&self, unit: EntityId) -> i32 {
        let Some(world) = self.machine.world.as_deref() else {
            return 0;
        };
        world
            .of_wire(unit)
            .map_or(0, |entity| world.unholy_max_hp_loan(entity).to_int())
    }

    /// Authoritative wire [`EntityId`] of `seat`'s active companion unit (such as Spirit Bear),
    /// while it stands.
    pub fn companion(&self, seat: usize) -> Option<EntityId> {
        let world = self.machine.world.as_deref()?;
        let hero = self.seat_hero(seat)?;
        world
            .lone_druid
            .bears
            .iter()
            .find(|slot| slot.druid == hero)
            .and_then(|slot| slot.bear)
            .filter(|&bear| world.entities.contains(bear))
            .map(crate::game::wire_id)
    }

    /// Populates `out` with the hero vision audit row for `slot`, reusing `out`'s storage.
    pub fn vision_audit(&self, slot: SlotId, out: &mut Vec<HeroVisionAudit>) {
        if let Some(world) = self.machine.world.as_deref() {
            world.audit_hero_vision_for_slot(slot, out);
        } else {
            out.clear();
        }
    }

    /// Populates `out` with hero vision audit rows for every playable seat, reusing `out`'s
    /// storage.
    pub fn vision_audits(&self, out: &mut Vec<HeroVisionAudit>) {
        self.machine.audit_hero_vision(out);
    }

    /// Edge-to-edge distance in world units between two standing entities, or `None` if either
    /// entity is absent or has no world position.
    pub fn reach(&self, from: EntityId, to: EntityId) -> Option<Fixed> {
        let world = self.machine.world.as_deref()?;
        let a = world.of_wire(from)?;
        let b = world.of_wire(to)?;
        let here = world.pos(a)?;
        let there = world.pos(b)?;
        let dx = i128::from(here.x.raw) - i128::from(there.x.raw);
        let dy = i128::from(here.y.raw) - i128::from(there.y.raw);
        let dist_sq = (dx * dx + dy * dy).max(0) as u128;
        let center_raw = dist_sq.isqrt().min(i32::MAX as u128) as i32;
        let edge = Fixed::from_raw(center_raw) - world.hulls(a, b);
        Some(edge.max(Fixed::ZERO))
    }

    /// Whether `team` currently sees the authoritative wire entity `unit`.
    pub fn shows(&self, team: Team, unit: EntityId) -> bool {
        self.machine.sight().sees_unit(team, unit)
    }

    /// Authoritative map position of wire entity `unit`, if it has a transform.
    pub fn unit_pos(&self, unit: EntityId) -> Option<Vec2> {
        let world = self.machine.world.as_deref()?;
        let entity = world.of_wire(unit)?;
        world.transform.get(entity).map(|transform| transform.pos)
    }

    /// Whether the authoritative wire entity `unit` currently stands alive.
    pub fn unit_alive(&self, unit: EntityId) -> bool {
        self.machine
            .world
            .as_deref()
            .and_then(|world| world.of_wire(unit).map(|entity| world.alive(entity)))
            .unwrap_or(false)
    }

    /// Whether `seat`'s hero is alive and currently in range of a shop.
    pub fn hero_at_shop(&self, seat: usize) -> bool {
        let Some(world) = self.machine.world.as_deref() else {
            return false;
        };
        self.seat_hero(seat)
            .is_some_and(|hero| world.alive(hero) && world.at_shop(hero))
    }

    /// Walk progress state of `seat`'s hero.
    pub fn walk_state(&self, seat: usize) -> WalkState {
        let Some(world) = self.machine.world.as_deref() else {
            return WalkState::default();
        };
        let Some(hero) = self.seat_hero(seat) else {
            return WalkState::default();
        };
        WalkState {
            unfinished: world.walk_unfinished(hero),
            turning_on_the_spot: world.turning_on_the_spot(hero),
        }
    }

    /// Captures a read-only omniscient [`PrivilegedSnapshot`] into `out`, reusing its buffers.
    pub fn privileged_snapshot_into(&self, out: &mut PrivilegedSnapshot) {
        let world = self
            .machine
            .world
            .as_deref()
            .expect("LocalMatch always has a spawned world");
        world.audit_hero_vision(&mut out.audits);
        let now = world.clock();
        out.tick = world.tick;
        out.clock = now;
        out.horn_tick = world.schedule().horn;
        out.night = world.time_of_day().night;
        out.map = self.machine.info().map;
        out.rules = world.rules;
        out.death_limit = world
            .rule_overrides
            .death_limit
            .unwrap_or(world.rules.death_limit);
        out.objectives_mask = world.objectives;
        out.runes_mask = world.runes;
        for side in 0..2 {
            let glyph = &world.glyphs[side];
            out.glyphs[side] = PrivilegedGlyph {
                charges: glyph.held(now).charges,
                structures_active: glyph.structures_until > now,
                ready_after: glyph.ready_after(now),
            };
            out.scan_charges[side] = world.scans.0[side]
                .map_or_else(
                    || ScanLedger::untouched(world.schedule(), now),
                    |held| held.ledger,
                )
                .charges;
            let team = if side == 0 { Team::Radiant } else { Team::Dire };
            out.shop_stock_left[side] = world
                .shop_stock
                .iter()
                .filter(|entry| entry.team == team)
                .map(|entry| u32::from(entry.left))
                .sum();
        }

        out.seats.clear();
        for seat in &world.seats {
            let hero = seat.unit;
            let alive = hero.is_some_and(|entity| world.alive(entity));
            let pos = hero
                .and_then(|entity| world.transform.get(entity))
                .map(|transform| transform.pos);
            let hp = hero
                .and_then(|entity| world.health.get(entity))
                .map_or(Fixed::ZERO, |health| health.hp);
            let max_hp = hero
                .and_then(|entity| world.stats.get(entity))
                .map_or(Fixed::from_raw(1), |stats| stats.max_hp);
            let mana = hero
                .and_then(|entity| world.mana.get(entity))
                .map_or(Fixed::ZERO, |mana| mana.mana);
            let max_mana = hero
                .and_then(|entity| world.stats.get(entity))
                .map_or(Fixed::from_raw(1), |stats| stats.max_mana);
            let borrowed_hp = hero.map_or(Fixed::ZERO, |entity| world.unholy_borrowed_hp(entity));
            let borrowed_max_hp =
                hero.map_or(Fixed::ZERO, |entity| world.unholy_max_hp_loan(entity));
            let mut abilities = [None; 8];
            if let Some(book) = hero.and_then(|entity| world.abilities.get(entity)) {
                for (dst, slot) in abilities.iter_mut().zip(book.slots.iter()) {
                    *dst = Some(PrivilegedAbility {
                        level: slot.level,
                        cooldown: slot.cooldown,
                    });
                }
            }
            let mut bag_items = [None; 9];
            let mut town_portal = None;
            let mut has_neutral_item = false;
            if let Some(inv) = hero.and_then(|entity| world.inventory.get(entity)) {
                for (dst, stack) in bag_items.iter_mut().zip(inv.slots.iter()) {
                    *dst = stack.as_ref().map(|held| PrivilegedItem {
                        id: held.id,
                        cooldown: held.cooldown,
                    });
                }
                if let Some(Some(tp)) = &inv.town_portal {
                    town_portal = Some(PrivilegedItem {
                        id: tp.id,
                        cooldown: tp.cooldown,
                    });
                }
                has_neutral_item = inv.neutral.is_some();
            }
            let mut stash_items = [None; 6];
            for (dst, stack) in stash_items.iter_mut().zip(seat.stash.slots.iter()) {
                *dst = stack.as_ref().map(|held| PrivilegedItem {
                    id: held.id,
                    cooldown: held.cooldown,
                });
            }
            let item_slot_active = core::array::from_fn(|slot| {
                hero.is_some_and(|entity| world.item_slot_active(entity, slot))
            });
            let neutral_item_active = hero.is_some_and(|entity| world.neutral_item_active(entity));
            out.seats.push(PrivilegedSeat {
                slot: seat.slot,
                team: seat.team,
                hero: seat.hero,
                unit: hero.map(crate::game::wire_id),
                pos,
                alive,
                dead: seat.dead(),
                respawn_left: seat.respawn_left,
                hp,
                max_hp,
                mana,
                max_mana,
                borrowed_hp,
                borrowed_max_hp,
                level: seat.level,
                xp: seat.xp,
                gold: seat.gold,
                earned_gold: seat.net_worth,
                owned_net_worth: i64::from(world.owned_net_worth(seat)),
                kills: seat.kills,
                deaths: seat.deaths,
                assists: seat.assists,
                last_hits: seat.last_hits,
                denies: seat.denies,
                abandoned: seat.abandoned,
                buyback_ready_at: seat.buyback.ready_at,
                buyback_respawn_penalty: seat.buyback.respawn_penalty,
                stash_count: seat.stash.slots.iter().flatten().count() as u8,
                courier_alive: seat.courier.is_some() && seat.courier_left == 0,
                courier_respawn_left: seat.courier_left,
                teleport_live: seat.teleport.is_some_and(|tp| tp.live),
                upgrades: seat.upgrades,
                abilities,
                bag_items,
                stash_items,
                town_portal,
                has_neutral_item,
                item_slot_active,
                neutral_item_active,
            });
        }

        out.fountains = [None, None];
        out.standing_structures = 0;
        out.objectives.clear();
        for (entity, &kind) in world.kind.iter() {
            if kind == UnitKind::Fountain
                && let Some(side) = world
                    .team
                    .get(entity)
                    .copied()
                    .and_then(dotaoss_core::side_index)
                && let Some(transform) = world.transform.get(entity)
            {
                out.fountains[side] = Some(transform.pos);
            }
            if matches!(kind, UnitKind::Tower | UnitKind::Barracks) && world.alive(entity) {
                out.standing_structures = out.standing_structures.saturating_add(1);
            }
            if !matches!(
                kind,
                UnitKind::Tower
                    | UnitKind::Barracks
                    | UnitKind::Ancient
                    | UnitKind::Roshan
                    | UnitKind::Tormentor
                    | UnitKind::Watcher
                    | UnitKind::Outpost
                    | UnitKind::LotusPool
                    | UnitKind::TwinGate
                    | UnitKind::Shrine
                    | UnitKind::Banner
            ) {
                continue;
            }
            let team = world.team.get(entity).copied().unwrap_or(Team::Neutral);
            let pos = world
                .transform
                .get(entity)
                .map_or(Vec2::ZERO, |transform| transform.pos);
            let hp = world
                .health
                .get(entity)
                .map_or(Fixed::ZERO, |health| health.hp);
            let max_hp = world
                .stats
                .get(entity)
                .map_or(Fixed::from_raw(1), |stats| stats.max_hp);
            let (
                mut backdoor_protection,
                mut fortified,
                mut capture_guard,
                mut lit_for,
                mut lamp_off,
                mut shrine_ready,
                mut twin_gate_active,
            ) = (false, false, false, None, false, false, false);
            if let Some(mods) = world.modifiers.get(entity) {
                for held in mods.iter() {
                    match held.kind {
                        ModifierKind::BackdoorProtection => backdoor_protection = true,
                        ModifierKind::Fortified => fortified = true,
                        ModifierKind::CaptureGuard => capture_guard = true,
                        ModifierKind::VisionGrant { side, .. } if lit_for.is_none() => {
                            lit_for = Some(side);
                        }
                        ModifierKind::LampOff => lamp_off = true,
                        ModifierKind::ShrineReady => shrine_ready = true,
                        ModifierKind::TwinGateActive => twin_gate_active = true,
                        _ => {}
                    }
                }
            }
            let gathering = world.zone.get(entity).and_then(|zone| {
                let side = zone.side?;
                (zone.ticks > 0).then_some(GatheringView {
                    side,
                    progress: Ticks::new(zone.progress),
                    ticks: Ticks::new(zone.ticks),
                })
            });
            out.objectives.push(PrivilegedObjective {
                kind,
                team,
                pos,
                hp,
                max_hp,
                alive: world.alive(entity),
                lane: world.lane.get(entity).map(|lane| lane.0),
                tier: world.tier.get(entity).map(|tier| tier.0),
                ranged_barracks: world.rax.get(entity).is_some_and(|rax| rax.ranged),
                invulnerable: world
                    .stats
                    .get(entity)
                    .is_some_and(|stats| stats.invulnerable),
                backdoor_protection,
                fortified,
                capture_guard,
                lit_for,
                lamp_off,
                shrine_ready,
                twin_gate_active,
                lotuses: world.pool.get(entity).map_or(0, |pool| pool.lotuses),
                gathering,
            });
        }

        out.runes.clear();
        for (entity, rune) in world.rune.iter() {
            let pos = world
                .transform
                .get(entity)
                .map_or(Vec2::ZERO, |transform| transform.pos);
            out.runes.push((pos, rune.kind));
        }

        out.lairs.clear();
        for lair in &world.lairs {
            out.lairs.push(PrivilegedBossClock {
                home: lair.home,
                alive: lair.unit.is_some(),
                respawn_at: lair.respawn_at,
                falls: lair.falls,
            });
        }
        out.tormentor =
            world
                .objectives
                .has(ObjectiveKind::Tormentor)
                .then_some(PrivilegedBossClock {
                    home: world.tormentor.home,
                    alive: world.tormentor.unit.is_some(),
                    respawn_at: world.tormentor.respawn_at,
                    falls: world.tormentor.falls,
                });
    }

    /// Applies an atomically validated batch of privileged setup cheats without leaving the match
    /// in cheat mode, advances one trusted tick so purchases combine and state settles, and
    /// records the setup tick onto the replay tape when recording is active.
    ///
    /// Cheat targets use authoritative wire [`EntityId`]s directly. When the match is cheat-free,
    /// persistent cheat switches (`Wtf`, `AllVision`, `CreepSpawning`, `Invulnerable`,
    /// `DemoTowers`, `DemoCreeps`) are rejected with [`RejectReason::NoCheats`].
    ///
    /// On rejection, leaves world state, tick, and cheat flags completely unchanged.
    pub fn apply_setup_cheats(
        &mut self,
        cheats: &[(SlotId, Cheat)],
    ) -> Result<(), SetupCheatError> {
        if self.machine.victor().is_some() {
            return Err(SetupCheatError::MatchOver);
        }
        if let Some(limit) = self.tick_limit
            && self.tick() >= limit
        {
            return Err(SetupCheatError::TickLimit {
                tick: self.tick(),
                limit,
            });
        }
        if self.machine.pause().is_some() {
            return Err(SetupCheatError::Paused);
        }
        let before = self.tick();
        self.machine.apply_setup_cheats(cheats)?;
        self.record_tick(before, Vec::new());
        Ok(())
    }

    /// Applies a single privileged cheat for `seat` without advancing the simulation tick and
    /// without enabling match-level cheats. Returns whether the cheat was accepted and applied.
    ///
    /// When the match is cheat-free, persistent cheat switches are refused.
    pub fn apply_privileged_cheat(&mut self, seat: usize, cheat: Cheat) -> bool {
        if self.machine.victor().is_some() {
            return false;
        }
        let Some(slot) = self.seats.get(seat).copied() else {
            return false;
        };
        let world = self
            .machine
            .world
            .as_deref_mut()
            .expect("LocalMatch always has a spawned world");
        if !world.cheats && Match::is_persistent_cheat_switch(cheat) {
            return false;
        }
        let Some(hero) = world
            .seats
            .iter()
            .find(|held| held.slot == slot)
            .and_then(|held| held.unit)
        else {
            return false;
        };
        let prev_cheats = world.cheats;
        world.cheats = true;
        let allowed = world.check_cheat(slot, Some(hero), &cheat).is_ok();
        if allowed {
            world.cheat(slot, Some(hero), cheat, &mut Vec::new());
        }
        world.cheats = prev_cheats;
        if allowed {
            self.machine.invalidate_projections();
        }
        allowed
    }

    /// Grants `amount` of earned gold to `seat` (updating both purse and earned net worth)
    /// without advancing the simulation tick or enabling match-level cheats.
    pub fn grant_earned_gold(&mut self, seat: usize, amount: CheatGold) -> bool {
        let Some(slot) = self.seats.get(seat).copied() else {
            return false;
        };
        let world = self
            .machine
            .world
            .as_deref_mut()
            .expect("LocalMatch always has a spawned world");
        let Some(seat_idx) = world.seats.iter().position(|held| held.slot == slot) else {
            return false;
        };
        let hero = world.seats[seat_idx].unit;
        let cheat = Cheat::Gold { amount };
        let prev_cheats = world.cheats;
        world.cheats = true;
        let allowed = world.check_cheat(slot, hero, &cheat).is_ok();
        if allowed {
            world.cheat(slot, hero, cheat, &mut Vec::new());
            world.seats[seat_idx].net_worth =
                world.seats[seat_idx].net_worth.saturating_add(amount.get());
        }
        world.cheats = prev_cheats;
        if allowed {
            self.machine.invalidate_projections();
        }
        allowed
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
        self.machine.handle_of_wire(team, world_id)
    }

    /// Authoritative wire [`dotaoss_proto::EntityId`] named by `seat`'s projected `handle`,
    /// while that entity still stands.
    pub fn wire_named(
        &self,
        seat: usize,
        handle: dotaoss_proto::EntityId,
    ) -> Option<dotaoss_proto::EntityId> {
        let team = *self.teams.get(seat)?;
        self.machine.wire_named(team, handle)
    }

    fn seat_hero(&self, seat: usize) -> Option<crate::game::Entity> {
        let slot = *self.seats.get(seat)?;
        self.machine
            .world
            .as_deref()?
            .seats
            .iter()
            .find(|held| held.slot == slot)
            .and_then(|held| held.unit)
    }

    #[cfg(any(test, feature = "unstable", feature = "test-support"))]
    fn seat_handle_of(&self, seat: usize, entity: Entity) -> Option<dotaoss_proto::EntityId> {
        let team = *self.teams.get(seat)?;
        self.machine
            .handle_of_wire(team, crate::game::wire_id(entity))
    }

    #[cfg(any(test, feature = "unstable", feature = "test-support"))]
    fn seat_entity_named(&self, seat: usize, handle: dotaoss_proto::EntityId) -> Option<Entity> {
        let team = *self.teams.get(seat)?;
        self.machine.entity_named(team, handle)
    }

    /// The world, for an external test or unstable harness to read.
    #[cfg(any(feature = "unstable", feature = "test-support"))]
    pub fn world(&self) -> &World {
        self.machine.world()
    }

    /// The world, for an external test or unstable harness to arrange before the next step.
    #[cfg(any(feature = "unstable", feature = "test-support"))]
    pub fn world_mut(&mut self) -> &mut World {
        self.machine.world_mut()
    }

    /// The hero a seat plays, while it stands.
    #[cfg(any(feature = "unstable", feature = "test-support"))]
    pub fn hero_of(&self, seat: usize) -> Option<Entity> {
        self.seat_hero(seat)
    }

    /// The handle a seat's connection knows an entity by, once the seat was told of it.
    #[cfg(any(feature = "unstable", feature = "test-support"))]
    pub fn handle_of(&self, seat: usize, entity: Entity) -> Option<dotaoss_proto::EntityId> {
        self.seat_handle_of(seat, entity)
    }

    /// The entity a seat's connection names by `handle`, while that name still holds.
    #[cfg(any(feature = "unstable", feature = "test-support"))]
    pub fn entity_named(&self, seat: usize, handle: dotaoss_proto::EntityId) -> Option<Entity> {
        self.seat_entity_named(seat, handle)
    }

    #[cfg(all(test, not(any(feature = "unstable", feature = "test-support"))))]
    pub(crate) fn world(&self) -> &World {
        self.machine
            .world
            .as_deref()
            .expect("LocalMatch always has a spawned world")
    }

    #[cfg(all(test, not(any(feature = "unstable", feature = "test-support"))))]
    pub(crate) fn world_mut(&mut self) -> &mut World {
        self.machine
            .world
            .as_deref_mut()
            .expect("LocalMatch always has a spawned world")
    }

    #[cfg(all(test, not(any(feature = "unstable", feature = "test-support"))))]
    pub(crate) fn hero_of(&self, seat: usize) -> Option<Entity> {
        self.seat_hero(seat)
    }

    #[cfg(all(test, not(any(feature = "unstable", feature = "test-support"))))]
    pub(crate) fn handle_of(&self, seat: usize, entity: Entity) -> Option<dotaoss_proto::EntityId> {
        self.seat_handle_of(seat, entity)
    }

    #[cfg(all(test, not(any(feature = "unstable", feature = "test-support"))))]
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
        self.machine.invalidate_projections();
        let mut streams = self
            .seats
            .iter()
            .map(|_| Vec::with_capacity(3))
            .collect::<Vec<_>>();
        self.publish(&mut streams, false);
        wire_streams(streams)
    }

    /// Keeps the finished tick for the replay from [`Match::record`], matching the server's tape.
    fn record_tick(&mut self, before: u32, workshop: Vec<WorkshopCastabilityView>) {
        let tick = self.tick();
        let Some(tape) = self.tape.as_mut() else {
            return;
        };
        let orders = self.machine.last_taken_orders();
        if tick != before || !orders.is_empty() {
            tape.push(ReplayRecord::Orders {
                tick: Tick::new(tick),
                orders: orders.to_vec(),
            });
        }
        if tick != before {
            let rec = self.machine.record();
            if !rec.side_facts.is_empty() {
                tape.push(ReplayRecord::SideFacts(rec.side_facts.clone()));
            }
            tape.push(ReplayRecord::Msg(ServerMsg::Spectate(Box::new(
                FullRecord {
                    tick: Tick::new(tick),
                    view: rec.view.clone(),
                    events: rec.events.clone(),
                },
            ))));
            tape.extend(
                workshop
                    .into_iter()
                    .map(|view| ReplayRecord::Msg(ServerMsg::WorkshopCastability(view))),
            );
        }
        if let Some(outcome) = self.machine.outcome() {
            tape.push(ReplayRecord::Msg(ServerMsg::MatchOver {
                winner: outcome.winner.expect("outcome carries a winner"),
                stats: outcome.stats,
            }));
        }
    }

    /// Appends the finished tick. Every seat of a side is told the same view and events,
    /// projected once through [`Match::project_side`] in that side's names.
    fn publish(
        &mut self,
        streams: &mut [Vec<LocalMessage>],
        with_events: bool,
    ) -> Vec<WorkshopCastabilityView> {
        for (slot, team) in self.seats.iter().zip(&mut self.teams) {
            if let Some(actual) = self.machine.seat_team(*slot) {
                *team = actual;
            }
        }
        let tick = Tick::new(self.tick());
        let mut told = [None, None, None];
        let mut recorded = Vec::new();
        for (stream, &team) in streams.iter_mut().zip(&self.teams) {
            let side = Side::from_team(team);
            let slot = side.map_or(2, Side::index);
            let (record, workshop) = told[slot].get_or_insert_with(|| match side {
                Some(side) => {
                    let recycled = core::mem::take(&mut self.snapshots[side.index()]);
                    if with_events {
                        self.machine.replace_side_view(side, recycled);
                        let (side_rec, bot_cast, raw_cast) = self.machine.project_side(side, true);
                        let events = side_rec.events.clone();
                        let workshop = bot_cast.cloned().map(ServerMsg::WorkshopCastability);
                        if self.tape.is_some()
                            && let Some(raw) = raw_cast
                        {
                            recorded.push(raw.clone());
                        }
                        let view = self.machine.take_side_view(side);
                        (
                            Arc::new(SideRecord::new(tick, team, view, events, Vec::new())),
                            workshop,
                        )
                    } else {
                        let (view, bot_cast) = self.machine.project_side_view_only(side, recycled);
                        (
                            Arc::new(SideRecord::new(tick, team, view, Vec::new(), Vec::new())),
                            bot_cast.map(ServerMsg::WorkshopCastability),
                        )
                    }
                }
                None => {
                    let (view, events) = self.machine.project_other_team(team, with_events);
                    (
                        Arc::new(SideRecord::new(tick, team, view, events, Vec::new())),
                        None,
                    )
                }
            });
            if let Some(workshop) = workshop {
                stream.push(LocalMessage::wire(workshop.clone()));
            }
            stream.push(LocalMessage::Tick(Arc::clone(record)));
        }
        self.publish_over(streams);
        recorded
    }

    fn publish_over(&self, streams: &mut [Vec<LocalMessage>]) {
        if let Some(outcome) = self.machine.outcome() {
            let over = ServerMsg::MatchOver {
                winner: outcome.winner.expect("outcome carries a winner"),
                stats: outcome.stats,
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

    fn first_snapshot(streams: &[Vec<LocalMessage>]) -> &Arc<SideRecord> {
        seat_record(&streams[0])
    }

    fn seat_record(stream: &[LocalMessage]) -> &Arc<SideRecord> {
        stream
            .iter()
            .find_map(|message| match message {
                LocalMessage::Tick(record) => Some(record),
                _ => None,
            })
            .expect("seat has a tick record")
    }

    fn seat_snapshot(stream: &[LocalMessage]) -> &WorldView {
        &seat_record(stream).view
    }

    fn recycle_view(game: &mut LocalMatch, view: WorldView) {
        let team = view.viewer.unwrap_or(Team::Radiant);
        game.recycle_snapshots(vec![vec![LocalMessage::Tick(Arc::new(SideRecord::new(
            view.tick,
            team,
            view,
            Vec::new(),
            Vec::new(),
        )))]]);
    }

    #[test]
    fn repeated_oversized_and_full_recycles_leave_the_projection_pool_bounded() {
        use dotaoss_proto::limits::MAX_VIEW_UNITS;

        let cfg = crate::game::tests::support::config();
        let (mut game, _) = LocalMatch::new_shared(&cfg, &[], false).unwrap();
        let mut unit = game.world().view_full().units.remove(0);
        unit.open_queue_mut().push(Order::Move {
            target: dotaoss_proto::NavTarget::None,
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
                *count = game.machine.pooled_units();
            }

            assert!(
                counts.iter().all(|&count| count <= MAX_VIEW_UNITS),
                "projection scratch grew across recycles of size {size}: {counts:?}",
            );
        }
    }

    /// A view is told a hero of six abilities where it told one of five before: the list doubles.
    #[test]
    fn recycling_keeps_a_list_that_grew_within_its_limit_from_any_capacity() {
        for limit in [2, dotaoss_proto::limits::MAX_ABILITY_SLOTS, 100] {
            for start in 0..limit {
                let mut list: Vec<u32> = Vec::with_capacity(start);
                for grown in 1..=limit {
                    list.push(0);
                    assert!(
                        crate::game::recyclable_buffer(&list, limit),
                        "{grown} of {limit} from {start}: {}",
                        list.capacity()
                    );
                }
            }
        }
    }

    #[test]
    fn recycling_rejects_excess_capacity_and_neutral_views() {
        use dotaoss_proto::limits::{MAX_HIDDEN_ABILITIES, MAX_QUEUED_ORDERS, MAX_VIEW_UNITS};

        let cfg = crate::game::tests::support::config();
        let (mut game, _) = LocalMatch::new_shared(&cfg, &[], false).unwrap();
        let full = game.world().view_full();
        let sample_ability = full
            .units
            .iter()
            .find_map(|u| u.abilities.first().copied())
            .expect("hero ability");
        let base_unit = full.units[0].clone();
        let mut queue_unit = base_unit.clone();
        queue_unit.set_queue(Vec::with_capacity(2 * MAX_QUEUED_ORDERS + 1));
        let mut hidden_cap_unit = base_unit.clone();
        hidden_cap_unit.set_hidden_abilities(Vec::with_capacity(2 * MAX_HIDDEN_ABILITIES + 1));
        let mut hidden_len_unit = base_unit;
        hidden_len_unit.set_hidden_abilities(vec![sample_ability; MAX_HIDDEN_ABILITIES + 8]);
        for (viewer, units) in [
            (Team::Radiant, Vec::with_capacity(2 * MAX_VIEW_UNITS + 1)),
            (Team::Radiant, vec![queue_unit]),
            (Team::Radiant, vec![hidden_cap_unit]),
            (Team::Radiant, vec![hidden_len_unit]),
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
            SkippedTick, Vec2,
        };

        let mut view = game.world().view_full();
        let hidden = view
            .units
            .iter()
            .find_map(|u| u.abilities.first().copied())
            .expect("hero ability");
        let item = crate::game::ItemStack::bought(ItemId::CIRCLET, SlotId::of::<0>(), 0).unwrap();
        let item = crate::game::item_view(&item, dotaoss_core::rules::NOMINAL_BP, &[], 0);
        view.tick = Tick::new(u32::MAX);
        view.viewer = Some(viewer);
        view.units.extend_from_within(..);
        for unit in &mut view.units {
            unit.set_hidden_abilities(vec![hidden]);
            unit.set_queue(vec![Order::Move {
                target: dotaoss_proto::NavTarget::Unit(unit.id),
            }]);
            unit.effects = vec![EffectView {
                effective_controls: 0,
                id: EffectId::DARK_ASCENSION,
                ticks_left: Some(dotaoss_proto::Ticks::new(7)),
                stacks: Some(9),
                caster: Some(unit.id),
                inflictor: None,
                ticks_total: Some(dotaoss_proto::Ticks::new(7)),
            }];
            unit.items = vec![Some(item)];
        }
        for player in &mut view.players {
            player.set_stash(Some(vec![Some(item)]));
        }
        view.players.extend_from_within(..);
        view.clock = Some(ClockShift {
            game: dotaoss_proto::Ticks::new(7),
            day: dotaoss_proto::Ticks::new(19),
        });
        view.cheats = Some(CheatSwitches {
            all_vision: true,
            creeps: true,
            free_spells: true,
            towers: true,
        });
        view.pause = Some(PauseView {
            paused_by: Some(SlotId::of::<0>()),
            resume_countdown: dotaoss_proto::Ticks::new(3),
            unpause_lock: dotaoss_proto::Ticks::new(5),
        });
        view.predicted_power_rune = Some(Vec2::from_ints(17, 31));
        view.skipped_ticks = vec![SkippedTick {
            tick: Tick::new(7),
            events: Vec::new(),
        }];
        view.order_delays = vec![OrderDelayView {
            slot: SlotId::of::<0>(),
            ticks: dotaoss_proto::Ticks::new(9),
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
        let full = fresh.world().view_full();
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
                Tick::new(u32::MAX),
                "poison was rejected"
            );

            let a = recycled.step_shared(&orders, &[]).unwrap();
            let b = fresh.step_shared(&orders, &[]).unwrap();
            for (seat, (actual, expected)) in a.streams.iter().zip(&b.streams).enumerate() {
                let actual = dotaoss_proto::encode_frame_to_vec(seat_snapshot(actual)).unwrap();
                let expected = dotaoss_proto::encode_frame_to_vec(seat_snapshot(expected)).unwrap();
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
        let units = published.view.units.as_ptr();
        assert!(!published.view.units.is_empty());
        let released = Arc::downgrade(published);
        game.recycle_snapshots(step.streams);
        assert!(released.upgrade().is_none());

        let step = game.step_shared(&orders, &[]).unwrap();
        assert_eq!(first_snapshot(&step.streams).view.units.as_ptr(), units);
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
        let purchase = crate::game::Command::unit(
            SlotId::of::<0>(),
            None,
            Order::Buy {
                item: ItemId::CIRCLET,
            },
            dotaoss_proto::QueueMode::Now,
            42,
        );
        let gold = game.world().seats[0].gold;
        let seen = game.tick();
        game.machine
            .give_and_advance_for_test(purchase.clone(), seen);
        assert!(game.machine.last_refused().is_empty());
        assert!(
            game.world().seats[0].gold < gold,
            "the purchase was applied"
        );
        assert_eq!(game.machine.last_taken_orders().len(), 1);
        // An applied batch remains on tape if recording finds the world already complete.
        let tick = game.tick();
        game.world_mut().winner = Some(Team::Neutral);
        assert!(game.world_mut().step().is_empty());
        assert_eq!(game.tick(), tick);
        game.record_tick(tick, Vec::new());
        let records = game.take_records();
        assert!(
            matches!(
                records.as_slice(),
                [ReplayRecord::Orders { tick: at, orders }, ReplayRecord::Msg(ServerMsg::MatchOver { .. })]
                    if *at == Tick::new(tick)
                        && orders == &vec![purchase.try_told().expect("HUD slot fits")]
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
                tick: Tick::new(game.tick()),
                images: vec![(wire_id(image), wire_id(template))],
                enemy_bars: Vec::new(),
            }),
            "the image names the hero it is of, not the hero that controls it"
        );
        assert!(
            matches!(
                &records[facts + 1],
                ReplayRecord::Msg(ServerMsg::Spectate(rec)) if rec.tick == Tick::new(game.tick())
            ),
            "the facts of a tick come right before its snapshot"
        );
    }

    #[test]
    fn seat_no_auto_attack_suppresses_idle_and_hold_without_disarm_and_allows_explicit_attack() {
        use dotaoss_proto::{Cheat, HeroId, Pick, StatusFlags, Vec2};

        let picks = vec![
            Pick {
                slot: SlotId::of::<0>(),
                team: Team::Radiant,
                hero: HeroId::SVEN,
            },
            Pick {
                slot: SlotId::of::<1>(),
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
        let tp = |seq: u32, seen: Tick, at: Vec2| {
            OutgoingOrder::cheat(seq, None, Cheat::Teleport { at }, seen)
        };
        let seen = Tick::new(game.tick());
        game.step(&[&[tp(1, seen, p0)], &[tp(1, seen, p1)]])
            .expect("teleport");
        let hold = |seq: u32, seen: Tick| {
            OutgoingOrder::unit(
                seq,
                None,
                Order::Attack {
                    target: dotaoss_proto::AttackTarget::None,
                },
                seen,
                dotaoss_proto::QueueMode::Now,
            )
        };
        let seen = Tick::new(game.tick());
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
        let seen = Tick::new(game.tick());
        let atk = OutgoingOrder::unit(
            3,
            None,
            Order::Attack {
                target: dotaoss_proto::AttackTarget::Unit(sniper_handle),
            },
            seen,
            dotaoss_proto::QueueMode::Now,
        );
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
        assert_eq!(seen, Tick::new(1));

        let mismatch = game.step_shared(&[], &[]);
        assert!(matches!(
            mismatch,
            Err(LocalError::OrderCount {
                expected: 1,
                got: 0
            })
        ));

        let buy = OutgoingOrder::unit(
            1,
            None,
            Order::Buy {
                item: ItemId::CIRCLET,
            },
            seen,
            dotaoss_proto::QueueMode::Now,
        );
        let step = game
            .step_shared(&[std::slice::from_ref(&buy)], &[])
            .expect("step with order");
        assert_eq!(seat_snapshot(&step.streams[0]).tick, Tick::new(2));
        assert!(step.streams[0].iter().any(|msg| matches!(
            msg,
            LocalMessage::Tick(record)
                if record.events.iter().any(|ev| matches!(
                    ev,
                    dotaoss_proto::EventKind::ItemBought {
                        slot,
                        item: ItemId::CIRCLET
                    } if *slot == SlotId::of::<0>()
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
        let ServerMsg::Tick(record) = &told[0][0] else {
            panic!("a restated tick opens with the atomic tick record");
        };
        assert_eq!(record.view.tick, Tick::new(tick));
        let gold = record
            .view
            .players
            .iter()
            .find(|p| p.slot.index() == 0)
            .and_then(|p| p.gold());
        assert_eq!(gold, Some(4321));
        assert!(record.events.is_empty());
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
                    slot: SlotId::of::<0>(),
                    team: Team::Radiant,
                    hero: HeroId::SHADOW_FIEND,
                },
                Pick {
                    slot: SlotId::of::<1>(),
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
                        ServerMsg::Tick(rec) => Some(&rec.view),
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
        use dotaoss_proto::{Cheat, HeroId, Pick, RulePreset, TickMode, UnitActionPhase, Vec2};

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
                        slot: SlotId::of::<0>(),
                        team: Team::Radiant,
                        hero: HeroId::SHADOW_FIEND,
                    },
                    Pick {
                        slot: SlotId::of::<1>(),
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
                world.cheat(SlotId::of::<0>(), None, Cheat::StartGame, &mut Vec::new());
                world.cheat(
                    SlotId::of::<0>(),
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
                        SlotId::new(index as u8).expect("slot fits"),
                        Some(hero),
                        Cheat::Teleport { at: position },
                        &mut Vec::new(),
                    );
                }
            }
            let _ = local.step(&[&[], &[]]).expect("step");
            let neutral_handle = local.handle_of(actor, neutral).expect("actor sees neutral");
            let seen = Tick::new(local.tick());
            let stop = OutgoingOrder::unit(
                1,
                None,
                Order::Move {
                    target: dotaoss_proto::NavTarget::None,
                },
                seen,
                dotaoss_proto::QueueMode::Now,
            );
            let attack = OutgoingOrder::unit(
                1,
                None,
                Order::Attack {
                    target: dotaoss_proto::AttackTarget::Unit(neutral_handle),
                },
                seen,
                dotaoss_proto::QueueMode::Now,
            );
            {
                let world = local.world_mut();
                world.cheat(
                    SlotId::of::<0>(),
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
                    ServerMsg::Tick(rec) => Some(&rec.view),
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
                .action_phase()
                .expect("visible phase");
            assert_eq!(phase.phase, UnitActionPhase::AttackWindup);
            assert_eq!(phase.elapsed, dotaoss_proto::Ticks::ZERO);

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

    #[test]
    fn apply_setup_cheats_is_atomic_respects_bounds_and_records_contiguous_ticks() {
        let mut cfg = crate::game::tests::support::config();
        cfg.cheats = false;
        let (mut game, _) = LocalMatch::new_recorded(&cfg, &[]).expect("recorded local match");
        let slot0 = game.seat_slot(0).expect("slot 0");
        let recorded_ticks = |game: &mut LocalMatch| -> Vec<u32> {
            game.take_records()
                .into_iter()
                .filter_map(|rec| match rec {
                    ReplayRecord::Msg(ServerMsg::Spectate(full)) => Some(full.tick.index()),
                    _ => None,
                })
                .collect()
        };
        assert_eq!(recorded_ticks(&mut game), vec![1]);

        // 1. Rejected batch leaves gold, tick, hash, and recording tape completely untouched.
        let gold_before = game.world().seats[0].gold;
        let hash_before = game.hash();
        let tick_before = game.tick();
        let bad_target = EntityId::new(u32::MAX, 1);
        let err = game.apply_setup_cheats(&[
            (
                slot0,
                Cheat::Gold {
                    amount: CheatGold::of::<5000>(),
                },
            ),
            (
                slot0,
                Cheat::Destroy {
                    target: dotaoss_proto::Target::Unit(bad_target),
                },
            ),
        ]);
        assert!(matches!(
            err,
            Err(SetupCheatError::Rejected { index: 1, .. })
        ));
        assert_eq!(game.world().seats[0].gold, gold_before);
        assert_eq!(game.hash(), hash_before);
        assert_eq!(game.tick(), tick_before);
        assert!(!game.world().cheats);
        assert!(recorded_ticks(&mut game).is_empty());

        // 2. Duplicate Destroy inside one batch rolls back cleanly on index 1.
        let tower = game
            .full_view()
            .units
            .iter()
            .find(|u| u.kind == UnitKind::Tower)
            .expect("a tower")
            .id;
        let dup_err = game.apply_setup_cheats(&[
            (
                slot0,
                Cheat::Destroy {
                    target: dotaoss_proto::Target::Unit(tower),
                },
            ),
            (
                slot0,
                Cheat::Destroy {
                    target: dotaoss_proto::Target::Unit(tower),
                },
            ),
        ]);
        assert!(matches!(
            dup_err,
            Err(SetupCheatError::Rejected { index: 1, .. })
        ));
        assert!(
            game.unit_alive(tower),
            "tower stays alive on rejected batch"
        );
        assert_eq!(game.hash(), hash_before);

        // 3. Persistent switches are rejected on a cheat-free match.
        for switch in [
            Cheat::Wtf { on: true },
            Cheat::AllVision { on: true },
            Cheat::CreepSpawning { on: false },
            Cheat::Invulnerable { on: true },
            Cheat::DemoTowers { on: false },
            Cheat::DemoCreeps { on: false },
        ] {
            assert_eq!(
                game.apply_setup_cheats(&[(slot0, switch)]),
                Err(SetupCheatError::Rejected {
                    index: 0,
                    reason: RejectReason::NoCheats,
                })
            );
            assert!(!game.apply_privileged_cheat(0, switch));
        }
        assert!(!game.world().wtf);
        assert!(!game.world().all_vision);
        assert!(!game.world().creeps_halted);
        assert!(!game.world().seats[0].invulnerable);

        // 4. Paused match refuses apply_setup_cheats without advancing.
        game.match_action(slot0, dotaoss_proto::MatchAction::DebugPause)
            .expect("debug pause");
        assert_eq!(
            game.apply_setup_cheats(&[(
                slot0,
                Cheat::Gold {
                    amount: CheatGold::of::<100>(),
                },
            )]),
            Err(SetupCheatError::Paused)
        );
        assert_eq!(game.tick(), tick_before);
        game.resume_debug_pause();

        // 5. Stepping + valid apply_setup_cheats + stepping yields contiguous recorded ticks [1, 2, 3, 4].
        let _ = game.step(&[&[]]).expect("tick 2");
        let t2 = recorded_ticks(&mut game);
        assert_eq!(t2, vec![2]);
        game.apply_setup_cheats(&[(
            slot0,
            Cheat::Gold {
                amount: CheatGold::of::<250>(),
            },
        )])
        .expect("setup tick 3");
        let t3 = recorded_ticks(&mut game);
        assert_eq!(t3, vec![3]);
        assert_eq!(game.world().seats[0].gold, gold_before + 250);
        let _ = game.step(&[&[]]).expect("tick 4");
        let t4 = recorded_ticks(&mut game);
        assert_eq!(t4, vec![4]);

        // 6. Tick limit refuses further apply_setup_cheats.
        let mut limited = game.with_tick_limit(Some(4));
        assert_eq!(
            limited.apply_setup_cheats(&[(
                slot0,
                Cheat::Gold {
                    amount: CheatGold::of::<100>(),
                },
            )]),
            Err(SetupCheatError::TickLimit { tick: 4, limit: 4 })
        );
        assert_eq!(limited.tick(), 4);
    }
}
