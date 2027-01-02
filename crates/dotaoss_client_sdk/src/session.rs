//! The client's picture of a match, kept from the messages of one stream.
//!
//! A [`ClientSession`] is a reducer: its state is a function of the match
//! description, its options and the messages it was given, in order. It has
//! no clock, no randomness and no I/O; it never sends. Orders and
//! acknowledgements are returned for the caller to transmit, and a client's
//! own state rides along through an [`Observer`].

mod submit;
pub use submit::{IssueError, MAX_SEEN_LAG, ReadySeat, SubmitError};
#[cfg(test)]
mod contracts;
mod error;
#[cfg(test)]
#[cfg(feature = "replay")]
mod replay;
mod validate;

use std::collections::VecDeque;
use std::sync::Arc;

use dotaoss_core::{MapDef, map_of};
use dotaoss_proto::{
    AbortReason, Body, EntityId, EventKind, FullRecord, Heard, HeroId, LobbySlot, MAX_SEATS,
    MatchInfo, MatchStats, NeutralEquipmentView, NeutralOfferView, OrderFate, OutgoingOrder,
    PlayerView, RejectReason, Role, ScanView, SeatIdentity, ServerMsg, SideRecord, SlotId, Team,
    Tick, TickMode, Ticks, UnitKind, UnitView, WorkshopCastabilityView, WorldView,
};

pub use dotaoss_core::admission::neutral_as_item;
pub use error::{IngestError, SessionError};
pub use validate::validate_snapshot;
pub(crate) use validate::{
    lobby as validate_lobby, match_stats_bounds as validate_match_stats_bounds,
    seat_identity_before_start as validate_seat_identity_before_start,
    slot_in_bounds as validate_slot_in_bounds,
};

use crate::chat::{Hearer, heard_fits};
use crate::limits::{MAX_MESSAGES_WITHOUT_SNAPSHOT, MAX_RECENT_EVENTS};
use crate::lobby::{Seated, check_match};
use crate::match_static::{MatchStatic, seat_team};
use crate::observer::{EventSource, Observer};
use crate::orders::{IssuedOrder, OrderLedger};
use dotaoss_core::admission::{Facts, PendingOrders, UnknownReason, Verdict, admit};

/// One event retained with its game tick.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObservedEvent {
    pub tick: Tick,
    pub kind: EventKind,
}

/// The seat whose own bodies are replaced when they respawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Owner {
    pub slot: SlotId,
    pub team: Team,
}

impl Owner {
    pub fn owns_courier(self, unit: &UnitView) -> bool {
        unit.kind == UnitKind::Courier && unit.team == self.team && unit.owner == Some(self.slot)
    }
}

pub use validate::position_deltas as validate_position_deltas;

/// When a session hands out the acknowledgement a lockstep server waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AckPolicy {
    /// A client that decides its orders per tick: [`ClientSession::end_turn`]
    /// returns the tick to acknowledge once it has decided.
    AfterTurn,
    /// An interactive client: the tick's own ingest result carries it.
    OnTick,
    /// A caller that drives the match itself and acknowledges nothing.
    Never,
}

/// Ticks a unit out of view stays tracked by default: sixteen seconds at the
/// usual rate, long enough to name what just left the view.
pub const DEFAULT_FORGET_AFTER_TICKS: u32 = 480;

/// How a session is set up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SessionOptions {
    pub ack: AckPolicy,
    /// Ticks an unseen unit stays tracked.
    pub forget_after_ticks: u32,
}

impl Default for SessionOptions {
    /// A bot's: it acknowledges each tick once it has decided on it.
    fn default() -> Self {
        SessionOptions {
            ack: AckPolicy::AfterTurn,
            forget_after_ticks: DEFAULT_FORGET_AFTER_TICKS,
        }
    }
}

/// What one message did to a session.
#[derive(Clone, Debug, PartialEq)]
pub enum Ingested {
    /// The match started: a [`Seat`](crate::Seat) built its session. A
    /// spectator has no slot, and sees as [`ClientSession::team`] tells.
    Started { slot: Option<SlotId>, team: Team },
    /// A message that is not part of the match's state: the welcome, the
    /// lobby, the orders told to a spectator, a departure, a line of chat
    /// that fits the hearer ([`heard_fits`](crate::heard_fits)), a refused
    /// line.
    Passed(Box<ServerMsg>),
    /// A line of chat that could not have been said to this hearer: dropped,
    /// never fatal, since chat is not the match.
    Unheard,
    /// The server refused an order; the session rolled it back.
    Rejected { seq: u32, reason: RejectReason },
    /// An atomic simulation tick (world view + events) was folded.
    Tick {
        tick: Tick,
        /// The seat's hero fell, or stood up again: what was ordered of its
        /// last body is gone.
        body_changed: bool,
        /// The tick to acknowledge now, under [`AckPolicy::OnTick`].
        ack: Option<Tick>,
    },
    /// A same-tick pause state update arrived while the simulation tick was frozen.
    Paused {
        tick: Tick,
        pause: Option<dotaoss_proto::PauseView>,
    },
    /// The match is over; a neutral winner is a draw.
    Over { winner: Team, stats: MatchStats },
    /// The match was ended from outside before it was played out
    /// ([`ServerMsg::MatchAborted`]): nobody won. No numbers when it had not begun.
    Aborted {
        reason: AbortReason,
        stats: Option<MatchStats>,
    },
    /// A fresh connection picked the match up again (see
    /// [`Seat`](crate::Seat)): the orders that stood are given again, for the
    /// caller to send, since the old connection may have lost them.
    Resumed { resend: Vec<OutgoingOrder> },
}

/// Where a seat's stream stands across atomic tick frames.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct StreamState {
    without_snapshot: usize,
    /// The tick not yet handed out for acknowledgement.
    unacked: Option<Tick>,
    /// Live-order Workshop castability staged for the immediately following tick frame.
    pending_workshop: Option<WorkshopCastabilityView>,
    workshop_castability: Vec<(EntityId, dotaoss_proto::WorkshopCastability)>,
}

/// The terminal fact received for this local session; no simulation state is inferred.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionEnd {
    Completed,
    Aborted,
}

/// A team tick record checked once against the match terms before fanout to its seats.
#[derive(Clone, Debug)]
pub struct SharedTeamView {
    statics: Arc<MatchStatic>,
    team: Team,
    record: Arc<SideRecord>,
}

impl SharedTeamView {
    /// Validates an authoritative team tick record for sessions that share this match descriptor.
    pub fn new(statics: &Arc<MatchStatic>, record: Arc<SideRecord>) -> Result<Self, SessionError> {
        let team = match (record.team, record.view.viewer) {
            (team @ (Team::Radiant | Team::Dire), Some(viewer)) if viewer == team => team,
            _ => {
                return Err(SessionError::Stream(
                    "a shared view requires a playable team",
                ));
            }
        };
        if record.tick != record.view.tick {
            return Err(SessionError::Stream(
                "side record tick disagrees with its view tick",
            ));
        }
        let expect = validate::Expect {
            statics,
            owner: None,
            hero: None,
            current_tick: None,
            last_event_tick: None,
        };
        validate::snapshot(&expect, &record.view)?;
        validate::events(record.tick, &record.events, None)?;
        Ok(Self {
            statics: Arc::clone(statics),
            team,
            record,
        })
    }

    /// The team entitled to this projection.
    pub const fn team(&self) -> Team {
        self.team
    }

    /// The tick of the projection.
    pub fn tick(&self) -> Tick {
        self.record.tick
    }

    /// The validated atomic side record.
    pub const fn record(&self) -> &Arc<SideRecord> {
        &self.record
    }
}

/// The state of one client's match.
#[derive(Clone, Debug, PartialEq)]
pub struct ClientSession {
    statics: Arc<MatchStatic>,
    options: SessionOptions,
    owner: Option<Owner>,
    /// The hero the seat must play, when it must play one.
    hero: Option<HeroId>,
    current: Option<Arc<SideRecord>>,
    previous: Option<Arc<SideRecord>>,
    recent_events: VecDeque<ObservedEvent>,
    recent_team_lines: VecDeque<Heard>,
    last_event_tick: Option<Tick>,
    skipped_ticks: u32,
    ledger: OrderLedger,
    pending: PendingOrders,
    /// Unconfirmed orders captured from the previous connection when rebinding for reconnect,
    /// settled authoritatively by [`ServerMsg::Resumed`].
    prior_pending: Vec<dotaoss_core::admission::PendingOrder>,
    pending_learning: Option<u32>,
    stream: StreamState,
    ended: Option<SessionEnd>,
    seat_identities: [Option<SeatIdentity>; MAX_SEATS],
}

impl ClientSession {
    /// The session of one seat's own stream, held to the server's rules for
    /// it: the viewer is the seat's side, ticks are atomic [`SideRecord`] frames,
    /// and the match does not end mid-stream. With a `hero`, the seat must play it.
    pub fn seat(
        statics: Arc<MatchStatic>,
        slot: SlotId,
        hero: Option<HeroId>,
        options: SessionOptions,
    ) -> Result<Self, SessionError> {
        let owner = Owner {
            slot,
            team: seat_team(&statics, slot, hero)?,
        };
        Ok(Self::folding(statics, Some(owner), hero, options))
    }

    /// The session of a stream any viewer may watch, who may change over it
    /// (a spectator's eyes, a replay), accepting both [`ServerMsg::Tick`] and
    /// [`ServerMsg::Spectate`] atomic frames.
    pub fn spectator(statics: Arc<MatchStatic>, options: SessionOptions) -> Self {
        Self::folding(statics, None, None, options)
    }

    /// The session of the seat a welcome assigned, after checking the match
    /// start against the welcome and the seat's pick.
    pub fn start(
        seated: &Seated,
        info: &MatchInfo,
        options: SessionOptions,
    ) -> Result<Self, SessionError> {
        check_match(seated, info)?;
        let mut session = Self::seat(MatchStatic::new(info)?, seated.slot, seated.hero, options)?;
        assert!(
            session.bind_connection(seated.player),
            "fresh session has no prior connection"
        );
        Ok(session)
    }

    fn folding(
        statics: Arc<MatchStatic>,
        owner: Option<Owner>,
        hero: Option<HeroId>,
        options: SessionOptions,
    ) -> Self {
        Self {
            statics,
            options,
            owner,
            hero,
            current: None,
            previous: None,
            recent_events: VecDeque::with_capacity(MAX_RECENT_EVENTS),
            recent_team_lines: VecDeque::new(),
            last_event_tick: None,
            skipped_ticks: 0,
            ledger: OrderLedger::default(),
            pending: PendingOrders::default(),
            prior_pending: Vec::new(),
            pending_learning: None,
            stream: StreamState::default(),
            ended: None,
            seat_identities: [const { None }; MAX_SEATS],
        }
    }

    /// Rebinds this session to a reconnected peer's connection identity, stashing any in-flight
    /// orders from the previous connection until [`ServerMsg::Resumed`] settles them. Returns
    /// `true` when the connection changed.
    #[must_use]
    pub fn bind_connection(&mut self, player: dotaoss_proto::PlayerId) -> bool {
        let carried: Vec<_> = self.pending.iter().cloned().collect();
        if self.pending.bind_connection(player) {
            if !carried.is_empty() {
                self.prior_pending = carried;
            }
            self.pending_learning = None;
            true
        } else {
            false
        }
    }

    /// The options this session was created with.
    #[inline]
    pub const fn options(&self) -> SessionOptions {
        self.options
    }

    #[cfg(test)]
    pub(crate) fn confirmed_sequence(&self) -> u32 {
        self.pending.confirmed_through()
    }

    /// Folds one server message in.
    pub fn ingest<O: Observer>(
        &mut self,
        msg: ServerMsg,
        obs: &mut O,
    ) -> Result<Ingested, IngestError<O::Error>> {
        self.check_not_ended()?;
        self.count_message(&msg)?;
        match msg {
            ServerMsg::Heard(heard) => Ok(self.ingest_heard(heard)),
            ServerMsg::Compressed(_) => Err(SessionError::Stream(
                "a compressed part reached the session: the transport did not unpack it",
            )
            .into()),
            ServerMsg::Tick(record) => self.ingest_tick(*record, obs),
            ServerMsg::Spectate(record) => self.ingest_spectate(*record, obs),
            ServerMsg::Resumed {
                committed,
                fates,
                baseline,
            } => self.ingest_resumed(committed, fates, *baseline, obs),
            ServerMsg::WorkshopCastability(ref view) => {
                self.ingest_workshop_castability(view)?;
                Ok(Ingested::Passed(Box::new(msg)))
            }
            ServerMsg::OrderRejected { seq, reason } => Ok(self.ingest_rejection(seq, reason)),
            ServerMsg::MatchOver { winner, stats } => {
                self.finish_match(SessionEnd::Completed, Some(&stats))?;
                Ok(Ingested::Over { winner, stats })
            }
            ServerMsg::MatchAborted { reason, stats } => {
                self.finish_match(SessionEnd::Aborted, stats.as_ref())?;
                Ok(Ingested::Aborted { reason, stats })
            }
            ServerMsg::MatchStart { .. } => {
                Err(SessionError::Stream("server sent repeated MatchStart").into())
            }
            ServerMsg::Refused { reason } => Err(SessionError::Refused(reason).into()),
            ServerMsg::LobbyState {
                ref slots,
                ref heroes,
                ref pick,
                ..
            } => {
                validate::lobby(slots, heroes, pick)?;
                self.sync_lobby_identities(slots);
                Ok(Ingested::Passed(Box::new(msg)))
            }
            ServerMsg::SeatIdentity(ref identity) => {
                validate::seat_identity(&self.statics, identity)?;
                self.record_seat_identity(identity.clone());
                Ok(Ingested::Passed(Box::new(msg)))
            }
            ServerMsg::ParticipantLeft { slot, .. } => {
                if let Some(slot) = slot {
                    validate::roster_slot(&self.statics, slot)?;
                    if let Some(entry) = self.seat_identities.get_mut(usize::from(slot.index())) {
                        *entry = None;
                    }
                }
                Ok(Ingested::Passed(Box::new(msg)))
            }
            other @ (ServerMsg::Welcome { .. }
            | ServerMsg::Orders { .. }
            | ServerMsg::SayRefused { .. }
            | ServerMsg::Echo { .. }
            | ServerMsg::OrderReceived { .. }
            | ServerMsg::TimeLimitNear { .. }
            | ServerMsg::Ping) => Ok(Ingested::Passed(Box::new(other))),
        }
    }

    fn ingest_workshop_castability(
        &mut self,
        observation: &WorkshopCastabilityView,
    ) -> Result<(), SessionError> {
        if observation.units.len() > dotaoss_proto::limits::MAX_VIEW_UNITS
            || !observation
                .units
                .windows(2)
                .all(|pair| pair[0].0 < pair[1].0)
        {
            return Err(SessionError::Stream("invalid Workshop castability rows"));
        }
        // Replay order: WorkshopCastability(T) arrives immediately after Tick(T) / Spectate(T).
        // Whole-map spectators and full-map replay playback never consume per-side Workshop
        // castability; ignore it before comparing ticks (including older replay keyframes).
        if self.owner.is_none() && self.current().is_some_and(|view| view.viewer.is_none()) {
            return Ok(());
        }
        if let Some(view) = self.current()
            && view.tick == observation.tick
        {
            if self.stream.pending_workshop.is_some() {
                return Err(SessionError::Stream(
                    "Workshop castability arrived while an earlier one was still pending",
                ));
            }
            let Some(team) = view.viewer else {
                return Ok(());
            };
            if observation.team != team {
                return Err(SessionError::Stream(
                    "Workshop castability does not match the side snapshot",
                ));
            }
            if !self.stream.workshop_castability.is_empty()
                || observation
                    .units
                    .iter()
                    .any(|(id, _)| view.unit(*id).is_none_or(|unit| unit.team == team))
            {
                return Err(SessionError::Stream("invalid Workshop castability rows"));
            }
            self.stream
                .workshop_castability
                .clone_from(&observation.units);
            return Ok(());
        }
        // Live wire order: WorkshopCastability(T) arrives immediately before Tick(T).
        if self
            .current()
            .is_none_or(|view| observation.tick > view.tick)
        {
            if self.stream.pending_workshop.is_some() {
                return Err(SessionError::Stream(
                    "duplicate pending Workshop castability",
                ));
            }
            self.stream.pending_workshop = Some(observation.clone());
            return Ok(());
        }
        Err(SessionError::Stream(
            "Workshop castability does not match the side snapshot",
        ))
    }

    fn validate_pending_workshop(&self, view: &WorldView) -> Result<(), SessionError> {
        let Some(pending) = &self.stream.pending_workshop else {
            return Ok(());
        };
        if pending.tick != view.tick {
            return Err(SessionError::Stream(
                "Workshop castability does not match the incoming side tick",
            ));
        }
        let Some(team) = view.viewer else {
            return Ok(());
        };
        if pending.team != team {
            return Err(SessionError::Stream(
                "Workshop castability does not match the incoming side tick",
            ));
        }
        if pending
            .units
            .iter()
            .any(|(id, _)| view.unit(*id).is_none_or(|unit| unit.team == team))
        {
            return Err(SessionError::Stream("invalid Workshop castability rows"));
        }
        Ok(())
    }

    /// Readiness disclosed alongside the current snapshot, in entity-handle order.
    pub fn workshop_castability(&self) -> &[(EntityId, dotaoss_proto::WorkshopCastability)] {
        &self.stream.workshop_castability
    }

    fn finish_match(
        &mut self,
        end: SessionEnd,
        stats: Option<&MatchStats>,
    ) -> Result<(), SessionError> {
        if self.strict() && self.stream.pending_workshop.is_some() {
            return Err(SessionError::Stream(
                "server ended the match after unpaired Workshop castability",
            ));
        }
        if let Some(stats) = stats {
            validate::match_stats(&self.statics, stats)?;
        }
        self.ended = Some(end);
        Ok(())
    }

    /// Passes a line of chat on when this stream's hearer could have been
    /// told it.
    /// Up to 32 pings and calls that this seat heard, oldest first.
    pub fn recent_team_lines(&self) -> impl DoubleEndedIterator<Item = &Heard> {
        self.recent_team_lines.iter()
    }

    fn ingest_heard(&mut self, heard: Heard) -> Ingested {
        let seats: Vec<(SlotId, Team)> = self
            .statics
            .roster()
            .iter()
            .map(|pick| (pick.slot, pick.team))
            .collect();
        let hearer = Hearer {
            seated: self.owner.is_some(),
            side: self.viewer(),
            seats: &seats,
            tick: Some(self.current.as_ref().map_or(Tick::ZERO, |rec| rec.tick)),
        };
        if !heard_fits(&heard, hearer) {
            return Ingested::Unheard;
        }
        if self.owner.is_some() && matches!(heard.line.body, Body::Ping(_) | Body::Call(_)) {
            if self.recent_team_lines.len() == 32 {
                self.recent_team_lines.pop_front();
            }
            self.recent_team_lines.push_back(heard.clone());
        }
        Ingested::Passed(Box::new(ServerMsg::Heard(heard)))
    }

    /// Applies an authoritative reconnect handoff ([`ServerMsg::Resumed`]): validates and folds
    /// `baseline`, settles orders through `committed` and explicit `fates`, and returns only
    /// uncommitted orders for retransmission on the new connection.
    pub fn ingest_resumed<O: Observer>(
        &mut self,
        committed: u32,
        fates: Vec<OrderFate>,
        baseline: SideRecord,
        obs: &mut O,
    ) -> Result<Ingested, IngestError<O::Error>> {
        self.ingest_resumed_checked(committed, fates, baseline, obs, |_, _| Ok(()))
    }

    /// Like [`Self::ingest_resumed`], running `extra_check(&view, viewer_changed)` after
    /// core snapshot validation and before mutating the session.
    pub fn ingest_resumed_checked<O: Observer>(
        &mut self,
        committed: u32,
        fates: Vec<OrderFate>,
        baseline: SideRecord,
        obs: &mut O,
        extra_check: impl FnOnce(&WorldView, bool) -> Result<(), SessionError>,
    ) -> Result<Ingested, IngestError<O::Error>> {
        self.check_not_ended()?;
        let Some(owner) = self.owner else {
            return Err(SessionError::Stream("spectator received Resumed").into());
        };
        crate::match_static::check_limit(
            "ServerMsg::Resumed.fates",
            fates.len(),
            dotaoss_proto::limits::MAX_RESUMED_FATES,
        )?;
        if baseline.tick != baseline.view.tick {
            return Err(
                SessionError::Stream("Resumed baseline tick disagrees with its view tick").into(),
            );
        }
        if baseline.team != owner.team || baseline.view.viewer != Some(owner.team) {
            return Err(SessionError::WrongViewer(baseline.view.viewer, owner.team).into());
        }
        if let Some(current_tick) = self.tick() {
            if baseline.tick < current_tick {
                return Err(SessionError::SnapshotTick {
                    incoming: baseline.tick,
                    current: current_tick,
                }
                .into());
            }
            if baseline.tick == current_tick {
                let mut expect = self.expectations();
                expect.current_tick = None;
                validate::snapshot(&expect, &baseline.view)?;
                if let Some(prev) = self.current() {
                    validate::position_deltas(
                        prev.units.iter().map(|u| (u.id, u.pos)),
                        &baseline.view,
                    )?;
                }
                extra_check(&baseline.view, false)?;
                self.stream = StreamState::default();
                self.current = Some(Arc::new(baseline));
            } else {
                let saved_stream = core::mem::take(&mut self.stream);
                if let Err(err) =
                    self.ingest_shared_tick_checked(Arc::new(baseline), obs, extra_check)
                {
                    self.stream = saved_stream;
                    return Err(err);
                }
            }
        } else {
            let saved_stream = core::mem::take(&mut self.stream);
            if let Err(err) = self.ingest_shared_tick_checked(Arc::new(baseline), obs, extra_check)
            {
                self.stream = saved_stream;
                return Err(err);
            }
        }
        let prior = core::mem::take(&mut self.prior_pending);
        // Adopt the server's committed sequence floor so a restarted/fresh session starts at
        // `committed + 1` and never collides with prior-connection sequence numbers.
        self.ledger.adopt_min_seq(committed);
        // Apply rejection fates only to sequences that this session actually issued.
        for fate in &fates {
            if fate.rejected.is_some() && prior.iter().any(|entry| entry.seq == fate.seq) {
                self.ledger.reject(fate.seq);
            }
        }
        let seen = self.tick().ok_or(SessionError::NoSnapshot)?;
        let mut resend = Vec::new();
        for entry in prior {
            if entry.seq <= committed || fates.iter().any(|f| f.seq == entry.seq) {
                continue;
            }
            let issued = IssuedOrder::from(entry.order);
            if matches!(issued, IssuedOrder::Unit { .. })
                && !crate::orders::body_alive(self, issued.unit_selector())
            {
                continue;
            }
            let mut sent = self
                .prepare(&issued, seen)
                .ok_or(SessionError::SequenceExhausted)?;
            // Preserve the original ability-bar layout epoch observed when the order was created
            // so a shifted contextual bar after reconnect is rejected instead of misfiring.
            sent.layout = entry.layout;
            self.commit(sent.seq, sent.seen, sent.layout, issued)
                .map_err(|_| SessionError::SequenceExhausted)?;
            resend.push(sent);
        }
        Ok(Ingested::Resumed { resend })
    }

    /// Picks the match up again on a fresh connection: the stream starts
    /// over at the next snapshot, whatever tick it brings (the ticks between
    /// are not told), and the standing orders of the seat's bodies are given
    /// again with new numbers, for the caller to send. A one-shot order the
    /// old connection may have lost is not: given twice it would act twice.
    pub fn resume(&mut self) -> Result<Vec<OutgoingOrder>, SessionError> {
        self.stream = StreamState::default();
        if self.owner.is_none() || self.current.is_none() {
            return Ok(Vec::new());
        }
        let live: Vec<IssuedOrder> = self
            .ledger
            .standing_orders()
            .into_iter()
            .filter(|order| crate::orders::body_alive(self, order.unit_selector()))
            .collect();
        let seen = self.tick().ok_or(SessionError::NoSnapshot)?;
        live.into_iter()
            .map(|order| {
                let sent = self
                    .prepare(&order, seen)
                    .ok_or(SessionError::SequenceExhausted)?;
                self.commit(sent.seq, sent.seen, sent.layout, order)
                    .map_err(|_| SessionError::SequenceExhausted)?;
                Ok(sent)
            })
            .collect()
    }

    /// Last announced public identity for `seat` (from `ServerMsg::SeatIdentity` or
    /// `ServerMsg::LobbyState`), if known.
    pub fn seat_identity(&self, seat: SlotId) -> Option<&SeatIdentity> {
        self.seat_identities
            .get(usize::from(seat.index()))
            .and_then(Option::as_ref)
    }

    pub(crate) fn record_seat_identity(&mut self, identity: SeatIdentity) {
        if let Some(entry) = self
            .seat_identities
            .get_mut(usize::from(identity.slot.index()))
        {
            *entry = Some(identity);
        }
    }

    fn sync_lobby_identities(&mut self, slots: &[LobbySlot]) {
        for slot in slots {
            if self.statics.pick(slot.slot).is_none() {
                continue;
            }
            let Some(entry) = self.seat_identities.get_mut(usize::from(slot.slot.index())) else {
                continue;
            };
            if slot.name.is_empty() {
                *entry = None;
                continue;
            }
            let bot = slot.role == Some(Role::Bot);
            let version = entry
                .as_ref()
                .filter(|prev| prev.name == slot.name && prev.bot == bot)
                .and_then(|prev| prev.version.clone());
            *entry = Some(SeatIdentity {
                slot: slot.slot,
                name: slot.name.clone(),
                bot,
                version,
            });
        }
    }

    /// Clears team-scoped caches when the snapshot's viewer changes (spectator eyes or replay POV).
    fn reset_viewer_caches(&mut self) {
        self.recent_events.clear();
        self.recent_team_lines.clear();
    }

    /// Folds one atomic team tick record in, moving it into the session.
    pub fn ingest_tick<O: Observer>(
        &mut self,
        record: SideRecord,
        obs: &mut O,
    ) -> Result<Ingested, IngestError<O::Error>> {
        self.ingest_shared_tick(Arc::new(record), obs)
    }

    /// Folds an atomic full-map spectator tick record in (spectators and replays only).
    pub fn ingest_spectate<O: Observer>(
        &mut self,
        record: FullRecord,
        obs: &mut O,
    ) -> Result<Ingested, IngestError<O::Error>> {
        self.ingest_spectate_checked(record, obs, |_, _| Ok(()))
    }

    /// Like [`Self::ingest_spectate`], running `extra_check(&view, viewer_changed)` after
    /// core snapshot validation and before mutating the session.
    pub fn ingest_spectate_checked<O: Observer>(
        &mut self,
        record: FullRecord,
        obs: &mut O,
        extra_check: impl FnOnce(&WorldView, bool) -> Result<(), SessionError>,
    ) -> Result<Ingested, IngestError<O::Error>> {
        self.check_not_ended()?;
        if self.strict() {
            return Err(SessionError::Stream("seated session received full-map Spectate").into());
        }
        if record.tick != record.view.tick {
            return Err(
                SessionError::Stream("Spectate record tick disagrees with its view tick").into(),
            );
        }
        if record.view.viewer.is_some() {
            return Err(
                SessionError::Stream("Spectate record must carry an omniscient view").into(),
            );
        }
        let wrapped = Arc::new(SideRecord::new(
            record.tick,
            Team::Neutral,
            record.view,
            record.events,
            Vec::new(),
        ));
        self.ingest_record_checked(wrapped, obs, extra_check)
    }

    /// Folds a shared [`Arc<SideRecord>`] tick in without deep-cloning when `O::MODIFIES_VIEW`
    /// is `false` (such as `()`).
    ///
    /// The fold runs in a fixed order:
    /// 1. Validates the incoming view and events (and any staged `WorkshopCastability`); when
    ///    `O::MODIFIES_VIEW` is `true`, calls [`Observer::prepare`] on a mutable copy and
    ///    re-validates reshaped bounds and sorting; when `false`, [`Observer::prepare`] is skipped
    ///    without cloning the [`Arc`].
    /// 2. Checks position deltas against the previous snapshot of the same viewer.
    /// 3. Calls [`Observer::before_snapshot`] while [`Self::current`] still holds the previous view.
    /// 4. Resets team-scoped caches if `viewer` changed, then calls [`Observer::on_events`]
    ///    (`EventSource::Skipped`) before folding each `skipped_ticks` batch.
    /// 5. Updates [`Self::current`] / [`Self::previous`], order ledger, pending settlements, and
    ///    acknowledgement state.
    /// 6. Calls [`Observer::after_snapshot`] with [`Self::current`] pointing to the new snapshot.
    /// 7. Calls [`Observer::on_events`] (`EventSource::Live`) and records the tick's live events.
    ///
    /// Same-tick pause updates while frozen update [`Self::current`] in place and return
    /// [`Ingested::Paused`] without advancing [`Self::previous`] or re-running event hooks.
    ///
    /// Any error leaves the session unchanged. The observer owns any side effects of its hooks.
    pub fn ingest_shared_tick<O: Observer>(
        &mut self,
        record: Arc<SideRecord>,
        obs: &mut O,
    ) -> Result<Ingested, IngestError<O::Error>> {
        self.ingest_shared_tick_checked(record, obs, |_, _| Ok(()))
    }

    /// Like [`Self::ingest_shared_tick`], running `extra_check(&view, viewer_changed)` after
    /// core snapshot validation and before mutating the session.
    pub fn ingest_shared_tick_checked<O: Observer>(
        &mut self,
        record: Arc<SideRecord>,
        obs: &mut O,
        extra_check: impl FnOnce(&WorldView, bool) -> Result<(), SessionError>,
    ) -> Result<Ingested, IngestError<O::Error>> {
        self.check_not_ended()?;
        if record.tick != record.view.tick {
            return Err(
                SessionError::Stream("side record tick disagrees with its view tick").into(),
            );
        }
        if !matches!(record.team, Team::Radiant | Team::Dire)
            || record.view.viewer != Some(record.team)
        {
            return Err(SessionError::Stream("Tick record must carry a playable team view").into());
        }
        self.ingest_record_checked(record, obs, extra_check)
    }

    fn ingest_record_checked<O: Observer>(
        &mut self,
        mut record: Arc<SideRecord>,
        obs: &mut O,
        extra_check: impl FnOnce(&WorldView, bool) -> Result<(), SessionError>,
    ) -> Result<Ingested, IngestError<O::Error>> {
        let is_pause_update = self.is_same_tick_pause_update(&record);
        let mut expect = self.expectations();
        if is_pause_update {
            expect.current_tick = None;
        }
        validate::snapshot(&expect, &record.view)?;
        if !is_pause_update {
            validate::events(record.tick, &record.events, self.last_event_tick)?;
            self.validate_pending_workshop(&record.view)?;
        }
        if O::MODIFIES_VIEW {
            let tick = record.tick;
            obs.prepare(&mut Arc::make_mut(&mut record).view)
                .map_err(IngestError::Observer)?;
            if record.view.tick != tick {
                return Err(SessionError::Stream("an observer changed the snapshot's tick").into());
            }
            validate::reshaped(&expect, &record.view)?;
            if !is_pause_update {
                self.validate_pending_workshop(&record.view)?;
            }
        }
        if is_pause_update {
            return self.apply_pause_update_checked(record, extra_check);
        }
        self.fold_validated_record_checked(record, obs, extra_check)
    }

    /// Folds an immutable in-process team tick record. The seat's stream and own-state checks
    /// still run, and private messages go through [`Self::ingest`] on that seat alone.
    ///
    /// This path runs no observer hooks. Use [`Self::ingest_tick`] for observer hooks.
    pub fn ingest_shared_team_view(
        &mut self,
        shared: &SharedTeamView,
    ) -> Result<Ingested, SessionError> {
        self.ingest_shared_team_view_checked(shared, |_, _| Ok(()))
    }

    /// Like [`Self::ingest_shared_team_view`], running `extra_check(&view, viewer_changed)` after
    /// core snapshot validation and before mutating the session.
    pub fn ingest_shared_team_view_checked(
        &mut self,
        shared: &SharedTeamView,
        extra_check: impl FnOnce(&WorldView, bool) -> Result<(), SessionError>,
    ) -> Result<Ingested, SessionError> {
        self.check_not_ended()?;
        if !Arc::ptr_eq(&self.statics, &shared.statics) {
            return Err(SessionError::Stream("shared view belongs to another match"));
        }
        let is_pause_update = self.is_same_tick_pause_update(&shared.record);
        let mut expect = self.expectations();
        if is_pause_update {
            expect.current_tick = None;
        }
        validate::shared_seat(&expect, &shared.record.view)?;
        if is_pause_update {
            return self
                .apply_pause_update_checked(Arc::clone(&shared.record), extra_check)
                .map_err(Into::into);
        }
        if let Some(previous) = self.last_event_tick
            && shared.record.tick <= previous
        {
            return Err(SessionError::EventTickNotIncreasing {
                incoming: shared.record.tick,
                previous,
            });
        }
        self.validate_pending_workshop(&shared.record.view)?;
        self.fold_validated_record_checked(Arc::clone(&shared.record), &mut (), extra_check)
            .map_err(Into::into)
    }

    fn is_same_tick_pause_update(&self, record: &SideRecord) -> bool {
        self.current.as_ref().is_some_and(|prev| {
            prev.tick == record.tick
                && record.view.skipped_ticks.is_empty()
                && record.events.is_empty()
                && self.stream.pending_workshop.is_none()
                && (record.view.pause.is_some() || prev.view.pause.is_some())
        })
    }

    fn apply_pause_update_checked<E>(
        &mut self,
        record: Arc<SideRecord>,
        extra_check: impl FnOnce(&WorldView, bool) -> Result<(), SessionError>,
    ) -> Result<Ingested, IngestError<E>> {
        let viewer_changed = self
            .current
            .as_ref()
            .is_some_and(|prev| prev.view.viewer != record.view.viewer);
        if !viewer_changed && let Some(prev) = self.current() {
            validate::position_deltas(prev.units.iter().map(|u| (u.id, u.pos)), &record.view)?;
        }
        extra_check(&record.view, viewer_changed)?;
        if viewer_changed {
            self.reset_viewer_caches();
            self.stream.workshop_castability.clear();
            self.previous = None;
        }
        self.stream.without_snapshot = 0;
        let tick = record.tick;
        let pause = record.view.pause;
        self.current = Some(record);
        Ok(Ingested::Paused { tick, pause })
    }

    fn check_not_ended(&self) -> Result<(), SessionError> {
        if self.ended.is_some() {
            return Err(SessionError::Stream(
                "server sent a message after the match ended",
            ));
        }
        Ok(())
    }

    fn fold_validated_record_checked<O: Observer>(
        &mut self,
        record: Arc<SideRecord>,
        obs: &mut O,
        extra_check: impl FnOnce(&WorldView, bool) -> Result<(), SessionError>,
    ) -> Result<Ingested, IngestError<O::Error>> {
        let viewer_changed = self
            .current
            .as_ref()
            .is_some_and(|prev| prev.view.viewer != record.view.viewer);
        if !viewer_changed && let Some(prev) = self.current() {
            validate::position_deltas(prev.units.iter().map(|u| (u.id, u.pos)), &record.view)?;
        }
        extra_check(&record.view, viewer_changed)?;
        obs.before_snapshot(self, &record.view)
            .map_err(IngestError::Observer)?;
        if O::OBSERVES_SNAPSHOT_FOLD || O::OBSERVES_EVENTS {
            let mut staged = self.clone();
            let result = staged.apply_validated_record(record, viewer_changed, obs)?;
            *self = staged;
            Ok(result)
        } else {
            self.apply_validated_record(record, viewer_changed, obs)
        }
    }

    fn apply_validated_record<O: Observer>(
        &mut self,
        record: Arc<SideRecord>,
        viewer_changed: bool,
        obs: &mut O,
    ) -> Result<Ingested, IngestError<O::Error>> {
        if self.statics.metadata().cheats
            && let Some(owner) = &mut self.owner
            && let Some(row) = record.view.player(owner.slot)
        {
            owner.team = row.team;
            self.hero = Some(row.hero);
        }
        if viewer_changed {
            self.reset_viewer_caches();
        }
        for skipped in &record.view.skipped_ticks {
            if O::OBSERVES_SNAPSHOT_FOLD {
                obs.on_events(self, skipped.tick, &skipped.events, EventSource::Skipped)
                    .map_err(IngestError::Observer)?;
            }
            self.record_events(skipped.tick, &skipped.events);
        }
        let res = self.finish_tick_fold(Arc::clone(&record));
        if O::OBSERVES_SNAPSHOT_FOLD {
            obs.after_snapshot(self).map_err(IngestError::Observer)?;
        }
        if O::OBSERVES_EVENTS {
            obs.on_events(self, record.tick, &record.events, EventSource::Live)
                .map_err(IngestError::Observer)?;
        }
        self.record_events(record.tick, &record.events);
        Ok(res)
    }

    fn finish_tick_fold(&mut self, record: Arc<SideRecord>) -> Ingested {
        self.stream.without_snapshot = 0;
        self.stream.workshop_castability.clear();
        if let Some(pending) = self.stream.pending_workshop.take()
            && record.view.viewer.is_some()
        {
            self.stream.workshop_castability = pending.units;
        }
        let body_before = self.own_body();
        let tick = record.tick;
        self.skipped_ticks = self
            .skipped_ticks
            .saturating_add(u32::try_from(record.view.skipped_ticks.len()).unwrap_or(u32::MAX));
        self.previous = self.current.replace(record);
        let hero_body = self.own_player().and_then(|player| player.unit);
        self.ledger.bind_hero(hero_body);
        self.pending.bind_hero(hero_body);
        let body_changed = self.owner.is_some() && body_before != self.own_body();
        if body_changed {
            self.ledger.clear(None);
        }
        let settled = self.current().and_then(|view| {
            view.order_delays
                .iter()
                .find(|d| Some(d.slot) == self.slot())
                .and_then(|d| d.settled)
        });
        let confirmed = self.pending.settle_snapshot(settled, tick);
        if self
            .pending_learning
            .is_some_and(|sequence| sequence <= confirmed)
        {
            self.pending_learning = None;
        }
        let ack = self.settle_stream(tick);
        Ingested::Tick {
            tick,
            body_changed,
            ack,
        }
    }

    /// Rolls back an order the server refused.
    pub fn ingest_rejection(&mut self, seq: u32, reason: RejectReason) -> Ingested {
        if self.pending_learning == Some(seq) {
            self.pending_learning = None;
        }
        self.pending.reject(seq);
        self.ledger.reject(seq);
        Ingested::Rejected { seq, reason }
    }

    /// Under [`AckPolicy::AfterTurn`], the tick to acknowledge now that the
    /// client has decided on it; nothing the second time.
    pub fn end_turn(&mut self) -> Option<Tick> {
        self.stream.unacked.take()
    }

    #[inline]
    fn strict(&self) -> bool {
        self.owner.is_some()
    }

    fn expectations(&self) -> validate::Expect<'_> {
        validate::Expect {
            statics: &self.statics,
            owner: self.owner,
            hero: self.hero,
            current_tick: self.current.as_ref().map(|rec| rec.tick),
            last_event_tick: self.last_event_tick,
        }
    }

    /// Counts a message against the bound on a stream without snapshots.
    fn count_message(&mut self, msg: &ServerMsg) -> Result<(), SessionError> {
        // Chat flows whatever the match does: a long pause full of it is no
        // broken stream.
        let chat = matches!(msg, ServerMsg::Heard(_) | ServerMsg::SayRefused { .. });
        if !self.strict()
            || chat
            || matches!(
                msg,
                ServerMsg::Tick(_)
                    | ServerMsg::Spectate(_)
                    | ServerMsg::Resumed { .. }
                    | ServerMsg::Ping
                    | ServerMsg::Echo { .. }
                    | ServerMsg::OrderReceived { .. }
            )
        {
            return Ok(());
        }
        self.stream.without_snapshot = self.stream.without_snapshot.saturating_add(1);
        if self.stream.without_snapshot > MAX_MESSAGES_WITHOUT_SNAPSHOT {
            return Err(SessionError::Stream(
                "server sent too many messages without a snapshot",
            ));
        }
        Ok(())
    }

    /// Notes the folded tick in the stream's state and answers the
    /// acknowledgement due now.
    fn settle_stream(&mut self, tick: Tick) -> Option<Tick> {
        let lockstep = self.statics.metadata().mode == TickMode::Lockstep;
        if self.owner.is_none() || !lockstep {
            return None;
        }
        match self.options.ack {
            AckPolicy::AfterTurn => {
                self.stream.unacked = Some(tick);
                None
            }
            AckPolicy::OnTick => Some(tick),
            AckPolicy::Never => None,
        }
    }

    /// Folds one tick's events into recent event history, its own or a skipped one's.
    fn record_events(&mut self, tick: Tick, events: &[EventKind]) {
        assert!(self.last_event_tick.is_none_or(|previous| previous < tick));
        for event in events {
            // What is restated every batch would crowd out what happened.
            if matches!(event, EventKind::AttackLaunched { .. }) {
                continue;
            }
            if self.recent_events.len() == MAX_RECENT_EVENTS {
                self.recent_events.pop_front();
            }
            self.recent_events.push_back(ObservedEvent {
                tick,
                kind: event.clone(),
            });
        }
        self.last_event_tick = Some(tick);
    }

    #[inline]
    /// The own hero's body as its orders know it: its handle, its deaths and
    /// whether it stands. A hero is one unit all match, so its body changes
    /// when it falls and when it stands up again.
    fn own_body(&self) -> Option<(EntityId, u16, bool)> {
        let player = self.own_player()?;
        Some((player.unit?, player.deaths, player.respawn_left.is_zero()))
    }
}

/// What the session reads out.
impl ClientSession {
    /// The match's immutable inputs.
    #[inline]
    pub fn statics(&self) -> &Arc<MatchStatic> {
        &self.statics
    }

    /// The seat the stream is for, if it is a seat's.
    #[inline]
    pub fn slot(&self) -> Option<SlotId> {
        self.owner.map(|owner| owner.slot)
    }

    /// The side the stream is seen from: a seat's own, or the side whose eyes
    /// a spectator watches through; [`Team::Neutral`] for one who sees all.
    #[inline]
    pub fn team(&self) -> Team {
        self.viewer().unwrap_or(Team::Neutral)
    }

    /// The side across the map from [`Self::team`].
    #[inline]
    pub fn enemy(&self) -> Team {
        self.team().enemy()
    }

    /// The map the match is played on.
    #[inline]
    pub fn map(&self) -> &'static MapDef {
        map_of(self.statics.metadata().map)
    }

    /// The side whose sight the stream is told; none for one who sees all.
    fn viewer(&self) -> Option<Team> {
        match self.owner {
            Some(owner) => Some(owner.team),
            None => self.current.as_ref()?.view.viewer,
        }
    }

    /// The observed end message, absent before one was received.
    #[inline]
    pub fn ended(&self) -> Option<SessionEnd> {
        self.ended
    }

    /// A side's Scan state from the current snapshot, if authorized for this stream.
    /// Opposing sides are withheld and yield `None`.
    pub fn scan(&self, team: Team) -> Option<&ScanView> {
        if self.viewer().is_some_and(|viewer| viewer != team) {
            return None;
        }
        self.current()?.scan(team)
    }

    /// Bounded in-flight orders issued by this seat and not yet settled or rejected.
    #[inline]
    pub fn pending_orders(&self) -> &PendingOrders {
        &self.pending
    }

    /// The latest match pause from the current snapshot.
    pub fn pause(&self) -> Option<dotaoss_proto::PauseView> {
        self.current().and_then(|view| view.pause)
    }

    /// The latest folded snapshot view.
    #[inline]
    pub fn current(&self) -> Option<&WorldView> {
        self.current.as_ref().map(|record| &record.view)
    }

    /// Shared handle to the latest folded atomic tick record.
    #[inline]
    pub fn current_arc(&self) -> Option<&Arc<SideRecord>> {
        self.current.as_ref()
    }

    /// The live events carried by the latest folded tick record.
    #[inline]
    pub fn current_events(&self) -> &[EventKind] {
        self.current
            .as_ref()
            .map_or(&[], |record| record.events.as_slice())
    }

    /// The snapshot view before the latest.
    #[inline]
    pub fn previous(&self) -> Option<&WorldView> {
        self.previous.as_ref().map(|record| &record.view)
    }

    /// Shared handle to the atomic tick record before the latest.
    #[inline]
    pub fn previous_arc(&self) -> Option<&Arc<SideRecord>> {
        self.previous.as_ref()
    }

    /// The tick of the latest snapshot, absent before the first one.
    pub fn tick(&self) -> Option<Tick> {
        self.current().map(|view| view.tick)
    }

    /// Own scoreboard row from the current snapshot.
    #[inline]
    pub fn own_player(&self) -> Option<&PlayerView> {
        self.current()?.player(self.slot()?)
    }

    /// Zero-allocation admission facts for the seat's current snapshot, including Scan,
    /// neutral-item crafting, and in-flight [`PendingOrders`].
    pub fn admission_facts(&self) -> Option<Facts<'_>> {
        let player = self.own_player()?;
        Some(
            Facts::new(
                self.current()?,
                player,
                self.map(),
                self.statics.metadata().rules,
                self.statics.catalogue(),
                self.statics.metadata().cheats,
            )
            .with_pending(&self.pending)
            .with_neutral_items(self.statics.metadata().neutral_items),
        )
    }

    /// Own live hero body from the current snapshot.
    #[inline]
    pub fn own_hero(&self) -> Option<&UnitView> {
        let id = self.own_player()?.unit?;
        self.current()?.unit(id)
    }

    /// Own currently visible courier.
    pub fn own_courier(&self) -> Option<&UnitView> {
        let owner = self.owner?;
        self.current()?
            .units
            .iter()
            .find(|unit| owner.owns_courier(unit))
    }

    /// Recent visible events in stream order.
    #[inline]
    pub fn recent_events(&self) -> &VecDeque<ObservedEvent> {
        &self.recent_events
    }

    /// Ticks the latest applied order of the seat took effect past the tick
    /// after the view it was given on, as the current snapshot tells.
    pub fn order_delay(&self) -> Option<Ticks> {
        let slot = self.slot()?;
        self.current()?
            .order_delays
            .iter()
            .find(|delay| delay.slot == slot)
            .map(|delay| delay.ticks)
    }

    /// The tick of the latest events folded in, a skipped tick's included.
    pub const fn last_event_tick(&self) -> Option<Tick> {
        self.last_event_tick
    }

    /// Ticks the server skipped for this client so far, too slow for every one.
    pub const fn skipped_ticks(&self) -> u32 {
        self.skipped_ticks
    }

    /// The orders standing after the server's answers.
    pub const fn ledger(&self) -> &OrderLedger {
        &self.ledger
    }

    /// Whether a live unit of the stream's own side stands in the target's
    /// terrain cell or one next to it: the conservative proof that a change
    /// of trees there is one the seat could see.
    pub fn observes_locally(&self, target: dotaoss_proto::Vec2) -> bool {
        let (Some(view), Some(team)) = (self.current(), self.viewer()) else {
            return false;
        };
        let Some(target_cell) = self.statics.cell_of(target) else {
            return false;
        };
        view.units.iter().any(|unit| {
            unit.team == team
                && unit.hp > 0
                && self.statics.cell_of(unit.pos).is_some_and(|cell| {
                    cell.0.abs_diff(target_cell.0) <= 1 && cell.1.abs_diff(target_cell.1) <= 1
                })
        })
    }

    /// A seat's private neutral crafting state (Madstone and current offer), if told on this
    /// stream (own side or full replay only; withheld from opponents and open spectators).
    pub fn neutral_crafting(&self, slot: SlotId) -> Option<&NeutralOfferView> {
        let player = self.current()?.player(slot)?;
        if self.viewer().is_some_and(|viewer| player.team != viewer) {
            return None;
        }
        player.neutral_offer()
    }

    /// This seat's private neutral crafting state, if seated and neutral items are enabled.
    pub fn my_neutral_crafting(&self) -> Option<&NeutralOfferView> {
        self.own_player()?.neutral_offer()
    }

    /// This seat's current Madstone balance, if known.
    pub fn my_madstone(&self) -> Option<u16> {
        self.my_neutral_crafting().map(|nc| nc.madstone)
    }

    /// This seat's current neutral crafting offer `(tier, artifacts, enchantments)`, while it can
    /// craft one of them: the server tells the options of an offer only then.
    pub fn my_neutral_offer(
        &self,
    ) -> Option<(
        u8,
        &[dotaoss_proto::ItemId],
        &[dotaoss_proto::NeutralEnchantmentView],
    )> {
        let nc = self.my_neutral_crafting()?;
        if nc.artifacts.is_empty() {
            return None;
        }
        Some((nc.offer_tier?, &nc.artifacts, &nc.enchantments))
    }

    /// Equipped neutral artifact of the seat's disclosed hero body or fallen kit.
    pub fn neutral_slot(&self, slot: SlotId) -> Option<NeutralEquipmentView> {
        neutral_in_view(self.current()?, slot)
    }

    /// This seat's equipped neutral artifact.
    pub fn my_neutral_slot(&self) -> Option<dotaoss_proto::NeutralEquipmentView> {
        self.neutral_slot(self.slot()?)
    }

    /// Item slot representation of a seat's equipped neutral artifact.
    pub fn neutral_item_view(&self, slot: SlotId) -> Option<dotaoss_proto::ItemView> {
        neutral_as_item(self.neutral_slot(slot)?, slot)
    }

    /// This seat's equipped neutral artifact as an item slot.
    pub fn my_neutral_item_view(&self) -> Option<dotaoss_proto::ItemView> {
        self.neutral_item_view(self.slot()?)
    }

    /// Whether a seat's neutral artifact toggle is active, when its runtime is disclosed.
    pub fn neutral_active(&self, slot: SlotId) -> Option<bool> {
        let equipment = self.neutral_slot(slot)?;
        equipment.mana_cost().map(|_| equipment.active())
    }

    /// Whether this seat may issue [`dotaoss_proto::Order::Use`] for [`dotaoss_proto::ItemSlot::NEUTRAL`] right now, using
    /// [`dotaoss_core::admission`].
    pub fn can_use_neutral(&self, target: dotaoss_proto::Target) -> Verdict {
        if !self.statics.metadata().neutral_items {
            return Verdict::Illegal(RejectReason::NeutralItemsDisabled);
        }
        let Some(facts) = self.admission_facts() else {
            return Verdict::Unknown(UnknownReason::HiddenState);
        };
        facts.check_use_neutral(None, target, dotaoss_proto::QueueMode::Now)
    }

    /// Whether the seat's offer and the current match clock permit this choice.
    pub fn can_craft_neutral(&self, artifact: u8, enchantment: u8) -> Verdict {
        if !self.statics.metadata().neutral_items {
            return Verdict::Illegal(RejectReason::NeutralItemsDisabled);
        }
        let Some(facts) = self.admission_facts() else {
            return Verdict::Unknown(UnknownReason::HiddenState);
        };
        let (Some(artifact), Some(enchantment)) = (
            dotaoss_proto::ArtifactIndex::new(artifact),
            dotaoss_proto::EnchantmentIndex::new(enchantment),
        ) else {
            return Verdict::Illegal(RejectReason::InvalidNeutralChoice);
        };
        admit(
            &facts,
            None,
            dotaoss_proto::Order::CraftNeutral {
                artifact,
                enchantment,
            },
            dotaoss_proto::QueueMode::Now,
        )
    }
}

fn neutral_in_view(view: &WorldView, slot: SlotId) -> Option<NeutralEquipmentView> {
    let player = view.player(slot)?;
    if let Some(id) = player.unit
        && let Some(unit) = view.unit(id)
    {
        return unit.neutral;
    }
    player.kit().and_then(|kit| kit.neutral)
}

#[cfg(any(test, feature = "test-support"))]
#[doc(hidden)]
pub mod test_fixtures {
    use dotaoss_proto::{
        Angle, Attributes, EntityId, EventKind, Fixed, GameSpan, HeroId, MapId, MatchInfo,
        ObjectiveSet, Pick, PlayerView, RuneSet, SideRecord, SlotId, StatusFlags, Team, Tick,
        TickMode, Ticks, UnitKind, UnitView, Vec2, WorldView,
    };

    pub fn side_record(view: WorldView) -> SideRecord {
        side_record_with_events(view, Vec::new())
    }

    pub fn side_record_with_events(view: WorldView, events: Vec<EventKind>) -> SideRecord {
        SideRecord::new(
            view.tick,
            view.viewer.unwrap_or(Team::Radiant),
            view,
            events,
            Vec::new(),
        )
    }

    pub fn test_match_info() -> MatchInfo {
        MatchInfo {
            match_id: 1,
            map: MapId(0),
            tick_rate: 30,
            mode: TickMode::Lockstep,
            picks: vec![Pick {
                slot: SlotId::of::<0>(),
                team: Team::Radiant,
                hero: HeroId::PUDGE,
            }],
            neutral_items: false,
            cheats: false,
            catalogue: dotaoss_core::Catalogue::FULL.items(),
            rules: dotaoss_proto::MatchRules {
                pregame_ticks: Ticks::ZERO,
                shop_range: 0,
                objectives: ObjectiveSet::NONE,
                runes: RuneSet::NONE,
                universal_shop: false,
                ..dotaoss_core::rules_for(MapId(0), dotaoss_proto::RulePreset::SoloMid)
            },
        }
    }

    pub fn unit_row(idx: u32, kind: UnitKind, hp: i32) -> UnitView {
        UnitView {
            activity: Default::default(),
            objective_ready: None,
            barriers: Vec::new(),
            id: EntityId::new(idx, 1),
            kind,
            team: Team::Radiant,
            pos: Vec2::from_ints(500, 500),
            facing: Angle::default(),
            hp,
            max_hp: 600,
            mana: 300,
            max_mana: 300,
            move_speed: Fixed::from_int(300),
            attack_damage: 50,
            attack_damage_min: 50,
            attack_damage_max: 50,
            hp_regen: Fixed::ZERO,
            mana_regen: Fixed::ZERO,
            attack_range: Fixed::from_int(150),
            attack_time: GameSpan::from_millis(1700),
            attack_point: GameSpan::from_millis(300),
            attack_speed: Fixed::from_int(100),
            armor: Fixed::ZERO,
            magic_resist: Fixed::ZERO,
            status_resist: Fixed::ZERO,
            evasion: Fixed::ZERO,
            collision: Fixed::from_int(24),
            bound: Fixed::from_int(24),
            statuses: StatusFlags::default(),
            attributes: Attributes::ZERO,
            primary: None,
            hero: (kind == UnitKind::Hero).then_some(HeroId::PUDGE),
            owner: Some(SlotId::of::<0>()),
            level: 1,
            look: 0,
            upgrades: dotaoss_proto::UnitUpgrades::default(),
            abilities: Vec::new(),
            items: Vec::new(),
            effects: Vec::new(),
            town_portal: None,
            neutral_creep: None,
            action: None,
            seen_by: None,
            hit_health: None,
            vision_grant: None,
            gathering: None,
            lit_for: None,
            forced: None,
            creep_tier: None,
            is_illusion: false,
            neutral: None,
            host: None,
            template: None,
            summoned_by: None,
            own: Some(dotaoss_proto::OwnUnitView {
                vision_radius: Fixed::from_int(1800),
                true_sight_radius: Fixed::ZERO,
                ..Default::default()
            }),
        }
    }

    pub fn view_at(tick: u32, units: Vec<UnitView>) -> WorldView {
        let hero_id = EntityId::new(1, 1);
        let tick = Tick::new(tick);
        WorldView {
            tick,
            viewer: Some(Team::Radiant),
            units,
            clock: dotaoss_proto::MatchClock {
                game: tick.index() as i32,
                paused: false,
                day: Ticks::new(tick.index()),
                light: None,
            },
            players: vec![PlayerView {
                slot: SlotId::of::<0>(),
                team: Team::Radiant,
                hero: HeroId::PUDGE,
                unit: Some(hero_id),
                level: 1,
                kills: 0,
                deaths: 0,
                assists: 0,
                respawn_left: Ticks::ZERO,
                seen_at: Some(tick),
                bought_back_at: None,
                abandoned: false,
                connected: true,
                own: Some(dotaoss_proto::OwnPlayerView {
                    gold: 600,
                    stash: Some(vec![None; 6]),
                    ..Default::default()
                }),
            }],
            ..Default::default()
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    pub(crate) use super::test_fixtures::{side_record, test_match_info, unit_row, view_at};
    use super::*;
    use dotaoss_proto::{
        EntityId, Fixed, FullRecord, Order, PauseView, SlotId, Team, UnitKind, Vec2, WorldView,
    };

    fn test_statics() -> Arc<MatchStatic> {
        MatchStatic::new(&test_match_info()).expect("statics")
    }

    #[test]
    fn ingest_shared_tick_with_unit_observer_preserves_arc_pointer() {
        let mut session = ClientSession::seat(
            test_statics(),
            SlotId::of::<0>(),
            None,
            SessionOptions::default(),
        )
        .expect("seat");
        let shared = Arc::new(side_record(view_at(
            1,
            vec![unit_row(1, UnitKind::Hero, 600)],
        )));
        session
            .ingest_shared_tick(Arc::clone(&shared), &mut ())
            .expect("ingest shared");
        assert!(Arc::ptr_eq(
            &shared,
            session.current_arc().expect("current")
        ));
    }

    #[test]
    fn rejected_viewer_switch_keeps_the_previous_snapshot() {
        struct Reject;
        impl Observer for Reject {
            type Error = &'static str;
            const MODIFIES_VIEW: bool = false;

            fn before_snapshot(
                &mut self,
                _: &ClientSession,
                _: &WorldView,
            ) -> Result<(), Self::Error> {
                Err("snapshot rejected")
            }
        }

        let mut session = ClientSession::spectator(test_statics(), SessionOptions::default());
        let hero = unit_row(1, UnitKind::Hero, 600);
        let previous = Arc::new(side_record(view_at(1, vec![hero.clone()])));
        session
            .ingest_shared_tick(Arc::clone(&previous), &mut ())
            .expect("initial snapshot");
        let next = WorldView {
            tick: Tick::new(2),
            viewer: None,
            ..previous.view.clone()
        };
        assert!(matches!(
            session.ingest_spectate(FullRecord::new(Tick::new(2), next, Vec::new()), &mut Reject),
            Err(IngestError::Observer("snapshot rejected"))
        ));
        assert!(Arc::ptr_eq(session.current_arc().unwrap(), &previous));
        assert_eq!(session.team(), Team::Radiant);
        assert_eq!(session.current().unwrap().unit(hero.id), Some(&hero));
    }

    #[test]
    fn rejecting_a_later_skipped_tick_leaves_the_entire_session_unchanged() {
        struct RejectSecond;
        impl Observer for RejectSecond {
            type Error = &'static str;
            const MODIFIES_VIEW: bool = false;

            fn on_events(
                &mut self,
                session: &ClientSession,
                tick: Tick,
                _: &[EventKind],
                source: EventSource,
            ) -> Result<(), Self::Error> {
                assert_eq!(source, EventSource::Skipped);
                assert_eq!(session.current().unwrap().tick, Tick::new(1));
                if tick == Tick::new(3) {
                    assert_eq!(session.last_event_tick(), Some(Tick::new(2)));
                    assert_eq!(session.recent_events().back().unwrap().tick, Tick::new(2));
                    return Err("second skipped tick rejected");
                }
                Ok(())
            }
        }

        let mut session = ClientSession::spectator(test_statics(), SessionOptions::default());
        let hero = unit_row(1, UnitKind::Hero, 600);
        let current = Arc::new(side_record(view_at(1, vec![hero.clone()])));
        session
            .ingest_shared_tick(Arc::clone(&current), &mut ())
            .unwrap();
        let before = session.clone();
        let mut next = view_at(4, vec![hero]);
        next.viewer = None;
        next.skipped_ticks = [2, 3]
            .map(|tick| dotaoss_proto::SkippedTick {
                tick: Tick::new(tick),
                events: Vec::new(),
            })
            .into();
        next.skipped_ticks[0].events.push(EventKind::Missed {
            source: None,
            target: next.units[0].id,
        });
        assert!(matches!(
            session.ingest_spectate(
                FullRecord::new(Tick::new(4), next.clone(), Vec::new()),
                &mut RejectSecond
            ),
            Err(IngestError::Observer("second skipped tick rejected"))
        ));
        assert!(session == before, "failed skipped hook changed the session");
        assert!(Arc::ptr_eq(session.current_arc().unwrap(), &current));
        session
            .ingest_spectate(FullRecord::new(Tick::new(4), next, Vec::new()), &mut ())
            .unwrap();
        assert_eq!(session.last_event_tick(), Some(Tick::new(4)));
    }

    #[test]
    fn rejecting_after_snapshot_preserves_order_confirmations_and_ack_state() {
        struct RejectAfter;
        impl Observer for RejectAfter {
            type Error = &'static str;

            fn after_snapshot(&mut self, session: &ClientSession) -> Result<(), Self::Error> {
                assert_eq!(session.current().unwrap().tick, Tick::new(2));
                assert_eq!(session.confirmed_sequence(), 1);
                Err("folded snapshot rejected")
            }
        }

        let mut session = ClientSession::seat(
            test_statics(),
            SlotId::of::<0>(),
            None,
            SessionOptions::default(),
        )
        .unwrap();
        let hero = unit_row(1, UnitKind::Hero, 600);
        session
            .ingest_tick(side_record(view_at(1, vec![hero.clone()])), &mut ())
            .unwrap();
        {
            let mut seat = session.seated().unwrap();
            let seen = seat.latest();
            seat.issue(
                IssuedOrder::hero(Order::Move {
                    target: dotaoss_proto::NavTarget::None,
                }),
                seen,
                |_| Ok::<_, ()>(()),
            )
            .unwrap();
        }
        let before = session.clone();
        let mut next = view_at(2, vec![hero]);
        next.order_delays.push(dotaoss_proto::OrderDelayView {
            slot: SlotId::of::<0>(),
            ticks: Ticks::new(1),
            settled: Some(dotaoss_proto::OrderSettlement {
                connection: None,
                sequence: 1,
                seen: Some(Tick::new(1)),
                tick: Tick::new(2),
            }),
        });
        assert!(matches!(
            session.ingest(
                ServerMsg::Tick(Box::new(side_record(next))),
                &mut RejectAfter,
            ),
            Err(IngestError::Observer("folded snapshot rejected"))
        ));
        assert!(session == before, "failed after hook changed the session");
        assert_eq!(session.end_turn(), Some(Tick::new(1)));
    }

    #[test]
    fn malformed_position_delta_keeps_the_previous_snapshot_and_tracks() {
        struct MoveOutsideMap;
        impl Observer for MoveOutsideMap {
            type Error = core::convert::Infallible;

            fn prepare(&mut self, view: &mut WorldView) -> Result<(), Self::Error> {
                view.units[0].pos.x = Fixed { raw: i32::MIN };
                Ok(())
            }
        }

        let mut session = ClientSession::spectator(test_statics(), SessionOptions::default());
        let hero = unit_row(1, UnitKind::Hero, 600);
        let previous = Arc::new(side_record(view_at(1, vec![hero.clone()])));
        session
            .ingest_shared_tick(Arc::clone(&previous), &mut ())
            .expect("initial snapshot");
        let next = side_record(view_at(2, vec![hero.clone()]));
        assert!(matches!(
            session.ingest_tick(next, &mut MoveOutsideMap),
            Err(IngestError::Session(SessionError::PositionDeltaOverflow(id))) if id == hero.id
        ));
        assert!(Arc::ptr_eq(session.current_arc().unwrap(), &previous));
        assert_eq!(session.current().unwrap().unit(hero.id), Some(&hero));
        session
            .ingest_tick(side_record(view_at(2, vec![hero])), &mut ())
            .expect("the original tick is still available");
    }

    #[test]
    fn shared_snapshots_reset_the_rejection_stream_budget() {
        let mut session = ClientSession::seat(
            test_statics(),
            SlotId::of::<0>(),
            None,
            SessionOptions::default(),
        )
        .expect("seat");
        let hero = unit_row(1, UnitKind::Hero, 600);
        for tick in 1..=5_000 {
            session
                .ingest(
                    ServerMsg::OrderRejected {
                        seq: tick,
                        reason: RejectReason::Disabled,
                    },
                    &mut (),
                )
                .expect("the previous shared snapshot reset the message budget");
            session
                .ingest_shared_tick(
                    Arc::new(side_record(view_at(tick, vec![hero.clone()]))),
                    &mut (),
                )
                .expect("shared tick");
        }
    }

    #[test]
    fn resume_omits_standing_orders_of_dead_or_missing_summons() {
        let mut session = ClientSession::seat(
            test_statics(),
            SlotId::of::<0>(),
            None,
            SessionOptions::default(),
        )
        .expect("seat");
        let hero = unit_row(1, UnitKind::Hero, 600);
        let live_summon = unit_row(2, UnitKind::CreepNeutral, 400);
        let doomed_summon = unit_row(3, UnitKind::CreepNeutral, 400);
        session
            .ingest_tick(
                side_record(view_at(
                    1,
                    vec![hero.clone(), live_summon.clone(), doomed_summon.clone()],
                )),
                &mut (),
            )
            .expect("tick 1");
        let mv = Order::Move {
            target: dotaoss_proto::NavTarget::Pos(Vec2::from_ints(700, 700)),
        };
        {
            let mut seat = session.seated().expect("seated");
            let seen = seat.latest();
            seat.issue(IssuedOrder::hero(mv), seen, |_| Ok::<_, ()>(()))
                .expect("hero move");
            seat.issue(IssuedOrder::unit(Some(live_summon.id), mv), seen, |_| {
                Ok::<_, ()>(())
            })
            .expect("live summon move");
            seat.issue(IssuedOrder::unit(Some(doomed_summon.id), mv), seen, |_| {
                Ok::<_, ()>(())
            })
            .expect("doomed summon move");
        }
        session
            .ingest_tick(
                side_record(view_at(2, vec![hero, live_summon.clone()])),
                &mut (),
            )
            .expect("tick 2 without doomed summon");
        let resumed = session.resume().expect("resume");
        let units: Vec<Option<EntityId>> = resumed
            .iter()
            .map(|o| IssuedOrder::from(o.order.clone()).unit_selector())
            .collect();
        assert_eq!(units, vec![None, Some(live_summon.id)]);
    }

    #[test]
    fn ledger_normalizes_explicit_hero_id_to_primary_hero() {
        let hero = unit_row(1, UnitKind::Hero, 600);
        let first = IssuedOrder::hero(Order::Move {
            target: dotaoss_proto::NavTarget::Pos(Vec2::from_ints(600, 600)),
        });
        let explicit = IssuedOrder::unit(
            Some(hero.id),
            Order::Move {
                target: dotaoss_proto::NavTarget::Pos(Vec2::from_ints(800, 800)),
            },
        );
        let mut ledger = OrderLedger::default();
        ledger.bind_hero(Some(hero.id));
        ledger.record(1, first, false).unwrap();
        ledger.record(2, explicit, false).unwrap();
        assert_eq!(ledger.standing(None).unwrap().0, 2);
        assert_eq!(ledger.standing(Some(hero.id)).unwrap().0, 2);
        assert_eq!(ledger.standing_orders().len(), 1);
    }

    #[test]
    fn scan_and_neutral_offer_read_directly_from_world_view() {
        let mut session = ClientSession::seat(
            test_statics(),
            SlotId::of::<0>(),
            None,
            SessionOptions::default(),
        )
        .expect("seat");
        let hero = unit_row(1, UnitKind::Hero, 600);
        let mut view = view_at(10, vec![hero]);
        view.scans.push(ScanView {
            team: Team::Radiant,
            charges: 1,
            next_charge_in: Some(Ticks::new(100)),
            radars: Vec::new(),
        });
        view.players[0].own.as_mut().unwrap().neutral_offers = vec![NeutralOfferView {
            madstone: 5,
            ..Default::default()
        }];
        session.ingest_tick(side_record(view), &mut ()).unwrap();
        assert_eq!(session.scan(Team::Radiant).unwrap().charges, 1);
        assert_eq!(session.scan(Team::Dire), None);
        assert_eq!(session.my_madstone(), Some(5));
    }

    #[test]
    fn same_tick_pause_update_updates_pause_without_advancing_tick() {
        let mut session = ClientSession::seat(
            test_statics(),
            SlotId::of::<0>(),
            None,
            SessionOptions::default(),
        )
        .expect("seat");
        let hero = unit_row(1, UnitKind::Hero, 600);
        let mut view = view_at(1, vec![hero]);
        assert_eq!(
            session
                .ingest_tick(side_record(view.clone()), &mut ())
                .unwrap(),
            Ingested::Tick {
                tick: Tick::new(1),
                body_changed: true,
                ack: None,
            }
        );
        let pause = PauseView {
            paused_by: Some(SlotId::of::<0>()),
            resume_countdown: Ticks::ZERO,
            unpause_lock: Ticks::new(30),
        };
        view.pause = Some(pause);
        assert_eq!(
            session
                .ingest_tick(side_record(view.clone()), &mut ())
                .unwrap(),
            Ingested::Paused {
                tick: Tick::new(1),
                pause: Some(pause),
            }
        );
        assert_eq!(session.pause(), Some(pause));
        assert!(session.previous().is_none());
        view.pause = None;
        assert_eq!(
            session.ingest_tick(side_record(view), &mut ()).unwrap(),
            Ingested::Paused {
                tick: Tick::new(1),
                pause: None,
            }
        );
        assert_eq!(session.pause(), None);
    }

    #[test]
    fn session_rejects_messages_after_match_over() {
        let mut session = ClientSession::spectator(test_statics(), SessionOptions::default());
        let hero = unit_row(1, UnitKind::Hero, 600);
        session
            .ingest(
                ServerMsg::Tick(Box::new(side_record(view_at(1, vec![hero.clone()])))),
                &mut (),
            )
            .unwrap();
        session
            .ingest(
                ServerMsg::MatchOver {
                    winner: Team::Radiant,
                    stats: dotaoss_proto::MatchStats {
                        duration: Ticks::new(1),
                        slots: Vec::new(),
                        leaves: Vec::new(),
                    },
                },
                &mut (),
            )
            .unwrap();
        let err = session
            .ingest(
                ServerMsg::Tick(Box::new(side_record(view_at(2, vec![hero])))),
                &mut (),
            )
            .unwrap_err();
        assert!(
            matches!(err, IngestError::Session(SessionError::Stream(_))),
            "post-MatchOver tick must be rejected, got {err:?}"
        );
    }

    #[cfg(any(feature = "transport", feature = "web"))]
    #[test]
    fn inbox_pause_during_hidden_tab_feeds_cleanly_into_session() {
        let mut inbox = crate::Inbox::default();
        let hero = unit_row(1, UnitKind::Hero, 600);
        for tick in 1..=70u32 {
            let mut rec = side_record(view_at(tick, vec![hero.clone()]));
            rec.events.push(EventKind::ItemUsed {
                caster: Some(hero.id),
                item: dotaoss_proto::ItemId::PHASE_BOOTS,
                at: None,
                target: None,
            });
            inbox.push(ServerMsg::Tick(Box::new(rec))).expect("tick");
        }
        let mut pause_view = view_at(70, vec![hero.clone()]);
        pause_view.pause = Some(PauseView {
            paused_by: Some(SlotId::of::<0>()),
            resume_countdown: Ticks::ZERO,
            unpause_lock: Ticks::new(30),
        });
        inbox
            .push(ServerMsg::Tick(Box::new(side_record(pause_view))))
            .expect("pause update");
        let mut resume_rec = side_record(view_at(71, vec![hero.clone()]));
        resume_rec.events.push(EventKind::ItemUsed {
            caster: Some(hero.id),
            item: dotaoss_proto::ItemId::PHASE_BOOTS,
            at: None,
            target: None,
        });
        inbox
            .push(ServerMsg::Tick(Box::new(resume_rec)))
            .expect("tick 71");

        let mut session = ClientSession::seat(
            test_statics(),
            SlotId::of::<0>(),
            None,
            SessionOptions::default(),
        )
        .expect("seat");
        for msg in inbox.take_all() {
            session
                .ingest(msg, &mut ())
                .expect("session must survive pause while tab hidden");
        }
        assert_eq!(session.tick(), Some(Tick::new(71)));
    }

    #[test]
    fn open_spectator_view_as_during_pause_keeps_stream_alive_and_seated_refuses_wrong_side() {
        let mut spec = ClientSession::spectator(test_statics(), SessionOptions::default());
        let rad = unit_row(1, UnitKind::Hero, 600);
        let mut dire = unit_row(2, UnitKind::CreepMelee, 600);
        dire.team = Team::Dire;
        dire.owner = None;
        dire.hero = None;
        dire.own = None;

        let mut full_v1 = view_at(1, vec![rad.clone(), dire.clone()]);
        full_v1.viewer = None;
        spec.ingest(
            ServerMsg::Spectate(Box::new(dotaoss_proto::FullRecord::new(
                Tick::new(1),
                full_v1.clone(),
                Vec::new(),
            ))),
            &mut (),
        )
        .expect("tick 1 whole map");

        let pause = PauseView {
            paused_by: Some(SlotId::of::<0>()),
            resume_countdown: Ticks::ZERO,
            unpause_lock: Ticks::new(30),
        };
        let mut full_paused = full_v1.clone();
        full_paused.pause = Some(pause);
        spec.ingest(
            ServerMsg::Spectate(Box::new(dotaoss_proto::FullRecord::new(
                Tick::new(1),
                full_paused,
                Vec::new(),
            ))),
            &mut (),
        )
        .expect("pause tick 1 whole map");

        // Open spectator switches ViewAs to Radiant during the pause: receives same-tick pause
        // frame with Radiant's viewer (Dire fogged).
        let mut rad_paused = view_at(1, vec![rad.clone()]);
        rad_paused.viewer = Some(Team::Radiant);
        rad_paused.pause = Some(pause);
        assert_eq!(
            spec.ingest(ServerMsg::Tick(Box::new(side_record(rad_paused))), &mut (),)
                .expect("ViewAs during pause must succeed for open spectator"),
            Ingested::Paused {
                tick: Tick::new(1),
                pause: Some(pause),
            }
        );
        assert_eq!(spec.current().expect("view").viewer, Some(Team::Radiant));

        // Unpause and advance to tick 2 under Radiant's eyes.
        let mut rad_unpaused = view_at(1, vec![rad.clone()]);
        rad_unpaused.viewer = Some(Team::Radiant);
        rad_unpaused.pause = None;
        spec.ingest(
            ServerMsg::Tick(Box::new(side_record(rad_unpaused))),
            &mut (),
        )
        .expect("unpause tick 1");
        let mut rad_v2 = view_at(2, vec![rad.clone()]);
        rad_v2.viewer = Some(Team::Radiant);
        spec.ingest(ServerMsg::Tick(Box::new(side_record(rad_v2))), &mut ())
            .expect("tick 2 after ViewAs during pause");
        assert_eq!(spec.tick(), Some(Tick::new(2)));

        // Negative control: a seated Radiant client receiving a Dire pause frame is still refused.
        let mut seated = ClientSession::seat(
            test_statics(),
            SlotId::of::<0>(),
            None,
            SessionOptions::default(),
        )
        .expect("seat");
        seated
            .ingest_tick(side_record(view_at(1, vec![rad.clone()])), &mut ())
            .expect("seated tick 1");
        let mut wrong_side_pause = view_at(1, vec![dire]);
        wrong_side_pause.viewer = Some(Team::Dire);
        wrong_side_pause.pause = Some(pause);
        let mut wrong_rec = side_record(wrong_side_pause);
        wrong_rec.team = Team::Dire;
        let err = seated
            .ingest(ServerMsg::Tick(Box::new(wrong_rec)), &mut ())
            .unwrap_err();
        assert!(
            matches!(err, IngestError::Session(SessionError::WrongViewer { .. })),
            "seated client must refuse wrong-side pause frame, got {err:?}"
        );
    }

    #[test]
    fn whole_map_spectator_ignores_stale_castability_while_seated_client_refuses_it() {
        let mut spec = ClientSession::spectator(test_statics(), SessionOptions::default());
        let hero = unit_row(1, UnitKind::Hero, 600);
        let mut full = view_at(900, vec![hero.clone()]);
        full.viewer = None;
        spec.ingest(
            ServerMsg::Spectate(Box::new(dotaoss_proto::FullRecord::new(
                Tick::new(900),
                full,
                Vec::new(),
            ))),
            &mut (),
        )
        .expect("whole-map tick 900");

        let stale = ServerMsg::WorkshopCastability(dotaoss_proto::WorkshopCastabilityView {
            tick: Tick::new(10),
            team: Team::Radiant,
            units: Vec::new(),
        });
        spec.ingest(stale.clone(), &mut ())
            .expect("whole-map spectator must ignore stale replay castability");

        // Negative control: a seated client still refuses stale castability.
        let mut seated = ClientSession::seat(
            test_statics(),
            SlotId::of::<0>(),
            None,
            SessionOptions::default(),
        )
        .expect("seat");
        seated
            .ingest_tick(side_record(view_at(900, vec![hero])), &mut ())
            .expect("seated tick 900");
        assert!(
            matches!(
                seated.ingest(stale, &mut ()),
                Err(IngestError::Session(SessionError::Stream(_)))
            ),
            "seated client must still refuse stale castability"
        );
    }

    #[test]
    fn ingest_resumed_preserves_original_pending_order_layout() {
        let mut session = ClientSession::seat(
            test_statics(),
            SlotId::of::<0>(),
            None,
            SessionOptions::default(),
        )
        .expect("seat");
        assert!(session.bind_connection(dotaoss_proto::PlayerId(1)));
        let mut hero = unit_row(1, UnitKind::Hero, 600);
        hero.owner = Some(SlotId::of::<0>());
        hero.set_ability_layout_epoch(1);
        session
            .ingest_tick(side_record(view_at(10, vec![hero.clone()])), &mut ())
            .expect("tick 10");

        // Prepare and commit a cast order while layout epoch is 1.
        let issued = IssuedOrder::Unit {
            unit: None,
            order: Order::Cast {
                slot: dotaoss_proto::AbilitySlot::of::<0>(),
                target: dotaoss_proto::Target::None,
            },
            queue: dotaoss_proto::QueueMode::Now,
        };
        let sent = session
            .prepare(&issued, Tick::new(10))
            .expect("prepare cast");
        assert_eq!(sent.layout, Some(1));
        session
            .commit(sent.seq, sent.seen, sent.layout, issued)
            .expect("commit");

        // Rebind on reconnect; during outage the hero's ability layout shifts to epoch 2.
        assert!(session.bind_connection(dotaoss_proto::PlayerId(2)));
        hero.set_ability_layout_epoch(2);
        let baseline = side_record(view_at(12, vec![hero]));
        let Ingested::Resumed { resend } = session
            .ingest(
                ServerMsg::Resumed {
                    committed: 0,
                    fates: Vec::new(),
                    baseline: Box::new(baseline),
                },
                &mut (),
            )
            .expect("ingest resumed")
        else {
            panic!("expected Ingested::Resumed");
        };
        assert_eq!(resend.len(), 1);
        assert_eq!(
            resend[0].layout,
            Some(1),
            "reconnect resend must preserve the order's original layout epoch (1), not overwrite with post-reconnect epoch (2)"
        );
    }
}
