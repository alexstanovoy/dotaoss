//! Bot-oriented tracking session wrapping [`dotaoss_client_sdk::ClientSession`].
//!
//! Keeps bounded entity tracks, velocity/direction history, activity clocks,
//! remembered hero/courier bodies, missile/loot tracks, and correlated item-use
//! refusals outside the lean core protocol client.

mod activity;
mod damage;
mod item_uses;
mod memory;
mod missiles;
mod team;
mod tracks;

use std::ops::Deref;
use std::sync::Arc;

use dotaoss_core::admission::Verdict;
use dotaoss_proto::{
    EntityId, FullRecord, HeroId, MatchInfo, Order, OrderFate, OutgoingOrder, PlayerId, QueueMode,
    RejectReason, ServerMsg, SideRecord, SlotId, Talents, Team, Tick, UnitView, WorldView,
};

use dotaoss_client_sdk::{
    ClientSession, IngestError, Ingested, IssueError, IssuedOrder, MatchStatic, Observer,
    ReadySeat, Seated, SessionDriver, SessionError, SessionOptions, SharedTeamView, SubmitError,
    upsert_bounded_body,
};

pub use activity::{Activity, ActivityClock, ActivityPhase, ActivityProfile, CurrentActivity};
pub use damage::{DamageSource, RecentDamage};
pub use dotaoss_client_sdk::{DEFAULT_FORGET_AFTER_TICKS, INSTANT_MOVE_DISTANCE, ObservedEvent};
pub use item_uses::{ItemUseRefusal, MAX_RECENT_REFUSALS, OrderRefusal, Refusal, RefusedBy};
pub use missiles::{LootTrack, MissileTrack};
pub use team::{SeatHeroTrack, TeamMemory};
pub use tracks::{
    AbilityCastObservation, AttackLaunchObservation, DamageObservation, DeathObservation,
    EntityTrack, ItemUseObservation, PossibleAttackLanded, VelocityEstimate,
};

use item_uses::ItemUses;

/// Tracks when each controlled body last sent a standing move or attack order,
/// so repeated orders that are no longer being carried out can be re-sent at bounded intervals.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct StandingClock {
    bodies: Vec<(Option<EntityId>, Option<u32>)>,
    hero: Option<EntityId>,
}

impl StandingClock {
    fn normalize(&self, unit: Option<EntityId>) -> Option<EntityId> {
        unit.filter(|id| Some(*id) != self.hero)
    }

    fn bind_hero(&mut self, hero: Option<EntityId>) {
        if self.hero != hero {
            if let Some(id) = hero
                && let Some(idx) = self.bodies.iter().position(|(key, _)| *key == Some(id))
            {
                let (_, moved) = self.bodies.remove(idx);
                let slot = upsert_bounded_body(&mut self.bodies, None, Option::is_none);
                *slot = moved;
            } else if let Some((_, entry)) = self.bodies.iter_mut().find(|(key, _)| key.is_none()) {
                *entry = None;
            }
            self.hero = hero;
        }
    }

    fn record(&mut self, tick: u32, order: &IssuedOrder) {
        let IssuedOrder::Unit {
            unit,
            order,
            queue: QueueMode::Now,
        } = order
        else {
            return;
        };
        if !matches!(
            order,
            Order::Move { .. } | Order::MoveDirection { .. } | Order::Attack { .. }
        ) {
            return;
        }
        let key = self.normalize(*unit);
        let slot = upsert_bounded_body(&mut self.bodies, key, Option::is_none);
        *slot = Some(tick);
    }

    fn sent_at(&self, unit: Option<EntityId>) -> Option<u32> {
        let key = self.normalize(unit);
        self.bodies
            .iter()
            .find(|(body, _)| *body == key)
            .and_then(|(_, entry)| *entry)
    }
}

/// A [`ClientSession`] paired with shared per-side [`TeamMemory`] and per-seat order tracking.
///
/// Teammates folded through [`Self::fold_shared_team_view`] share one [`Arc<TeamMemory>`] folded
/// once per tick per side, while each seat keeps only its own stream state (orders in flight,
/// refusals, standing resend clock, acknowledgements).
///
/// Dereferences to [`ClientSession`] so core protocol, view, shop, and
/// admission reads work directly on `&BotSession`.
#[derive(Clone, Debug, PartialEq)]
pub struct BotSession {
    session: ClientSession,
    memory: Option<Arc<TeamMemory>>,
    item_uses: ItemUses,
    standing_sent: StandingClock,
}

impl Deref for BotSession {
    type Target = ClientSession;

    #[inline]
    fn deref(&self) -> &ClientSession {
        &self.session
    }
}

/// A mutable seated bot session with a fixed observation for the duration of the borrow.
pub struct ReadyBotSeat<'a> {
    seat: ReadySeat<'a>,
    slot: SlotId,
    item_uses: &'a mut ItemUses,
    standing_sent: &'a mut StandingClock,
    bodies: [Option<EntityId>; 2],
}

impl ReadyBotSeat<'_> {
    /// Latest snapshot tick observed by this seat.
    #[must_use]
    pub const fn latest(&self) -> Tick {
        self.seat.latest()
    }

    /// Evaluates order admission against the current snapshot and in-flight pending orders.
    pub fn check(&self, command: &IssuedOrder) -> Result<Verdict, IssueError> {
        self.seat.check(command)
    }

    /// Validates `seen`, checks admission, calls `enqueue`, and commits the order if accepted.
    pub fn issue<E>(
        &mut self,
        command: IssuedOrder,
        seen: Tick,
        enqueue: impl FnOnce(&OutgoingOrder) -> Result<(), E>,
    ) -> Result<u32, SubmitError<E>> {
        match self.seat.issue(command.clone(), seen, enqueue) {
            Ok(seq) => {
                self.standing_sent.record(self.latest().index(), &command);
                self.item_uses
                    .record_sent(self.slot, seq, seen.index(), command, self.bodies);
                Ok(seq)
            }
            Err(SubmitError::Issue(IssueError::Refused(reason))) => {
                if self.seat.ledger().repeats(command.clone()) {
                    self.standing_sent.record(self.latest().index(), &command);
                }
                self.item_uses
                    .record_local(self.slot, seen.index(), command, reason, self.bodies);
                Err(SubmitError::Issue(IssueError::Refused(reason)))
            }
            Err(err) => Err(err),
        }
    }

    /// Transactional order submission without client-side admission refusal or pending-window cap.
    pub fn issue_unchecked<E>(
        &mut self,
        command: IssuedOrder,
        seen: Tick,
        enqueue: impl FnOnce(&OutgoingOrder) -> Result<(), E>,
    ) -> Result<u32, SubmitError<E>> {
        let seq = self.seat.issue_unchecked(command.clone(), seen, enqueue)?;
        self.standing_sent.record(self.latest().index(), &command);
        self.item_uses
            .record_sent(self.slot, seq, seen.index(), command, self.bodies);
        Ok(seq)
    }
}

impl SessionDriver for BotSession {
    fn from_client(session: ClientSession) -> Self {
        Self::new(session)
    }

    fn client(&self) -> &ClientSession {
        self.session()
    }

    fn bind_connection(&mut self, player: PlayerId) -> bool {
        BotSession::bind_connection(self, player)
    }

    fn resume(&mut self) -> Result<Vec<OutgoingOrder>, SessionError> {
        BotSession::resume(self)
    }

    fn ingest<O: Observer>(
        &mut self,
        msg: ServerMsg,
        obs: &mut O,
    ) -> Result<Ingested, IngestError<O::Error>> {
        BotSession::ingest(self, msg, obs)
    }
}

impl BotSession {
    /// Wraps an existing [`ClientSession`], seeding tracking caches from its retained `previous`
    /// and `current` snapshots together with each retained snapshot's own events in causal order.
    pub fn new(session: ClientSession) -> Self {
        let memory = Arc::new(TeamMemory::from_client_session(&session));
        let mut bot = Self {
            session,
            memory: Some(memory),
            item_uses: ItemUses::default(),
            standing_sent: StandingClock::default(),
        };
        if let Some(current) = bot.session.current_arc().cloned() {
            bot.sync_per_seat_post_tick(&current.view);
        }
        bot
    }

    /// Creates a seated bot session for one stream.
    pub fn seat(
        statics: Arc<MatchStatic>,
        slot: SlotId,
        hero: Option<HeroId>,
        options: SessionOptions,
    ) -> Result<Self, SessionError> {
        Ok(Self::new(ClientSession::seat(
            statics, slot, hero, options,
        )?))
    }

    /// Creates a spectator / replay bot session.
    pub fn spectator(statics: Arc<MatchStatic>, options: SessionOptions) -> Self {
        Self::new(ClientSession::spectator(statics, options))
    }

    /// Creates a seated bot session verified against `seated` and `info`.
    pub fn start(
        seated: &Seated,
        info: &MatchInfo,
        options: SessionOptions,
    ) -> Result<Self, SessionError> {
        Ok(Self::new(ClientSession::start(seated, info, options)?))
    }

    /// Underlying core protocol session.
    #[inline]
    pub const fn session(&self) -> &ClientSession {
        &self.session
    }

    /// Shared per-side observation memory held behind an [`Arc`].
    #[inline]
    pub fn team_memory(&self) -> Option<&Arc<TeamMemory>> {
        self.memory.as_ref()
    }

    /// Rebinds this session after a reconnect, clearing item-use correlation when the connection changed.
    #[must_use]
    pub fn bind_connection(&mut self, player: PlayerId) -> bool {
        if self.session.bind_connection(player) {
            self.item_uses = ItemUses::default();
            self.standing_sent = StandingClock::default();
            true
        } else {
            false
        }
    }

    /// Under [`dotaoss_client_sdk::AckPolicy::AfterTurn`], the tick to acknowledge now.
    pub fn end_turn(&mut self) -> Option<Tick> {
        self.session.end_turn()
    }

    /// Picks the match up again on a fresh connection.
    pub fn resume(&mut self) -> Result<Vec<OutgoingOrder>, SessionError> {
        self.session.resume()
    }

    /// Borrows this seat for transactional order admission and issuance.
    pub fn seated(&mut self) -> Result<ReadyBotSeat<'_>, IssueError> {
        let slot = self.session.slot().ok_or(IssueError::NotSeated)?;
        let bodies = self.item_bodies();
        let seat = self.session.seated()?;
        Ok(ReadyBotSeat {
            seat,
            slot,
            item_uses: &mut self.item_uses,
            standing_sent: &mut self.standing_sent,
            bodies,
        })
    }

    /// Folds one server message in.
    pub fn ingest<O: Observer>(
        &mut self,
        msg: ServerMsg,
        obs: &mut O,
    ) -> Result<Ingested, IngestError<O::Error>> {
        match msg {
            ServerMsg::Tick(record) => self.ingest_tick(*record, obs),
            ServerMsg::Spectate(record) => self.ingest_spectate(*record, obs),
            ServerMsg::Resumed {
                committed,
                fates,
                baseline,
            } => self.ingest_resumed(committed, fates, *baseline, obs),
            other => {
                let ingested = self.session.ingest(other, obs)?;
                match &ingested {
                    Ingested::Rejected { seq, reason } => {
                        let told = self.session.tick().unwrap_or(Tick::ZERO);
                        self.item_uses.reject(*seq, *reason, told);
                    }
                    Ingested::Passed(msg)
                        if matches!(
                            msg.as_ref(),
                            ServerMsg::Heard(_) | ServerMsg::WorkshopCastability(_)
                        ) =>
                    {
                        if let Some(mem) = self.memory.as_mut()
                            && Arc::strong_count(mem) == 1
                        {
                            Arc::make_mut(mem).sync_from_session(&self.session);
                        }
                    }
                    _ => {}
                }
                Ok(ingested)
            }
        }
    }

    fn ingest_resumed<O: Observer>(
        &mut self,
        committed: u32,
        fates: Vec<OrderFate>,
        baseline: SideRecord,
        obs: &mut O,
    ) -> Result<Ingested, IngestError<O::Error>> {
        let memory = self.memory.as_deref();
        let mut changed = false;
        let ingested = self.session.ingest_resumed_checked(
            committed,
            fates,
            baseline,
            obs,
            |validated, viewer_changed| {
                changed = viewer_changed;
                if !viewer_changed && let Some(memory) = memory {
                    memory.validate_position_deltas(validated)?;
                }
                Ok(())
            },
        )?;
        if let Some(current) = self.session.current_arc().cloned() {
            let mem = ensure_memory(&mut self.memory, &self.session);
            let same_tick = mem.tick() == Some(current.tick);
            mem.fold_record(Arc::clone(&current), changed, same_tick);
            mem.sync_from_session(&self.session);
            self.sync_per_seat_post_tick(&current.view);
        }
        Ok(ingested)
    }

    /// Folds one atomic team tick record in, moving it into the session.
    pub fn ingest_tick<O: Observer>(
        &mut self,
        record: SideRecord,
        obs: &mut O,
    ) -> Result<Ingested, IngestError<O::Error>> {
        self.ingest_shared_tick(Arc::new(record), obs)
    }

    /// Folds a shared [`Arc<SideRecord>`] tick in.
    pub fn ingest_shared_tick<O: Observer>(
        &mut self,
        record: Arc<SideRecord>,
        obs: &mut O,
    ) -> Result<Ingested, IngestError<O::Error>> {
        let memory = self.memory.as_deref();
        let mut changed = false;
        let ingested =
            self.session
                .ingest_shared_tick_checked(record, obs, |validated, viewer_changed| {
                    changed = viewer_changed;
                    if !viewer_changed && let Some(memory) = memory {
                        memory.validate_position_deltas(validated)?;
                    }
                    Ok(())
                })?;
        self.fold_ingested_tick(&ingested, changed);
        Ok(ingested)
    }

    /// Folds an atomic full-map spectator tick record in.
    pub fn ingest_spectate<O: Observer>(
        &mut self,
        record: FullRecord,
        obs: &mut O,
    ) -> Result<Ingested, IngestError<O::Error>> {
        let memory = self.memory.as_deref();
        let mut changed = false;
        let ingested =
            self.session
                .ingest_spectate_checked(record, obs, |validated, viewer_changed| {
                    changed = viewer_changed;
                    if !viewer_changed && let Some(memory) = memory {
                        memory.validate_position_deltas(validated)?;
                    }
                    Ok(())
                })?;
        self.fold_ingested_tick(&ingested, changed);
        Ok(ingested)
    }

    /// Folds an immutable in-process team projection for this single seat.
    pub fn ingest_shared_team_view(
        &mut self,
        shared: &SharedTeamView,
    ) -> Result<Ingested, SessionError> {
        let memory = self.memory.as_deref();
        let mut changed = false;
        let ingested =
            self.session
                .ingest_shared_team_view_checked(shared, |validated, viewer_changed| {
                    changed = viewer_changed;
                    if !viewer_changed && let Some(memory) = memory {
                        memory.validate_position_deltas(validated)?;
                    }
                    Ok(())
                })?;
        self.fold_ingested_tick(&ingested, changed);
        Ok(ingested)
    }

    /// Folds one validated [`SharedTeamView`] once for all `seats` (indices into `sessions`),
    /// sharing a single [`Arc<TeamMemory>`] across the whole side.
    ///
    /// Each seat still validates and updates its own per-seat protocol stream state (orders in
    /// flight, ledger, refusals, standing clock, acknowledgements), while entity tracks,
    /// remembered bodies, missile/loot tracks, and activity clocks fold once in place.
    pub fn fold_shared_team_view(
        sessions: &mut [Self],
        seats: &[usize],
        shared: &SharedTeamView,
    ) -> Result<(), (usize, SessionError)> {
        let Some(&first_idx) = seats.first() else {
            return Ok(());
        };
        let first_viewer_changed = sessions[first_idx]
            .session
            .current()
            .is_some_and(|prev| prev.viewer != shared.record().view.viewer);
        if !first_viewer_changed && let Some(memory) = sessions[first_idx].memory.as_deref() {
            memory
                .validate_position_deltas(&shared.record().view)
                .map_err(|err| (first_idx, err))?;
        }

        let mut first_ingested = None;
        let mut viewer_changed = false;
        for &seat in seats {
            let mut seat_viewer_changed = false;
            let ingested = sessions[seat]
                .session
                .ingest_shared_team_view_checked(shared, |_, changed| {
                    seat_viewer_changed = changed;
                    Ok(())
                })
                .map_err(|err| (seat, err))?;
            if seat == first_idx {
                first_ingested = Some(ingested);
                viewer_changed = seat_viewer_changed;
            }
        }

        // Detach sibling Arc references so Arc::make_mut mutates in place without cloning
        // whenever no external reader (such as an overdue worker) still holds the previous tick.
        let mut shared_mem = sessions[first_idx].memory.take();
        for &seat in &seats[1..] {
            sessions[seat].memory = None;
        }
        let mem = shared_mem.get_or_insert_with(|| {
            Arc::new(TeamMemory::new(
                Arc::clone(sessions[first_idx].session.statics()),
                Some(shared.team()),
                sessions[first_idx].session.options().forget_after_ticks,
            ))
        });
        if let Some(current) = sessions[first_idx].session.current_arc().cloned() {
            match first_ingested {
                Some(Ingested::Tick { .. }) => {
                    let team_mem = Arc::make_mut(mem);
                    team_mem.fold_record(current, viewer_changed, false);
                    team_mem.sync_from_session(&sessions[first_idx].session);
                }
                Some(Ingested::Paused { .. }) => {
                    let team_mem = Arc::make_mut(mem);
                    team_mem.fold_record(current, viewer_changed, true);
                    team_mem.sync_from_session(&sessions[first_idx].session);
                }
                _ => {}
            }
        }
        for &seat in &seats[1..] {
            sessions[seat].memory = Some(Arc::clone(mem));
        }
        sessions[first_idx].memory = shared_mem;

        if matches!(first_ingested, Some(Ingested::Tick { .. }))
            || (matches!(first_ingested, Some(Ingested::Paused { .. })) && viewer_changed)
        {
            let view = &shared.record().view;
            for &seat in seats {
                sessions[seat].sync_per_seat_post_tick(view);
            }
        }
        Ok(())
    }

    /// Syncs per-side auxiliary caches (`workshop_castability`, `recent_team_lines`) across
    /// teammates that share one [`Arc<TeamMemory>`] after post-tick non-tick messages.
    pub fn sync_shared_team_memory(sessions: &mut [Self], seats: &[usize]) {
        let Some(&first_idx) = seats.first() else {
            return;
        };
        let mut shared_mem = sessions[first_idx].memory.take();
        for &seat in &seats[1..] {
            sessions[seat].memory = None;
        }
        if let Some(mem) = shared_mem.as_mut() {
            Arc::make_mut(mem).sync_from_session(&sessions[first_idx].session);
            for &seat in &seats[1..] {
                sessions[seat].memory = Some(Arc::clone(mem));
            }
        }
        sessions[first_idx].memory = shared_mem;
    }

    fn fold_ingested_tick(&mut self, ingested: &Ingested, viewer_changed: bool) {
        if let Some(current) = self.session.current_arc().cloned() {
            let mem = ensure_memory(&mut self.memory, &self.session);
            match ingested {
                Ingested::Tick { .. } => {
                    let view = Arc::clone(&current);
                    mem.fold_record(current, viewer_changed, false);
                    mem.sync_from_session(&self.session);
                    self.sync_per_seat_post_tick(&view.view);
                }
                Ingested::Paused { .. } => {
                    let view = Arc::clone(&current);
                    mem.fold_record(current, viewer_changed, true);
                    if viewer_changed {
                        mem.sync_from_session(&self.session);
                        self.sync_per_seat_post_tick(&view.view);
                    }
                }
                _ => {}
            }
        }
    }

    /// Rolls back an order the server refused.
    pub fn ingest_rejection(&mut self, seq: u32, reason: RejectReason) -> Ingested {
        let told = self.session.tick().unwrap_or(Tick::ZERO);
        self.item_uses.reject(seq, reason, told);
        self.session.ingest_rejection(seq, reason)
    }

    /// Tick when `unit`'s current standing move or attack was last sent, if tracked.
    pub(crate) fn standing_sent_at(&self, unit: Option<EntityId>) -> Option<u32> {
        self.standing_sent.sent_at(unit)
    }

    fn item_bodies(&self) -> [Option<EntityId>; 2] {
        [
            self.session.own_player().and_then(|player| player.unit),
            self.session.own_courier().map(|unit| unit.id),
        ]
    }

    fn sync_per_seat_post_tick(&mut self, view: &WorldView) {
        self.item_uses.bind(self.item_bodies());
        self.item_uses
            .prune_settled(self.session.pending_orders().confirmed_through());
        let hero_body = self
            .session
            .own_player()
            .and_then(|player| player.unit)
            .filter(|id| view.unit(*id).is_some_and(|unit| unit.hp > 0));
        self.standing_sent.bind_hero(hero_body);
    }

    /// Recent refused orders for this seat, from both local admission checks and server rejections.
    pub fn refusals(&self) -> &[OrderRefusal] {
        self.item_uses.all_refusals()
    }

    /// Typed bot-order refusals for this seat, with origin (`Check` or `Server`) and ticks.
    pub fn order_refusals(&self) -> &[Refusal] {
        self.item_uses.typed_refusals()
    }

    /// Monotonic count of typed bot-order refusals ever recorded on this seat.
    pub const fn order_refusals_total(&self) -> u64 {
        self.item_uses.typed_refusals_total()
    }

    /// Refusal of each body's latest unqueued item request, correlated by its sequence.
    pub fn item_use_refusals(&self) -> [Option<ItemUseRefusal>; 2] {
        self.item_uses.refusals()
    }

    /// The learned talents last told of a tracked hero; empty for an untracked entity.
    #[inline]
    pub fn talents_of(&self, id: EntityId) -> Talents {
        self.memory
            .as_deref()
            .map_or_default(|memory| memory.talents_of(id))
    }

    /// One remembered entity by its full opaque handle.
    #[inline]
    pub fn entity(&self, id: EntityId) -> Option<&EntityTrack> {
        self.memory.as_deref()?.entity(id)
    }

    /// All remembered entities, sorted by full opaque handle.
    #[inline]
    pub fn entities(&self) -> &[EntityTrack] {
        self.memory.as_deref().map_or(&[], TeamMemory::entities)
    }

    /// What is known of a unit and how many ticks ago that was true: it in
    /// view, else the entity's track, else the body its seat last had.
    #[inline]
    pub fn known(&self, id: EntityId) -> Option<(&UnitView, u32)> {
        self.memory.as_deref()?.known(id)
    }

    /// The body a seat last stood in, whether or not it still stands.
    pub fn body_of(&self, slot: SlotId) -> Option<EntityId> {
        self.memory.as_deref()?.body_of(slot)
    }

    /// The courier a seat last had, whether or not it stands.
    pub fn courier_of(&self, slot: SlotId) -> Option<EntityId> {
        self.memory.as_deref()?.courier_of(slot)
    }

    /// Live projectiles, sorted by handle.
    #[inline]
    pub fn missiles(&self) -> &[MissileTrack] {
        self.memory.as_deref().map_or(&[], TeamMemory::missiles)
    }

    /// Items on the ground, sorted by handle.
    #[inline]
    pub fn loot(&self) -> &[LootTrack] {
        self.memory.as_deref().map_or(&[], TeamMemory::loot)
    }

    /// Boss lair respawn status inferred from public deaths and team evidence.
    pub fn lair_status(&self, index: u8, viewer: Option<Team>) -> Option<crate::lair::LairStatus> {
        crate::lair::lair_status(&self.session, index, viewer)
    }
}

/// One item in a seat's local message stream when folding teammates together via
/// [`fold_local_streams`].
pub enum LocalStreamMsg<'a> {
    Tick(&'a Arc<SideRecord>),
    Wire(&'a ServerMsg),
}

struct TickGroup {
    first_seat: usize,
    ptr: *const SideRecord,
    seats: [usize; dotaoss_proto::limits::MAX_SEATS],
    len: usize,
}

/// Folds per-seat local streams where teammates share `Arc<SideRecord>` tick frames,
/// validating each side's view once and folding [`TeamMemory`] once per side per tick.
pub fn fold_local_streams<M>(
    sessions: &mut [BotSession],
    streams: &[Vec<M>],
    classify: impl Fn(&M) -> LocalStreamMsg<'_>,
) -> Result<(), (usize, SessionError)> {
    const MAX_SEATS: usize = dotaoss_proto::limits::MAX_SEATS;
    let seat_count = sessions.len().min(streams.len()).min(MAX_SEATS);
    let mut cursors = [0usize; MAX_SEATS];
    let mut dirty_sides = [false; 2];
    loop {
        for seat in 0..seat_count {
            while let Some(msg) = streams[seat].get(cursors[seat]) {
                let LocalStreamMsg::Wire(wire) = classify(msg) else {
                    break;
                };
                let sync_needed = matches!(
                    wire,
                    ServerMsg::Heard(_) | ServerMsg::WorkshopCastability(_)
                );
                sessions[seat]
                    .ingest(wire.clone(), &mut ())
                    .map_err(|err| match err {
                        IngestError::Session(e) => (seat, e),
                    })?;
                if sync_needed && let Some(side) = dotaoss_core::side_index(sessions[seat].team()) {
                    dirty_sides[side] = true;
                }
                cursors[seat] += 1;
            }
        }

        let mut groups = [
            TickGroup {
                first_seat: 0,
                ptr: std::ptr::null(),
                seats: [0; MAX_SEATS],
                len: 0,
            },
            TickGroup {
                first_seat: 0,
                ptr: std::ptr::null(),
                seats: [0; MAX_SEATS],
                len: 0,
            },
        ];
        let mut group_count = 0usize;
        let mut extra_ticks: Vec<(usize, Arc<SideRecord>)> = Vec::new();
        for seat in 0..seat_count {
            let Some(msg) = streams[seat].get(cursors[seat]) else {
                continue;
            };
            let LocalStreamMsg::Tick(record) = classify(msg) else {
                continue;
            };
            let ptr = Arc::as_ptr(record);
            if let Some(group) = groups[..group_count].iter_mut().find(|g| g.ptr == ptr) {
                group.seats[group.len] = seat;
                group.len += 1;
            } else if group_count < groups.len() {
                let mut seats = [0; MAX_SEATS];
                seats[0] = seat;
                groups[group_count] = TickGroup {
                    first_seat: seat,
                    ptr,
                    seats,
                    len: 1,
                };
                group_count += 1;
            } else {
                extra_ticks.push((seat, Arc::clone(record)));
            }
        }
        if group_count == 0 && extra_ticks.is_empty() {
            break;
        }
        for group in &groups[..group_count] {
            if let Some(msg) = streams[group.first_seat].get(cursors[group.first_seat])
                && let LocalStreamMsg::Tick(record) = classify(msg)
            {
                let shared =
                    SharedTeamView::new(sessions[group.first_seat].statics(), Arc::clone(record))
                        .map_err(|err| (group.first_seat, err))?;
                BotSession::fold_shared_team_view(sessions, &group.seats[..group.len], &shared)?;
                if let Some(side) = dotaoss_core::side_index(shared.team()) {
                    dirty_sides[side] = false;
                }
            }
            for &seat in &group.seats[..group.len] {
                cursors[seat] += 1;
            }
        }
        for (seat, record) in extra_ticks {
            let shared =
                SharedTeamView::new(sessions[seat].statics(), record).map_err(|err| (seat, err))?;
            BotSession::fold_shared_team_view(sessions, &[seat], &shared)?;
            cursors[seat] += 1;
        }
    }

    for (side, &dirty) in dirty_sides.iter().enumerate() {
        if dirty {
            let mut side_seats = [0usize; MAX_SEATS];
            let mut len = 0usize;
            for (seat, session) in sessions.iter().enumerate() {
                if dotaoss_core::side_index(session.team()) == Some(side) {
                    side_seats[len] = seat;
                    len += 1;
                }
            }
            BotSession::sync_shared_team_memory(sessions, &side_seats[..len]);
        }
    }
    Ok(())
}

fn ensure_memory<'a>(
    memory: &'a mut Option<Arc<TeamMemory>>,
    session: &ClientSession,
) -> &'a mut TeamMemory {
    let viewer = session
        .slot()
        .map(|_| session.team())
        .or_else(|| session.current().and_then(|view| view.viewer));
    let mem = memory.get_or_insert_with(|| {
        Arc::new(TeamMemory::new(
            Arc::clone(session.statics()),
            viewer,
            session.options().forget_after_ticks,
        ))
    });
    Arc::make_mut(mem)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::lasthit::{HitRange, next_hit_raised};
    use crate::pseudo_queue::PseudoQueue;
    pub(crate) use dotaoss_client_sdk::test_fixtures::{
        side_record, side_record_with_events, test_match_info, unit_row, view_at,
    };
    use dotaoss_proto::{
        ActionPhase, Beat, EventKind, Fixed, Inflictor, ItemId, ItemSlot, ItemView, OwnItemView,
        Target, Ticks, UnitActionView, UnitKind, Vec2,
    };

    #[test]
    fn bot_session_new_keeps_hero_visible_after_buyback_in_recent_event_window() {
        let statics = MatchStatic::new(&test_match_info()).unwrap();
        let mut client =
            ClientSession::seat(statics, SlotId::of::<0>(), None, SessionOptions::default())
                .unwrap();
        let hero = unit_row(1, UnitKind::Hero, 600);
        let hero_id = hero.id;
        // Tick 1: hero alive then dies.
        client
            .ingest_tick(
                side_record_with_events(
                    view_at(1, vec![hero.clone()]),
                    vec![EventKind::Died {
                        unit: hero_id,
                        killer: None,
                        denied: false,
                        assists: 0,
                        credited_hero: None,
                        pose: None,
                        audience: None,
                    }],
                ),
                &mut (),
            )
            .unwrap();
        // Tick 2: hero dead (absent).
        let mut dead_view = view_at(2, vec![]);
        dead_view.players[0].unit = None;
        dead_view.players[0].respawn_left = Ticks::new(10);
        client.ingest_tick(side_record(dead_view), &mut ()).unwrap();
        // Tick 3: hero buys back and stands alive in current view.
        client
            .ingest_tick(side_record(view_at(3, vec![hero])), &mut ())
            .unwrap();

        let bot = BotSession::new(client);
        let track = bot.entity(hero_id).expect("tracked hero");
        assert!(track.visible, "bought-back hero must stay visible");
        assert!(track.last_death.is_none());
    }

    fn spectator() -> BotSession {
        BotSession::spectator(
            MatchStatic::new(&test_match_info()).unwrap(),
            SessionOptions::default(),
        )
    }

    fn full_view(tick: u32, units: Vec<UnitView>) -> WorldView {
        let mut view = view_at(tick, units);
        view.viewer = None;
        view.players[0].unit = view
            .units
            .iter()
            .find(|u| u.kind == UnitKind::Hero)
            .map(|u| u.id);
        view
    }

    fn full_record(view: WorldView) -> FullRecord {
        FullRecord::new(view.tick, view, Vec::new())
    }

    #[test]
    fn a_seat_is_known_by_the_last_body_it_stood_in() {
        let mut session = spectator();
        for (idx, start, end) in [(1, 10, 60), (2, 600, 601)] {
            let hero = unit_row(idx, UnitKind::Hero, 600);
            let id = hero.id;
            session
                .ingest_spectate(full_record(full_view(start, vec![hero])), &mut ())
                .unwrap();
            session
                .ingest_spectate(full_record(full_view(end, vec![])), &mut ())
                .unwrap();
            assert_eq!(session.body_of(SlotId::of::<0>()), Some(id));
            assert_eq!(session.body_of(SlotId::of::<1>()), None);
            let (held, stale) = session.known(id).expect("remember the last body");
            assert_eq!((held.id, stale), (id, end - start));
        }
    }

    #[test]
    fn a_thousand_heroes_of_one_seat_leave_one_memory_after_expiry() {
        let mut session = spectator();
        let units = (1..=1000)
            .map(|idx| unit_row(idx, UnitKind::Hero, 600))
            .collect();
        let mut snapshot = full_view(1, units);
        let ids: Vec<_> = snapshot.units.iter().map(|body| body.id).collect();
        snapshot.players[0].unit = None;
        session
            .ingest_spectate(full_record(snapshot), &mut ())
            .unwrap();
        session
            .ingest_spectate(full_record(full_view(2000, vec![])), &mut ())
            .unwrap();
        assert_eq!(
            ids.iter()
                .filter(|id| session.known(**id).is_some())
                .count(),
            1
        );
    }

    #[test]
    fn item_use_refusal_retains_exact_seen_tick() {
        let statics = MatchStatic::new(&test_match_info()).unwrap();
        let mut player =
            BotSession::seat(statics, SlotId::of::<0>(), None, SessionOptions::default()).unwrap();
        let mut hero = unit_row(1, UnitKind::Hero, 600);
        hero.items = vec![Some(ItemView {
            expires_in: None,
            level: 1,
            id: ItemId::PHASE_BOOTS,
            charges: None,
            mode: None,
            aim: Some(dotaoss_proto::Aim::Own),
            owner: SlotId::of::<0>(),
            dispenser: None,
            rune: None,
            on: None,
            own: Some(OwnItemView::default()),
        })];
        player
            .ingest_tick(side_record(view_at(50, vec![hero.clone()])), &mut ())
            .unwrap();
        let seq = player
            .seated()
            .unwrap()
            .issue(
                IssuedOrder::hero(Order::Use {
                    slot: ItemSlot::of::<0>(),
                    target: Target::None,
                }),
                Tick::new(45),
                |_| Ok::<_, ()>(()),
            )
            .unwrap();
        player
            .ingest(
                ServerMsg::OrderRejected {
                    seq,
                    reason: RejectReason::OnCooldown,
                },
                &mut (),
            )
            .unwrap();
        let refusal = player.item_use_refusals()[0]
            .as_ref()
            .expect("recorded item use refusal")
            .clone();
        assert_eq!(refusal.sequence, seq);
        assert_eq!(refusal.issued_at, 45);
        assert_eq!(refusal.reason, RejectReason::OnCooldown);
    }

    #[test]
    fn malformed_position_delta_keeps_previous_tracks_across_gap() {
        struct MoveOutsideMap;
        impl Observer for MoveOutsideMap {
            type Error = core::convert::Infallible;

            fn prepare(&mut self, view: &mut WorldView) -> Result<(), Self::Error> {
                view.units[0].pos.x = Fixed { raw: i32::MIN };
                Ok(())
            }
        }

        let mut session = spectator();
        let hero = unit_row(1, UnitKind::Hero, 600);
        session
            .ingest_tick(side_record(view_at(1, vec![hero.clone()])), &mut ())
            .expect("initial");
        // Unit leaves sight at tick 2, then returns at tick 3 with overflowing delta.
        let mut unseen = view_at(2, vec![]);
        unseen.players[0].unit = None;
        session
            .ingest_tick(side_record(unseen), &mut ())
            .expect("unseen");
        let next = view_at(3, vec![hero.clone()]);
        assert!(matches!(
            session.ingest_tick(side_record(next), &mut MoveOutsideMap),
            Err(IngestError::Session(SessionError::PositionDeltaOverflow(id))) if id == hero.id
        ));
        assert_eq!(
            session.entity(hero.id).map(|track| &track.unit),
            Some(&hero)
        );
    }

    #[test]
    fn pseudo_queue_normalizes_explicit_hero_id_to_primary_hero() {
        let mut hero = unit_row(1, UnitKind::Hero, 600);
        hero.action = Some(UnitActionView {
            began: Tick::new(0),
            phase: ActionPhase::CastPoint,
            phase_zero: Beat::ZERO,
            inflictor: Some(Inflictor::Ability(dotaoss_proto::AbilityId::MEAT_HOOK)),
        });
        let first = IssuedOrder::hero(Order::Move {
            target: dotaoss_proto::NavTarget::Pos(Vec2::from_ints(600, 600)),
        });
        let explicit = IssuedOrder::unit(
            Some(hero.id),
            Order::Move {
                target: dotaoss_proto::NavTarget::Pos(Vec2::from_ints(800, 800)),
            },
        );
        let mut pq = PseudoQueue::default();
        pq.observe(Some(&hero), None);
        pq.give(1, first, 1, &hero);
        pq.give(2, explicit, 2, &hero);
        assert_eq!(pq.owed_for(None), pq.owed_for(Some(hero.id)));
        assert!(pq.waits(2));
    }

    #[test]
    fn next_hit_matches_server_and_handles_extreme_damage() {
        let boots = || ItemView {
            expires_in: None,
            level: 1,
            id: ItemId::BOOTS,
            charges: None,
            mode: None,
            aim: None,
            owner: SlotId::of::<0>(),
            dispenser: None,
            rune: None,
            on: None,
            own: Some(OwnItemView::default()),
        };
        let blade = |mute_left| {
            let mut item = ItemView {
                id: ItemId::QUELLING_BLADE,
                ..boots()
            };
            item.set_mute_left(Ticks::new(mute_left));
            item
        };
        let next_hit = |attacker: &UnitView, target: &UnitView| {
            next_hit_raised(attacker, target, target.armor, 0)
        };
        let mut hero = unit_row(1, UnitKind::Hero, 600);
        hero.attack_damage = 45;
        hero.attack_damage_min = 40;
        hero.attack_damage_max = 50;
        hero.items = vec![
            Some(blade(0)),
            Some(blade(30)),
            Some(blade(0)),
            None,
            None,
            None,
            Some(blade(0)),
        ];
        let mut creep = unit_row(1, UnitKind::CreepMelee, 600);
        creep.team = Team::Dire;
        creep.armor = Fixed::from_int(2);
        assert_eq!(
            next_hit(&hero, &creep),
            HitRange {
                least: 42,
                mid: 47,
                most: 51,
            }
        );
        let mut fiend = hero.clone();
        fiend.hero = Some(HeroId::SHADOW_FIEND);
        assert_eq!(
            next_hit(&fiend, &creep),
            HitRange {
                least: 39,
                mid: 43,
                most: 48,
            }
        );
        let mut tower = creep.clone();
        tower.kind = UnitKind::Tower;
        tower.armor = Fixed::ZERO;
        assert_eq!(
            next_hit(&hero, &tower),
            HitRange {
                least: 20,
                mid: 22,
                most: 25,
            }
        );
        let mut extreme = unit_row(2, UnitKind::CreepMelee, 600);
        extreme.attack_damage_min = i32::MAX;
        extreme.attack_damage = i32::MAX;
        extreme.attack_damage_max = i32::MAX;
        let hit = next_hit_raised(&extreme, &creep, Fixed::ZERO, i32::MAX);
        assert!(hit.least <= hit.most);
    }

    #[test]
    fn bot_spectator_view_as_during_pause_refolds_tracks_cleanly() {
        let mut session = spectator();
        let rad = unit_row(1, UnitKind::Hero, 600);
        let mut dire = unit_row(2, UnitKind::CreepMelee, 600);
        dire.team = Team::Dire;
        dire.owner = None;
        dire.hero = None;

        let mut full_v1 = view_at(1, vec![rad.clone(), dire.clone()]);
        full_v1.viewer = None;
        session
            .ingest(
                ServerMsg::Spectate(Box::new(dotaoss_proto::FullRecord::new(
                    Tick::new(1),
                    full_v1,
                    Vec::new(),
                ))),
                &mut (),
            )
            .expect("tick 1 whole map");
        assert!(session.entity(dire.id).is_some(), "Dire tracked initially");

        let pause = dotaoss_proto::PauseView {
            paused_by: Some(SlotId::of::<0>()),
            resume_countdown: Ticks::ZERO,
            unpause_lock: Ticks::new(30),
        };
        let mut rad_paused = view_at(1, vec![rad.clone()]);
        rad_paused.viewer = Some(Team::Radiant);
        rad_paused.pause = Some(pause);
        session
            .ingest(ServerMsg::Tick(Box::new(side_record(rad_paused))), &mut ())
            .expect("ViewAs during pause must succeed for BotSession spectator");
        assert!(
            session.entity(dire.id).is_none(),
            "Dire track from whole-map view must be cleared after ViewAs to Radiant during pause"
        );
        assert!(session.entity(rad.id).is_some(), "Radiant remains tracked");
    }

    #[test]
    fn resumed_preserves_team_memory_across_reconnect_and_same_tick() {
        let mut info = test_match_info();
        let enemy_slot = SlotId::of::<1>();
        info.picks.push(dotaoss_proto::Pick {
            slot: enemy_slot,
            team: Team::Dire,
            hero: HeroId::LINA,
        });
        let statics = MatchStatic::new(&info).unwrap();
        let mut session = BotSession::seat(
            Arc::clone(&statics),
            SlotId::of::<0>(),
            None,
            SessionOptions::default(),
        )
        .unwrap();

        let enemy_pos = Vec2::from_ints(500, 600);
        let mut enemy = unit_row(20, UnitKind::Hero, 600);
        enemy.team = Team::Dire;
        enemy.owner = Some(enemy_slot);
        enemy.hero = Some(HeroId::LINA);
        enemy.pos = enemy_pos;
        enemy.own = None;
        let enemy_id = enemy.id;

        let make_view = |tick: u32, enemy_visible: bool| {
            let mut units = vec![unit_row(1, UnitKind::Hero, 600)];
            if enemy_visible {
                units.push(enemy.clone());
            }
            let mut view = view_at(tick, units);
            view.players.push(dotaoss_proto::PlayerView {
                slot: enemy_slot,
                team: Team::Dire,
                hero: HeroId::LINA,
                unit: enemy_visible.then_some(enemy_id),
                level: 6,
                kills: 0,
                deaths: 0,
                assists: 0,
                respawn_left: Ticks::ZERO,
                seen_at: Some(Tick::new(10)),
                bought_back_at: None,
                abandoned: false,
                connected: true,
                own: None,
            });
            view
        };

        // Tick 10: enemy visible.
        session
            .ingest_tick(side_record(make_view(10, true)), &mut ())
            .unwrap();
        // Ticks 11-13: enemy in fog.
        for tick in 11..=13 {
            session
                .ingest_tick(side_record(make_view(tick, false)), &mut ())
                .unwrap();
        }
        assert!(session.entity(enemy_id).is_some());
        assert_eq!(session.body_of(enemy_slot), Some(enemy_id));

        // Reconnect via ServerMsg::Resumed with baseline at tick 20 (enemy still in fog).
        let resumed_20 = session
            .ingest(
                ServerMsg::Resumed {
                    committed: 0,
                    fates: Vec::new(),
                    baseline: Box::new(side_record(make_view(20, false))),
                },
                &mut (),
            )
            .unwrap();
        assert!(matches!(resumed_20, Ingested::Resumed { .. }));

        // Tick 21: enemy still in fog.
        session
            .ingest_tick(side_record(make_view(21, false)), &mut ())
            .unwrap();

        let assert_preserved = |session: &BotSession, expected_age: u32, stage: &str| {
            let track = session
                .entity(enemy_id)
                .unwrap_or_else(|| panic!("{stage}: entity(enemy) must be preserved"));
            assert_eq!(track.last_seen_tick, 10, "{stage}: last_seen_tick");
            assert_eq!(track.unit.pos, enemy_pos, "{stage}: tracked pos");
            assert!(!track.visible, "{stage}: enemy remains in fog");
            assert_eq!(
                session.body_of(enemy_slot),
                Some(enemy_id),
                "{stage}: body_of(enemy seat)"
            );
            let (known_unit, age) = session
                .known(enemy_id)
                .unwrap_or_else(|| panic!("{stage}: known(enemy) must be preserved"));
            assert_eq!(known_unit.pos, enemy_pos, "{stage}: known pos");
            assert_eq!(age, expected_age, "{stage}: known age");
            let snap = crate::memory::Snapshot::capture(session).unwrap();
            let enemy_player = snap
                .players
                .iter()
                .find(|p| p.slot == enemy_slot)
                .expect("enemy player in snapshot");
            assert_eq!(
                enemy_player.last_seen,
                Some((10, enemy_pos)),
                "{stage}: Snapshot Player::last_seen"
            );
        };

        assert_preserved(&session, 11, "after tick 21 following Resumed@20");
        assert_eq!(
            session
                .entity(EntityId::new(1, 1))
                .expect("own hero")
                .previous_seen_tick,
            20,
            "own hero saw tick 20 before tick 21"
        );

        // Same-tick reconnect via ServerMsg::Resumed with baseline at tick 21 (same_tick == true).
        let resumed_21 = session
            .ingest(
                ServerMsg::Resumed {
                    committed: 0,
                    fates: Vec::new(),
                    baseline: Box::new(side_record(make_view(21, false))),
                },
                &mut (),
            )
            .unwrap();
        assert!(matches!(resumed_21, Ingested::Resumed { .. }));
        assert_preserved(&session, 11, "after same-tick Resumed@21");
        assert_eq!(
            session
                .entity(EntityId::new(1, 1))
                .expect("own hero")
                .previous_seen_tick,
            20,
            "same-tick Resumed must not double-fold tick 21"
        );
    }

    #[test]
    fn resumed_rejects_position_delta_overflow_against_older_tracks() {
        let mut info = test_match_info();
        let enemy_slot = SlotId::of::<1>();
        info.picks.push(dotaoss_proto::Pick {
            slot: enemy_slot,
            team: Team::Dire,
            hero: HeroId::LINA,
        });
        let statics = MatchStatic::new(&info).unwrap();
        let mut session = BotSession::seat(
            Arc::clone(&statics),
            SlotId::of::<0>(),
            None,
            SessionOptions::default(),
        )
        .unwrap();

        let enemy_pos = Vec2::from_ints(500, 600);
        let mut enemy = unit_row(20, UnitKind::Hero, 600);
        enemy.team = Team::Dire;
        enemy.owner = Some(enemy_slot);
        enemy.hero = Some(HeroId::LINA);
        enemy.pos = enemy_pos;
        enemy.own = None;
        let enemy_id = enemy.id;

        let make_view = |tick: u32, enemy_unit: Option<UnitView>| {
            let enemy_visible = enemy_unit.is_some();
            let mut units = vec![unit_row(1, UnitKind::Hero, 600)];
            if let Some(u) = enemy_unit {
                units.push(u);
            }
            let mut view = view_at(tick, units);
            view.players.push(dotaoss_proto::PlayerView {
                slot: enemy_slot,
                team: Team::Dire,
                hero: HeroId::LINA,
                unit: enemy_visible.then_some(enemy_id),
                level: 6,
                kills: 0,
                deaths: 0,
                assists: 0,
                respawn_left: Ticks::ZERO,
                seen_at: Some(Tick::new(10)),
                bought_back_at: None,
                abandoned: false,
                connected: true,
                own: None,
            });
            view
        };

        // Tick 10: enemy visible at (500, 600).
        session
            .ingest_tick(side_record(make_view(10, Some(enemy.clone()))), &mut ())
            .unwrap();
        // Tick 11: enemy enters fog (absent from session.current()).
        session
            .ingest_tick(side_record(make_view(11, None)), &mut ())
            .unwrap();

        // Resumed at tick 20 with an observer-mutated overflowing delta on the returning enemy.
        struct OverflowEnemy;
        impl Observer for OverflowEnemy {
            type Error = core::convert::Infallible;

            fn prepare(&mut self, view: &mut WorldView) -> Result<(), Self::Error> {
                if let Some(u) = view.units.iter_mut().find(|u| u.id == EntityId::new(20, 1)) {
                    u.pos.x = Fixed { raw: i32::MIN };
                }
                Ok(())
            }
        }
        let err = session.ingest(
            ServerMsg::Resumed {
                committed: 0,
                fates: Vec::new(),
                baseline: Box::new(side_record(make_view(20, Some(enemy)))),
            },
            &mut OverflowEnemy,
        );
        assert!(
            matches!(
                err,
                Err(IngestError::Session(SessionError::PositionDeltaOverflow(id))) if id == enemy_id
            ),
            "expected PositionDeltaOverflow({enemy_id:?}), got {err:?}"
        );
        assert_eq!(session.tick(), Some(Tick::new(11)));
        assert_eq!(
            session.entity(enemy_id).map(|t| t.unit.pos),
            Some(enemy_pos)
        );
    }
}
