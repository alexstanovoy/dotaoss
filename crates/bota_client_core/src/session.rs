//! The client's picture of a match, kept from the messages of one stream.
//!
//! A [`ClientSession`] is a reducer: its state is a function of the match
//! description, its options and the messages it was given, in order. It has
//! no clock, no randomness and no I/O; it never sends. Orders and
//! acknowledgements are returned for the caller to transmit, and a client's
//! own state rides along through an [`Observer`].

mod activity;
mod confirmations;
mod damage;
pub use damage::{DamageSource, RecentDamage};
mod error;
mod item_uses;
mod memory;
pub use item_uses::ItemUseRefusal;
mod missiles;
mod neutral;
mod scan;
pub use activity::{
    Activity, ActivityClock, ActivityPhase, ActivityProfile, CurrentActivity, INSTANT_MOVE_DISTANCE,
};
mod tracks;
mod validate;

use std::collections::VecDeque;
use std::sync::Arc;

use bota_core::{MapDef, map_of};
use bota_proto::{
    AbortReason, Body, EntityId, EventKind, Heard, HeroId, MatchInfo, MatchStats, Order,
    OutgoingOrder, PlayerView, RejectReason, ServerMsg, SlotId, Talents, Team, TickMode, UnitView,
    WorldView,
};

pub use error::{IngestError, SessionError};
pub use missiles::{LootTrack, MissileTrack};
pub use neutral::neutral_as_item;
#[cfg(feature = "ui")]
pub(crate) use neutral::neutral_in_view;
pub use scan::ScanSide;
pub use tracks::{
    AbilityCastObservation, AttackLaunchObservation, DamageObservation, DeathObservation,
    EntityTrack, HealObservation, ItemUseObservation, ManaRestorationObservation, ObservedEvent,
    PossibleAttackLanded, VelocityEstimate,
};
pub use validate::validate_snapshot;
pub(crate) use validate::{
    lobby as validate_lobby, match_stats_bounds as validate_match_stats_bounds,
    seat_identity_before_start as validate_seat_identity_before_start,
    slot_in_bounds as validate_slot_in_bounds,
};

use crate::chat::{Hearer, heard_fits};
use crate::handshake::{Seated, check_match};
use crate::latency::OrderLatency;
use crate::limits::{MAX_MESSAGES_WITHOUT_SNAPSHOT, MAX_RECENT_EVENTS};
use crate::match_static::{MatchStatic, seat_team};
use crate::observer::{EventSource, Observer};
use crate::order_legality::OrderContext;
use crate::orders::{IssuedOrder, OrderLedger};
use crate::readiness::{LocalWaits, wait_started_by};
use memory::BodyMemory;
use missiles::Missiles;
use tracks::{Owner, Tracks};

/// When a session hands out the acknowledgement a lockstep server waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AckPolicy {
    /// A client that decides its orders per tick: [`ClientSession::end_turn`]
    /// returns the tick to acknowledge once it has decided.
    AfterTurn,
    /// An interactive client: the snapshot's own ingest result carries it.
    OnSnapshot,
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
    /// A snapshot was folded.
    Snapshot {
        tick: u32,
        /// The seat's hero fell, or stood up again: what was ordered of its
        /// last body is gone.
        body_changed: bool,
        /// The tick to acknowledge now, under [`AckPolicy::OnSnapshot`].
        ack: Option<u32>,
    },
    /// The events of a tick were folded: the tick is whole.
    TickComplete { tick: u32 },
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

/// Where a seat's stream stands in its snapshot-then-events order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct StreamState {
    /// The tick of a snapshot whose events have not come yet.
    pending_tick: Option<u32>,
    without_snapshot: usize,
    /// The snapshot tick not yet handed out for acknowledgement.
    unacked: Option<u32>,
    pause_update: Option<(u32, bota_proto::PauseView)>,
    workshop_castability: Vec<(EntityId, bota_proto::WorkshopCastability)>,
}

/// The terminal fact received for this local session; no simulation state is inferred.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionEnd {
    Completed,
    Aborted,
}

/// A team projection checked once against the match terms before fanout to its seats.
#[derive(Clone, Debug)]
pub struct SharedTeamView {
    statics: Arc<MatchStatic>,
    view: Arc<WorldView>,
}

impl SharedTeamView {
    /// Validates an authoritative team projection for sessions that share this match descriptor.
    pub fn new(statics: &Arc<MatchStatic>, view: Arc<WorldView>) -> Result<Self, SessionError> {
        if !matches!(view.viewer, Some(Team::Radiant | Team::Dire)) {
            return Err(SessionError::Stream(
                "a shared view requires a playable team",
            ));
        }
        let expect = validate::Expect {
            statics,
            owner: None,
            hero: None,
            current_tick: None,
            last_event_tick: None,
        };
        validate::snapshot(&expect, &view)?;
        Ok(Self {
            statics: Arc::clone(statics),
            view,
        })
    }

    /// The team entitled to this projection.
    pub fn team(&self) -> Team {
        self.view.viewer.expect("a validated team view")
    }

    /// The tick of the projection.
    pub fn tick(&self) -> u32 {
        self.view.tick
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
    current: Option<Arc<WorldView>>,
    previous: Option<Arc<WorldView>>,
    tracks: Tracks,
    memory: BodyMemory,
    missiles: Missiles,
    recent_events: VecDeque<ObservedEvent>,
    recent_team_lines: VecDeque<Heard>,
    last_event_tick: Option<u32>,
    skipped_ticks: u32,
    ledger: OrderLedger,
    waits: LocalWaits,
    next_seq: u32,
    confirmations: confirmations::Confirmations,
    item_uses: item_uses::ItemUses,
    pending_learning: Option<u32>,
    stream: StreamState,
    ended: Option<SessionEnd>,
    scan: scan::ScanFacts,
    neutral: neutral::NeutralCrafting,
}

impl ClientSession {
    /// The session of one seat's own stream, held to the server's rules for
    /// it: the viewer is the seat's side, a snapshot is followed by its tick's
    /// events before the next, and the match does not end between the two.
    /// With a `hero`, the seat must play it.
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
    /// (a spectator's eyes, a replay): a new snapshot completes the tick
    /// before it, since a replay keeps events only when there are some.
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
        session.bind_connection(seated.player);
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
            tracks: Tracks::default(),
            memory: BodyMemory::default(),
            missiles: Missiles::default(),
            recent_events: VecDeque::with_capacity(MAX_RECENT_EVENTS),
            recent_team_lines: VecDeque::new(),
            last_event_tick: None,
            skipped_ticks: 0,
            ledger: OrderLedger::default(),
            waits: LocalWaits::default(),
            next_seq: 0,
            confirmations: confirmations::Confirmations::default(),
            item_uses: item_uses::ItemUses::default(),
            pending_learning: None,
            stream: StreamState::default(),
            ended: None,
            scan: scan::ScanFacts::default(),
            neutral: neutral::NeutralCrafting::default(),
        }
    }

    pub(crate) fn bind_connection(&mut self, player: bota_proto::PlayerId) {
        if self.confirmations.bind(player) {
            self.waits.clear_swap_predictions();
            self.item_uses = Default::default();
            self.pending_learning = None;
        }
    }

    pub(crate) fn confirmed_sequence(&self) -> u32 {
        self.confirmations.through()
    }

    #[cfg(feature = "ui")]
    pub(crate) fn learning_pending(&self) -> bool {
        self.pending_learning.is_some()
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
            ServerMsg::Snapshot { view } => self.ingest_snapshot(view, obs),
            ServerMsg::WorkshopCastability(ref view) => {
                self.ingest_workshop_castability(view)?;
                Ok(Ingested::Passed(Box::new(msg)))
            }
            ServerMsg::PauseChanged { tick, pause } => {
                self.update_pause(tick, pause)?;
                Ok(Ingested::Passed(Box::new(msg)))
            }
            ServerMsg::Events { tick, events } => self.ingest_events(tick, &events, obs),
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
            ServerMsg::Scenery { .. } => {
                Err(SessionError::Stream("server sent Scenery after MatchStart").into())
            }
            ServerMsg::WireMismatch { server_fingerprint } => Err(SessionError::WireMismatch {
                server: server_fingerprint,
            }
            .into()),
            ServerMsg::Refused { reason } => Err(SessionError::Refused(reason).into()),
            ServerMsg::LobbyState {
                ref slots,
                ref heroes,
                ref pick,
                ..
            } => {
                validate::lobby(slots, heroes, pick)?;
                Ok(Ingested::Passed(Box::new(msg)))
            }
            ServerMsg::SeatIdentity(ref identity) => {
                validate::seat_identity(&self.statics, identity)?;
                Ok(Ingested::Passed(Box::new(msg)))
            }
            ServerMsg::ParticipantLeft { slot, .. } => {
                if let Some(slot) = slot {
                    validate::roster_slot(&self.statics, slot)?;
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
        observation: &bota_proto::WorkshopCastabilityView,
    ) -> Result<(), SessionError> {
        let view = self.current().ok_or(SessionError::NoSnapshot)?;
        let Some(team) = view.viewer else {
            return Ok(());
        };
        if view.tick != observation.tick
            || observation.team != team
            || self.strict() && self.stream.pending_tick != Some(view.tick)
        {
            return Err(SessionError::Stream(
                "Workshop castability does not match the pending side snapshot",
            ));
        }
        if !self.stream.workshop_castability.is_empty()
            || observation.units.len() > bota_proto::limits::MAX_VIEW_UNITS
            || !observation
                .units
                .windows(2)
                .all(|pair| pair[0].0 < pair[1].0)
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
        Ok(())
    }

    /// Readiness disclosed alongside the current snapshot, in entity-handle order.
    pub fn workshop_castability(&self) -> &[(EntityId, bota_proto::WorkshopCastability)] {
        &self.stream.workshop_castability
    }

    fn finish_match(
        &mut self,
        end: SessionEnd,
        stats: Option<&MatchStats>,
    ) -> Result<(), SessionError> {
        if self.strict() && self.stream.pending_tick.is_some() {
            return Err(SessionError::Stream(
                "server ended the match before completing the snapshot tick",
            ));
        }
        if let Some(stats) = stats {
            validate::match_stats(&self.statics, stats)?;
        }
        self.ended = Some(end);
        Ok(())
    }

    fn update_pause(
        &mut self,
        tick: u32,
        pause: bota_proto::PauseView,
    ) -> Result<(), SessionError> {
        validate::validate_pause(&self.statics, pause)?;
        if self.current().is_none_or(|view| tick >= view.tick)
            && self
                .stream
                .pause_update
                .is_none_or(|(latest, _)| tick >= latest)
        {
            self.stream.pause_update = Some((tick, pause));
        }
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
            tick: Some(self.current.as_ref().map_or(0, |view| view.tick)),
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
            .filter(|order| crate::orders::body_alive(self, order.unit))
            .collect();
        live.into_iter().map(|order| self.issue(order)).collect()
    }

    /// Clears team-scoped caches when the snapshot's viewer changes (spectator eyes or replay POV).
    fn reset_viewer_caches(&mut self, view: &WorldView) {
        self.tracks = Tracks::default();
        self.memory = BodyMemory::default();
        self.missiles = Missiles::default();
        self.recent_events.clear();
        self.recent_team_lines.clear();
        self.scan = scan::ScanFacts::default();
        self.neutral.prune(view, view.viewer);
    }

    /// Flushes last-seen entity tracks, remembered bodies, missiles, event logs, and scan facts
    /// when the local POV's fog team changes (`Intent::NextEyes`), and optionally prunes `neutral`
    /// for a live `ViewAs` spectator switch.
    #[cfg(feature = "ui")]
    pub(crate) fn flush_pov_caches(&mut self, prune_neutral_for: Option<Team>) {
        self.tracks = Tracks::default();
        self.memory = BodyMemory::default();
        self.missiles = Missiles::default();
        self.recent_events.clear();
        self.recent_team_lines.clear();
        self.stream.workshop_castability.clear();
        self.scan = scan::ScanFacts::default();
        if let (Some(team), Some(view)) = (prune_neutral_for, &self.current) {
            self.neutral.prune(view, Some(team));
        }
    }

    /// Folds one snapshot in, moving it into the session.
    pub fn ingest_snapshot<O: Observer>(
        &mut self,
        view: WorldView,
        obs: &mut O,
    ) -> Result<Ingested, IngestError<O::Error>> {
        self.ingest_shared_snapshot(Arc::new(view), obs)
    }

    /// Folds a shared [`Arc<WorldView>`] snapshot in without deep-cloning when `O::MODIFIES_VIEW`
    /// is `false` (such as `()`).
    ///
    /// The fold runs in a fixed order:
    /// 1. Validates the incoming snapshot; when `O::MODIFIES_VIEW` is `true`, calls
    ///    [`Observer::prepare`] on a mutable copy and re-validates reshaped bounds and sorting;
    ///    when `false`, [`Observer::prepare`] is skipped without cloning the [`Arc`].
    /// 2. Checks position deltas against the tracks of the same viewer.
    /// 3. Calls [`Observer::before_snapshot`] while [`Self::current`] still holds the previous view.
    /// 4. Resets team-scoped caches if `viewer` changed, then calls [`Observer::on_events`]
    ///    before folding each `skipped_ticks` batch.
    /// 5. Folds tracks, memory, missiles, waits, and item uses, then updates [`Self::current`].
    /// 6. Calls [`Observer::after_snapshot`] with [`Self::current`] pointing to the new snapshot.
    ///
    /// Any error leaves the session unchanged. The observer owns any side effects of its hooks.
    pub fn ingest_shared_snapshot<O: Observer>(
        &mut self,
        mut view: Arc<WorldView>,
        obs: &mut O,
    ) -> Result<Ingested, IngestError<O::Error>> {
        self.check_not_ended()?;
        self.check_snapshot_pending()?;
        validate::snapshot(&self.expectations(), &view)?;
        if O::MODIFIES_VIEW {
            let tick = view.tick;
            obs.prepare(Arc::make_mut(&mut view))
                .map_err(IngestError::Observer)?;
            if view.tick != tick {
                return Err(SessionError::Stream("an observer changed the snapshot's tick").into());
            }
            validate::reshaped(&self.expectations(), &view)?;
        }
        self.fold_validated_snapshot(view, obs)
    }

    /// Folds an immutable in-process team projection. The seat's stream and own-state checks
    /// still run, and private messages go through [`Self::ingest`] on that seat alone.
    ///
    /// This path runs no observer hooks. Use [`Self::ingest_snapshot`] for observer hooks.
    pub fn ingest_shared_team_view(
        &mut self,
        shared: &SharedTeamView,
    ) -> Result<Ingested, SessionError> {
        self.check_not_ended()?;
        if !Arc::ptr_eq(&self.statics, &shared.statics) {
            return Err(SessionError::Stream("shared view belongs to another match"));
        }
        self.check_snapshot_pending()?;
        validate::shared_seat(&self.expectations(), &shared.view)?;
        self.fold_validated_snapshot(Arc::clone(&shared.view), &mut ())
            .map_err(Into::into)
    }

    fn check_not_ended(&self) -> Result<(), SessionError> {
        if self.ended.is_some() {
            return Err(SessionError::Stream(
                "server sent a message after the match ended",
            ));
        }
        Ok(())
    }

    fn check_snapshot_pending(&self) -> Result<(), SessionError> {
        if self.strict() && self.stream.pending_tick.is_some() {
            return Err(SessionError::Stream(
                "server sent Snapshot before completing the previous tick",
            ));
        }
        Ok(())
    }

    fn fold_validated_snapshot<O: Observer>(
        &mut self,
        view: Arc<WorldView>,
        obs: &mut O,
    ) -> Result<Ingested, IngestError<O::Error>> {
        let viewer_changed = self
            .current
            .as_ref()
            .is_some_and(|prev| prev.viewer != view.viewer);
        if !viewer_changed {
            validate::position_deltas(self.tracks.all(), &view)?;
        }
        obs.before_snapshot(self, &view)
            .map_err(IngestError::Observer)?;
        if O::OBSERVES_SNAPSHOT_FOLD {
            let mut staged = self.clone();
            let result = staged.apply_validated_snapshot(view, viewer_changed, obs)?;
            *self = staged;
            Ok(result)
        } else {
            self.apply_validated_snapshot(view, viewer_changed, obs)
        }
    }

    fn apply_validated_snapshot<O: Observer>(
        &mut self,
        view: Arc<WorldView>,
        viewer_changed: bool,
        obs: &mut O,
    ) -> Result<Ingested, IngestError<O::Error>> {
        if self.statics.metadata().cheats
            && let Some(owner) = &mut self.owner
            && let Some(row) = view.player(owner.slot)
        {
            owner.team = row.team;
            self.hero = Some(row.hero);
        }
        if viewer_changed {
            self.reset_viewer_caches(&view);
        }
        for skipped in &view.skipped_ticks {
            if O::OBSERVES_SNAPSHOT_FOLD {
                obs.on_events(self, skipped.tick, &skipped.events, EventSource::Skipped)
                    .map_err(IngestError::Observer)?;
            }
            self.record_events_with_view(skipped.tick, &skipped.events, Some(&view));
        }
        let res = self.finish_snapshot_fold(view);
        if O::OBSERVES_SNAPSHOT_FOLD {
            obs.after_snapshot(self).map_err(IngestError::Observer)?;
        }
        Ok(res)
    }

    fn finish_snapshot_fold(&mut self, view: Arc<WorldView>) -> Ingested {
        self.stream.without_snapshot = 0;
        self.stream.workshop_castability.clear();
        let body_before = self.own_body();
        self.fold_snapshot(&view);
        let tick = view.tick;
        self.skipped_ticks = self
            .skipped_ticks
            .saturating_add(u32::try_from(view.skipped_ticks.len()).unwrap_or(u32::MAX));
        self.previous = self.current.replace(view);
        let bodies = self.item_bodies();
        self.item_uses.bind(bodies);
        self.ledger.bind_hero(bodies[0]);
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
        self.confirmations.snapshot(settled, tick);
        if self
            .pending_learning
            .is_some_and(|sequence| sequence <= self.confirmed_sequence())
        {
            self.pending_learning = None;
        }
        let context = crate::readiness::backpack_context(self);
        self.waits.synchronize(tick, &context);
        let ack = self.settle_stream(tick);
        Ingested::Snapshot {
            tick,
            body_changed,
            ack,
        }
    }

    /// Folds one tick's events in.
    pub fn ingest_events<O: Observer>(
        &mut self,
        tick: u32,
        events: &[EventKind],
        obs: &mut O,
    ) -> Result<Ingested, IngestError<O::Error>> {
        self.check_not_ended()?;
        validate::events(tick, events, self.last_event_tick)?;
        if self.strict() && self.stream.pending_tick != Some(tick) {
            return Err(SessionError::Stream(
                "server Events did not complete the pending snapshot tick",
            )
            .into());
        }
        obs.on_events(self, tick, events, EventSource::Live)
            .map_err(IngestError::Observer)?;
        self.record_events_with_view(tick, events, None);
        self.stream.pending_tick = None;
        Ok(Ingested::TickComplete { tick })
    }

    /// Rolls back an order the server refused.
    pub fn ingest_rejection(&mut self, seq: u32, reason: RejectReason) -> Ingested {
        if self.pending_learning == Some(seq) {
            self.pending_learning = None;
        }
        self.item_uses.reject(seq, reason);
        self.ledger.reject(seq);
        self.waits.reject(seq);
        Ingested::Rejected { seq, reason }
    }

    fn item_bodies(&self) -> [Option<EntityId>; 2] {
        [
            self.own_player().and_then(|player| player.unit),
            self.own_courier().map(|unit| unit.id),
        ]
    }

    /// Numbers an order and records it as given on the current snapshot. The
    /// caller transmits the result.
    pub fn issue(&mut self, order: IssuedOrder) -> Result<OutgoingOrder, SessionError> {
        let seen = self.current.as_ref().ok_or(SessionError::NoSnapshot)?.tick;
        let seq = self
            .next_seq
            .checked_add(1)
            .ok_or(SessionError::SequenceExhausted)?;
        let ends_body = crate::ends_body(self, order);
        self.ledger.record(seq, order, ends_body)?;
        self.confirmations.record(seq, seen);
        if matches!(order.order, Order::Use { .. }) && !order.waits() {
            let bodies = self.item_bodies();
            self.item_uses.bind(bodies);
            let source = order.unit.or(bodies[0]);
            if let Some(source) = source {
                self.item_uses.record(seq, seen, order, source);
            }
        }
        if order.unit.is_none()
            && matches!(
                order.order,
                Order::LearnTalent { .. } | Order::LearnAttributeBonus
            )
        {
            self.pending_learning = Some(seq);
        }
        // A queued use starts its wait only when its unit takes it up.
        if !order.waits()
            && let Some(body) = wait_started_by(self, order)
        {
            self.waits.start(body, seq, seen);
        }
        let context = crate::readiness::backpack_context(self);
        self.waits
            .start_mutes(seq, order, seen, OrderLatency::measured(self), &context);
        self.next_seq = seq;
        Ok(OutgoingOrder {
            seq,
            unit: order.unit,
            order: order.order,
            seen,
            queue: order.queue,
        })
    }

    /// Under [`AckPolicy::AfterTurn`], the tick to acknowledge now that the
    /// client has decided on it; nothing the second time.
    pub fn end_turn(&mut self) -> Option<u32> {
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
            current_tick: self.current.as_ref().map(|view| view.tick),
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
                ServerMsg::Snapshot { .. }
                    | ServerMsg::Ping
                    | ServerMsg::Echo { .. }
                    | ServerMsg::OrderReceived { .. }
                    | ServerMsg::PauseChanged { .. }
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

    fn fold_snapshot(&mut self, view: &WorldView) {
        let viewer = self.owner.map_or(view.viewer, |owner| Some(owner.team));
        self.tracks
            .fold_snapshot(view, self.owner, viewer, self.options.forget_after_ticks);
        self.tracks.refresh_activities(
            map_of(self.statics.metadata().map),
            self.statics.metadata().tick_rate,
        );
        self.memory.fold(view);
        self.missiles.fold(view.tick, &view.projectiles, &view.loot);
        self.neutral.prune(view, viewer);
    }

    /// Notes the folded snapshot in the stream's state and answers the
    /// acknowledgement due now.
    fn settle_stream(&mut self, tick: u32) -> Option<u32> {
        self.stream.pending_tick = self.strict().then_some(tick);
        let lockstep = self.statics.metadata().mode == TickMode::Lockstep;
        if self.owner.is_none() || !lockstep {
            return None;
        }
        match self.options.ack {
            AckPolicy::AfterTurn => {
                self.stream.unacked = Some(tick);
                None
            }
            AckPolicy::OnSnapshot => Some(tick),
            AckPolicy::Never => None,
        }
    }

    /// Folds one tick's events in, its own or a skipped one's.
    /// For `skipped_ticks`, `incoming` provides the incoming snapshot's clock, viewer, and units
    /// so skipped events are not evaluated against a stale or absent `self.current`.
    fn record_events_with_view(
        &mut self,
        tick: u32,
        events: &[EventKind],
        incoming: Option<&WorldView>,
    ) {
        assert!(self.last_event_tick.is_none_or(|previous| previous < tick));
        self.tracks.fold_events(tick, events);
        self.tracks.refresh_activities(
            map_of(self.statics.metadata().map),
            self.statics.metadata().tick_rate,
        );
        let ctx_view = incoming.or(self.current.as_deref());
        let viewer = match self.owner {
            Some(owner) => Some(owner.team),
            None => ctx_view.and_then(|view| view.viewer),
        };
        let game_tick = tick.saturating_add(
            ctx_view
                .and_then(|view| view.clock)
                .map_or(0, |shift| shift.game),
        );
        self.scan.take(events, game_tick);
        self.neutral.take(events, ctx_view, viewer);
        for event in events {
            // What is restated every batch would crowd out what happened.
            if matches!(
                event,
                EventKind::AttackLaunched { .. } | EventKind::RetiredItemState { .. }
            ) || scan::restated(event)
                || neutral::restated(event)
            {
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
        Some((player.unit?, player.deaths, player.respawn_left == 0))
    }
}

/// What the session reads out.
impl ClientSession {
    /// Refusal of each body's latest unqueued item request, correlated by its sequence.
    pub fn item_use_refusals(&self) -> [Option<ItemUseRefusal>; 2] {
        self.item_uses.refusals()
    }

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
            None => self.current.as_ref()?.viewer,
        }
    }

    /// The observed end message, absent before one was received.
    #[inline]
    pub fn ended(&self) -> Option<SessionEnd> {
        self.ended
    }

    /// A side's Scan at the latest snapshot's game clock: what the batches told of it, or what
    /// the clock alone says while neither side's Scan was ever used. The other side's is told
    /// to no player and to spectators only: a seat holds nothing of it.
    pub fn scan(&self, team: Team) -> Option<scan::ScanSide> {
        if !scan::may_know(self.viewer(), team) {
            return None;
        }
        let schedule = bota_core::rules::Schedule::of(self.statics.metadata().pregame_ticks);
        self.scan.of(team, schedule, self.current()?.game_tick())
    }

    /// The latest match pause, which can change between simulation snapshots.
    pub fn pause(&self) -> Option<bota_proto::PauseView> {
        match self.stream.pause_update {
            Some((tick, pause)) if self.current().is_none_or(|view| tick >= view.tick) => {
                Some(pause)
            }
            _ => self.current().and_then(|view| view.pause),
        }
    }

    /// The latest folded snapshot.
    #[inline]
    pub fn current(&self) -> Option<&WorldView> {
        self.current.as_deref()
    }

    /// Shared handle to the latest folded snapshot.
    #[inline]
    pub fn current_arc(&self) -> Option<&Arc<WorldView>> {
        self.current.as_ref()
    }

    /// The snapshot before the latest.
    #[inline]
    pub fn previous(&self) -> Option<&WorldView> {
        self.previous.as_deref()
    }

    /// Shared handle to the snapshot before the latest.
    #[inline]
    pub fn previous_arc(&self) -> Option<&Arc<WorldView>> {
        self.previous.as_ref()
    }

    /// Own scoreboard row from the current snapshot.
    #[inline]
    pub fn own_player(&self) -> Option<&PlayerView> {
        self.current.as_ref()?.player(self.slot()?)
    }

    /// A reusable order check for the seat's current snapshot.
    pub fn order_context(&self) -> Option<OrderContext<'_>> {
        Some(
            OrderContext::new(
                self.current()?,
                self.own_player()?,
                self.map(),
                self.statics.metadata().rules,
                self.statics.catalogue(),
                self.statics.metadata().cheats,
            )
            .with_neutral(
                self.statics.metadata().neutral_items,
                self.my_neutral_crafting(),
            ),
        )
    }

    /// Own live hero body from the current snapshot.
    #[inline]
    pub fn own_hero(&self) -> Option<&UnitView> {
        let id = self.own_player()?.unit?;
        self.current.as_ref()?.unit(id)
    }

    /// Own currently visible courier.
    pub fn own_courier(&self) -> Option<&UnitView> {
        let owner = self.owner?;
        self.current
            .as_ref()?
            .units
            .iter()
            .find(|unit| owner.owns_courier(unit))
    }

    /// The learned talents last told of a tracked hero; empty for an untracked entity.
    #[inline]
    pub fn talents_of(&self, id: EntityId) -> Talents {
        self.tracks
            .get(id)
            .map_or(Talents::default(), |track| track.talents)
    }

    /// One remembered entity by its full opaque handle.
    #[inline]
    pub fn entity(&self, id: EntityId) -> Option<&EntityTrack> {
        self.tracks.get(id)
    }

    /// All remembered entities, sorted by full opaque handle.
    #[inline]
    pub fn entities(&self) -> &[EntityTrack] {
        self.tracks.all()
    }

    /// What is known of a unit and how many ticks ago that was true: it in
    /// view, else the entity's track, else the body its seat last had.
    #[inline]
    pub fn known(&self, id: EntityId) -> Option<(&UnitView, u32)> {
        let view = self.current.as_ref()?;
        if let Some(unit) = view.unit(id) {
            return Some((unit, 0));
        }
        if let Some(track) = self.tracks.get(id) {
            return Some((&track.unit, view.tick.saturating_sub(track.last_seen_tick)));
        }
        let held = self.memory.get(id)?;
        Some((&held.unit, view.tick.saturating_sub(held.tick)))
    }

    /// The body a seat last stood in, whether or not it still stands.
    pub fn body_of(&self, slot: SlotId) -> Option<EntityId> {
        let view = self.current.as_ref()?;
        view.player(slot)
            .and_then(|player| player.unit)
            .or_else(|| self.memory.hero_of(slot))
    }

    /// The courier a seat last had, whether or not it stands: a courier lying dead is no unit of the view, yet it is
    /// the same unit when it stands again.
    pub fn courier_of(&self, slot: SlotId) -> Option<EntityId> {
        let view = self.current.as_ref()?;
        view.units
            .iter()
            .find(|unit| unit.kind == bota_proto::UnitKind::Courier && unit.owner == Some(slot))
            .map(|unit| unit.id)
            .or_else(|| self.memory.courier_of(slot))
    }

    /// Recent visible events in stream order.
    /// Attack launches are retained on `EntityTrack::last_attack_launched` instead.
    #[inline]
    pub fn recent_events(&self) -> &VecDeque<ObservedEvent> {
        &self.recent_events
    }

    /// Live projectiles, sorted by handle.
    #[inline]
    pub fn missiles(&self) -> &[MissileTrack] {
        self.missiles.missiles()
    }

    /// Items on the ground, sorted by handle.
    #[inline]
    pub fn loot(&self) -> &[LootTrack] {
        self.missiles.loot()
    }

    /// Ticks the latest applied order of the seat took effect past the tick
    /// after the view it was given on, as the current snapshot tells.
    pub fn order_delay(&self) -> Option<u32> {
        let slot = self.slot()?;
        self.current
            .as_ref()?
            .order_delays
            .iter()
            .find(|delay| delay.slot == slot)
            .map(|delay| delay.ticks)
    }

    /// The tick of the latest events folded in, a skipped tick's included.
    pub const fn last_event_tick(&self) -> Option<u32> {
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

    /// The waits the orders given started.
    pub const fn waits(&self) -> &LocalWaits {
        &self.waits
    }

    /// Whether a live unit of the stream's own side stands in the target's
    /// terrain cell or one next to it: the conservative proof that a change
    /// of trees there is one the seat could see.
    pub fn observes_locally(&self, target: bota_proto::Vec2) -> bool {
        let (Some(view), Some(team)) = (self.current.as_ref(), self.viewer()) else {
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
    /// stream (own side or full spectator/replay only).
    pub fn neutral_crafting(&self, slot: SlotId) -> Option<&bota_proto::NeutralCraftingView> {
        if let Some(viewer) = self.viewer()
            && self.current()?.player(slot)?.team != viewer
        {
            return None;
        }
        self.neutral.crafting(slot)
    }

    /// This seat's private neutral crafting state, if seated and neutral items are enabled.
    pub fn my_neutral_crafting(&self) -> Option<&bota_proto::NeutralCraftingView> {
        self.neutral.crafting(self.slot()?)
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
        &[bota_proto::ItemId],
        &[bota_proto::NeutralEnchantmentView],
    )> {
        let nc = self.my_neutral_crafting()?;
        if nc.artifacts.is_empty() {
            return None;
        }
        Some((nc.offer_tier?, &nc.artifacts, &nc.enchantments))
    }

    /// Equipped neutral artifact of the seat's disclosed hero body or fallen kit.
    pub fn neutral_slot(&self, slot: SlotId) -> Option<bota_proto::NeutralEquipmentView> {
        neutral::neutral_in_view(self.current()?, slot)
    }

    /// This seat's equipped neutral artifact.
    pub fn my_neutral_slot(&self) -> Option<bota_proto::NeutralEquipmentView> {
        self.neutral_slot(self.slot()?)
    }

    /// Item slot representation of a seat's equipped neutral artifact.
    pub fn neutral_item_view(&self, slot: SlotId) -> Option<bota_proto::ItemView> {
        neutral_as_item(self.neutral_slot(slot)?, slot)
    }

    /// This seat's equipped neutral artifact as an item slot.
    pub fn my_neutral_item_view(&self) -> Option<bota_proto::ItemView> {
        self.neutral_item_view(self.slot()?)
    }

    /// Whether a seat's neutral artifact toggle is active, when its runtime is disclosed.
    pub fn neutral_active(&self, slot: SlotId) -> Option<bool> {
        let equipment = self.neutral_slot(slot)?;
        equipment.mana_cost.map(|_| equipment.active)
    }

    /// Whether this seat may issue [`Order::Use`] for [`ItemSlot::NEUTRAL`] right now, using the
    /// shared [`crate::order_legality::OrderContext`] and [`bota_core`] item-use rules.
    pub fn can_use_neutral(&self, target: bota_proto::Target) -> crate::order_legality::Verdict {
        let enabled = self.statics.metadata().neutral_items;
        if !enabled {
            return crate::order_legality::Verdict::Illegal(
                bota_proto::RejectReason::NeutralItemsDisabled,
            );
        }
        let Some(slot) = self.slot() else {
            return crate::order_legality::Verdict::Unknown(
                crate::order_legality::UnknownReason::HiddenState,
            );
        };
        let Some(view) = self.current.as_ref() else {
            return crate::order_legality::Verdict::Unknown(
                crate::order_legality::UnknownReason::HiddenState,
            );
        };
        let Some(player) = view.players.iter().find(|p| p.slot == slot) else {
            return crate::order_legality::Verdict::Unknown(
                crate::order_legality::UnknownReason::HiddenState,
            );
        };
        crate::order_legality::OrderContext::new(
            view,
            player,
            map_of(self.statics.metadata().map),
            self.statics.metadata().rules,
            self.statics.catalogue(),
            self.statics.metadata().cheats,
        )
        .check_use_neutral(enabled, None, target, false)
    }

    /// Whether this seat may craft `(artifact, enchantment)` right now, using the shared
    /// [`bota_core::craft_neutral_refusal`] rule.
    pub fn can_craft_neutral(
        &self,
        artifact: u8,
        enchantment: u8,
    ) -> crate::order_legality::Verdict {
        let enabled = self.statics.metadata().neutral_items;
        if !enabled {
            return crate::order_legality::Verdict::Illegal(
                bota_proto::RejectReason::NeutralItemsDisabled,
            );
        }
        let Some(view) = self.current.as_ref() else {
            return crate::order_legality::Verdict::Unknown(
                crate::order_legality::UnknownReason::HiddenState,
            );
        };
        let clock = view
            .tick
            .saturating_add(view.clock.map_or(0, |shift| shift.game));
        let schedule = bota_core::rules::Schedule::of(self.statics.metadata().pregame_ticks);
        let game_seconds = bota_core::neutral_game_seconds(clock, schedule);
        crate::order_legality::craft_neutral_legality(
            enabled,
            game_seconds,
            self.my_neutral_crafting(),
            artifact,
            enchantment,
        )
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::order_legality::pseudo_queue::PseudoQueue;
    use bota_proto::{
        Angle, Attributes, CastView, EntityId, Fixed, HeroId, MapId, MatchInfo, ObjectiveSet,
        Order, Pick, PlayerView, RuneSet, SlotId, StatusFlags, Target, Team, TickMode, UnitKind,
        UnitView, Vec2, WorldView,
    };

    fn test_statics() -> Arc<MatchStatic> {
        MatchStatic::new(&test_match_info()).expect("statics")
    }

    pub(crate) fn test_match_info() -> MatchInfo {
        MatchInfo {
            match_id: 1,
            map: MapId(0),
            tick_rate: 30,
            trees: Vec::new(),
            terrain_cells: 128,
            terrain_rle: vec![(16384, 0x80)],
            opaque_cells: Vec::new(),
            mode: TickMode::Lockstep,
            picks: vec![Pick {
                slot: SlotId(0),
                team: Team::Radiant,
                hero: HeroId::PUDGE,
            }],
            shop: Vec::new(),
            fountains: [Vec2::ZERO; 2],
            secret_shops: Vec::new(),
            neutral_items: false,
            cheats: false,
            catalogue: bota_core::Catalogue::FULL.prefix(),
            rules: bota_proto::MatchRules {
                pregame_ticks: 0,
                shop_range: 0,
                objectives: ObjectiveSet::NONE,
                runes: RuneSet::NONE,
                universal_shop: false,
                ..bota_core::rules_for(MapId(0), bota_proto::RulePreset::SoloMid)
            },
        }
    }

    pub(crate) fn test_shop_zone(x: i32, y: i32) -> bota_proto::ShopZoneView {
        bota_proto::ShopZoneView {
            pos: Vec2::from_ints(x, y),
            corners: [
                Vec2::from_ints(x - 50, y - 50),
                Vec2::from_ints(x + 50, y - 50),
                Vec2::from_ints(x + 50, y + 50),
                Vec2::from_ints(x - 50, y + 50),
            ]
            .into(),
        }
    }

    pub(crate) fn unit_row(idx: u32, kind: UnitKind, hp: i32) -> UnitView {
        UnitView {
            activity: Default::default(),
            objective_ready: None,
            deny: None,
            barriers: Vec::new(),
            id: EntityId { idx, generation: 1 },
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
            attack_time: 1700,
            attack_point: 300,
            attack_speed: 100,
            attack_speed_fraction: 0,
            armor: Fixed::ZERO,
            magic_resist: Fixed::ZERO,
            status_resist: Fixed::ZERO,
            evasion: Fixed::ZERO,
            collision: Fixed::from_int(24),
            bound: Fixed::from_int(24),
            vision_radius: Some(Fixed::from_int(1800)),
            true_sight_radius: Some(Fixed::ZERO),
            statuses: StatusFlags::default(),
            attributes: Attributes::ZERO,
            primary: None,
            hero: (kind == UnitKind::Hero).then_some(HeroId::PUDGE),
            owner: Some(SlotId(0)),
            level: 1,
            abilities: Vec::new(),
            items: Vec::new(),
            effects: Vec::new(),
            town_portal: None,
            neutral_creep: None,
            cast: None,
            queue: Vec::new(),
            seen_by: None,
            hit_health: None,
            vision_grant: None,
            cast_rates: None,
            gathering: None,
            lit_for: None,
            forced: None,
            channel: None,
            creep_tier: None,
            action_phase: None,
            ability_layout_epoch: 0,
            active_item: None,
            controllable_by: None,
            is_illusion: false,
            model_team_override: None,
            neutral: None,
            control_host: None,
            template: None,
            summoned_by: None,
        }
    }

    pub(crate) fn view_at(tick: u32, units: Vec<UnitView>) -> WorldView {
        let hero_id = EntityId {
            idx: 1,
            generation: 1,
        };
        WorldView {
            tick,
            viewer: Some(Team::Radiant),
            units,
            players: vec![PlayerView {
                slot: SlotId(0),
                team: Team::Radiant,
                hero: HeroId::PUDGE,
                unit: Some(hero_id),
                level: 1,
                xp: 0,
                gold: Some(600),
                stash: Some(vec![None; 6]),
                kit: None,
                kills: 0,
                deaths: 0,
                assists: 0,
                respawn_left: 0,
                creep_score: None,
                seen_at: Some(tick),
                backpack: None,
                bought_back_at: None,
                buyback: None,
                upgrades: None,
                scepter_active: None,
                current_net_worth: None,
                courier_bag: None,
                courier_respawn_left: None,
                reliable_gold: None,
                abandoned: false,
                death_cost: None,
                death_time: None,
            }],
            ..Default::default()
        }
    }

    #[test]
    fn ingest_shared_snapshot_with_unit_observer_preserves_arc_pointer() {
        let mut session =
            ClientSession::seat(test_statics(), SlotId(0), None, SessionOptions::default())
                .expect("seat");
        let shared = Arc::new(view_at(1, vec![unit_row(1, UnitKind::Hero, 600)]));
        session
            .ingest_shared_snapshot(Arc::clone(&shared), &mut ())
            .expect("ingest shared");
        assert!(Arc::ptr_eq(
            &shared,
            session.current_arc().expect("current")
        ));
    }

    #[test]
    fn rejected_viewer_switch_keeps_the_previous_snapshot_and_tracks() {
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
        let previous = Arc::new(view_at(1, vec![hero.clone()]));
        session
            .ingest_shared_snapshot(Arc::clone(&previous), &mut ())
            .expect("initial snapshot");
        let next = WorldView {
            tick: 2,
            viewer: None,
            ..(*previous).clone()
        };
        assert!(matches!(
            session.ingest_snapshot(next, &mut Reject),
            Err(IngestError::Observer("snapshot rejected"))
        ));
        assert!(Arc::ptr_eq(session.current_arc().unwrap(), &previous));
        assert_eq!(session.team(), Team::Radiant);
        assert_eq!(
            session.entity(hero.id).map(|track| &track.unit),
            Some(&hero)
        );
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
                tick: u32,
                _: &[EventKind],
                source: EventSource,
            ) -> Result<(), Self::Error> {
                assert_eq!(source, EventSource::Skipped);
                assert_eq!(session.current().unwrap().tick, 1);
                assert!(session.entities().is_empty());
                if tick == 3 {
                    assert_eq!(session.last_event_tick(), Some(2));
                    assert_eq!(session.recent_events().back().unwrap().tick, 2);
                    return Err("second skipped tick rejected");
                }
                Ok(())
            }
        }

        let mut session = ClientSession::spectator(test_statics(), SessionOptions::default());
        let hero = unit_row(1, UnitKind::Hero, 600);
        let current = Arc::new(view_at(1, vec![hero.clone()]));
        session
            .ingest_shared_snapshot(Arc::clone(&current), &mut ())
            .unwrap();
        let before = session.clone();
        let mut next = view_at(4, vec![hero]);
        next.viewer = None;
        next.skipped_ticks = [2, 3]
            .map(|tick| bota_proto::SkippedTick {
                tick,
                events: Vec::new(),
            })
            .into();
        next.skipped_ticks[0].events.push(EventKind::Missed {
            source: None,
            target: next.units[0].id,
        });
        assert!(matches!(
            session.ingest_snapshot(next.clone(), &mut RejectSecond),
            Err(IngestError::Observer("second skipped tick rejected"))
        ));
        assert!(session == before, "failed skipped hook changed the session");
        assert!(Arc::ptr_eq(session.current_arc().unwrap(), &current));
        session.ingest_snapshot(next, &mut ()).unwrap();
        assert_eq!(session.last_event_tick(), Some(3));
    }

    #[test]
    fn rejecting_after_snapshot_preserves_order_confirmations_and_ack_state() {
        struct RejectAfter;
        impl Observer for RejectAfter {
            type Error = &'static str;

            fn after_snapshot(&mut self, session: &ClientSession) -> Result<(), Self::Error> {
                assert_eq!(session.current().unwrap().tick, 2);
                assert_eq!(session.confirmed_sequence(), 1);
                Err("folded snapshot rejected")
            }
        }

        let mut session =
            ClientSession::seat(test_statics(), SlotId(0), None, SessionOptions::default())
                .unwrap();
        let hero = unit_row(1, UnitKind::Hero, 600);
        session
            .ingest_snapshot(view_at(1, vec![hero.clone()]), &mut ())
            .unwrap();
        session.ingest_events(1, &[], &mut ()).unwrap();
        session
            .issue(IssuedOrder::hero(Order::Move {
                target: Target::None,
            }))
            .unwrap();
        let before = session.clone();
        let mut next = view_at(2, vec![hero]);
        next.order_delays.push(bota_proto::OrderDelayView {
            slot: SlotId(0),
            ticks: 1,
            settled: Some(bota_proto::OrderSettlement {
                connection: None,
                sequence: 1,
                seen: Some(1),
                tick: 2,
            }),
        });
        assert!(matches!(
            session.ingest(
                bota_proto::ServerMsg::Snapshot { view: next },
                &mut RejectAfter
            ),
            Err(IngestError::Observer("folded snapshot rejected"))
        ));
        assert!(session == before, "failed after hook changed the session");
        assert_eq!(session.end_turn(), Some(1));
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
        let previous = Arc::new(view_at(1, vec![hero.clone()]));
        session
            .ingest_shared_snapshot(Arc::clone(&previous), &mut ())
            .expect("initial snapshot");
        let next = view_at(2, vec![hero.clone()]);
        assert!(matches!(
            session.ingest_snapshot(next, &mut MoveOutsideMap),
            Err(IngestError::Session(SessionError::PositionDeltaOverflow(id))) if id == hero.id
        ));
        assert!(Arc::ptr_eq(session.current_arc().unwrap(), &previous));
        assert_eq!(
            session.entity(hero.id).map(|track| &track.unit),
            Some(&hero)
        );
        session
            .ingest_snapshot(view_at(2, vec![hero]), &mut ())
            .expect("the original tick is still available");
    }

    #[test]
    fn shared_snapshots_reset_the_rejection_stream_budget() {
        let mut session =
            ClientSession::seat(test_statics(), SlotId(0), None, SessionOptions::default())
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
                .ingest_shared_snapshot(Arc::new(view_at(tick, vec![hero.clone()])), &mut ())
                .expect("shared snapshot");
            session.ingest_events(tick, &[], &mut ()).expect("events");
        }
    }

    #[test]
    fn resume_omits_standing_orders_of_dead_or_missing_summons() {
        let mut session =
            ClientSession::seat(test_statics(), SlotId(0), None, SessionOptions::default())
                .expect("seat");
        let hero = unit_row(1, UnitKind::Hero, 600);
        let live_summon = unit_row(2, UnitKind::CreepNeutral, 400);
        let doomed_summon = unit_row(3, UnitKind::CreepNeutral, 400);
        session
            .ingest_snapshot(
                view_at(
                    1,
                    vec![hero.clone(), live_summon.clone(), doomed_summon.clone()],
                ),
                &mut (),
            )
            .expect("snap 1");
        session.ingest_events(1, &[], &mut ()).expect("events 1");
        let mv = Order::Move {
            target: Target::Pos(Vec2::from_ints(700, 700)),
        };
        session.issue(IssuedOrder::hero(mv)).expect("hero move");
        session
            .issue(IssuedOrder {
                unit: Some(live_summon.id),
                order: mv,
                queue: false,
            })
            .expect("live summon move");
        session
            .issue(IssuedOrder {
                unit: Some(doomed_summon.id),
                order: mv,
                queue: false,
            })
            .expect("doomed summon move");
        session
            .ingest_snapshot(view_at(2, vec![hero, live_summon.clone()]), &mut ())
            .expect("snap 2 without doomed summon");
        session.ingest_events(2, &[], &mut ()).expect("events 2");
        let resumed = session.resume().expect("resume");
        let units: Vec<Option<EntityId>> = resumed.iter().map(|o| o.unit).collect();
        assert_eq!(units, vec![None, Some(live_summon.id)]);
    }

    #[test]
    fn ledger_and_pseudo_queue_normalize_explicit_hero_id_to_primary_hero() {
        let mut hero = unit_row(1, UnitKind::Hero, 600);
        hero.statuses.bits |= StatusFlags::CASTING;
        hero.cast = Some(CastView {
            ability: Some(bota_proto::AbilityId::MEAT_HOOK),
            goes_off_in: 10,
        });
        let first = IssuedOrder::hero(Order::Move {
            target: Target::Pos(Vec2::from_ints(600, 600)),
        });
        let explicit = IssuedOrder {
            unit: Some(hero.id),
            order: Order::Move {
                target: Target::Pos(Vec2::from_ints(800, 800)),
            },
            queue: false,
        };
        let mut ledger = OrderLedger::default();
        ledger.bind_hero(Some(hero.id));
        ledger.record(1, first, false).unwrap();
        ledger.record(2, explicit, false).unwrap();
        assert_eq!(ledger.standing(None).unwrap().0, 2);
        assert_eq!(ledger.standing(Some(hero.id)).unwrap().0, 2);
        assert_eq!(ledger.standing_orders().len(), 1);

        let mut pq = PseudoQueue::default();
        pq.observe(Some(&hero), None);
        pq.give(1, first, 1, &hero);
        pq.give(2, explicit, 2, &hero);
        assert_eq!(pq.owed_for(None), pq.owed_for(Some(hero.id)));
        assert!(pq.waits(2));
    }

    #[test]
    fn skipped_ticks_use_incoming_snapshot_clock_and_viewer() {
        let mut session = ClientSession::spectator(test_statics(), SessionOptions::default());
        let hero = unit_row(1, UnitKind::Hero, 600);
        let mut snap = view_at(100, vec![hero]);
        snap.viewer = Some(Team::Radiant);
        snap.clock = Some(bota_proto::ClockShift { game: 500, day: 0 });
        snap.skipped_ticks.push(bota_proto::SkippedTick {
            tick: 99,
            events: vec![EventKind::Scan {
                team: Team::Radiant,
                charges: 0,
                next_charge_in: Some(100),
                radars: Vec::new(),
            }],
        });
        session.ingest_snapshot(snap, &mut ()).unwrap();
        let scan = session.scan(Team::Radiant).expect("scan tracked");
        // At game_tick = 100 + 500 = 600, next_charge_in was 100 at skipped game_tick = 99 + 500 = 599 -> 99 left!
        // With stale self.current() (None -> clock shift 0), skipped game_tick was 99, so 99 + 100 = 199 <= 600 -> wrongly recharged to 1!
        assert_eq!(
            scan.ledger.charges, 0,
            "skipped_ticks must compute game_tick against the incoming snapshot clock"
        );
    }

    #[test]
    fn session_rejects_messages_after_match_over() {
        let mut session = ClientSession::spectator(test_statics(), SessionOptions::default());
        let hero = unit_row(1, UnitKind::Hero, 600);
        session
            .ingest(
                ServerMsg::Snapshot {
                    view: view_at(1, vec![hero.clone()]),
                },
                &mut (),
            )
            .unwrap();
        session
            .ingest(
                ServerMsg::MatchOver {
                    winner: Team::Radiant,
                    stats: bota_proto::MatchStats {
                        duration: 1,
                        slots: Vec::new(),
                        leaves: Vec::new(),
                    },
                },
                &mut (),
            )
            .unwrap();
        let err = session
            .ingest(
                ServerMsg::Snapshot {
                    view: view_at(2, vec![hero]),
                },
                &mut (),
            )
            .unwrap_err();
        assert!(
            matches!(err, IngestError::Session(SessionError::Stream(_))),
            "post-MatchOver snapshot must be rejected, got {err:?}"
        );
    }
}
