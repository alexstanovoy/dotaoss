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
mod tracks;

use std::ops::Deref;
use std::sync::Arc;

use dotaoss_core::admission::Verdict;
use dotaoss_core::map_of;
use dotaoss_proto::{
    EntityId, FullRecord, HeroId, MatchInfo, Order, OutgoingOrder, PlayerId, QueueMode,
    RejectReason, ServerMsg, SideRecord, SlotId, Talents, Team, Tick, UnitKind, UnitView,
    WorldView,
};

use dotaoss_client_sdk::{
    ClientSession, IngestError, Ingested, IssueError, IssuedOrder, MatchStatic, Observer, Owner,
    ReadySeat, Seated, SessionDriver, SessionError, SessionOptions, SharedTeamView, SubmitError,
    upsert_bounded_body, validate_position_deltas,
};

pub use activity::{Activity, ActivityClock, ActivityPhase, ActivityProfile, CurrentActivity};
pub use damage::{DamageSource, RecentDamage};
pub use dotaoss_client_sdk::{DEFAULT_FORGET_AFTER_TICKS, INSTANT_MOVE_DISTANCE, ObservedEvent};
pub use item_uses::{ItemUseRefusal, MAX_RECENT_REFUSALS, OrderRefusal};
pub use missiles::{LootTrack, MissileTrack};
pub use tracks::{
    AbilityCastObservation, AttackLaunchObservation, DamageObservation, DeathObservation,
    EntityTrack, HealObservation, ItemUseObservation, ManaRestorationObservation,
    PossibleAttackLanded, VelocityEstimate,
};

use item_uses::ItemUses;
use memory::BodyMemory;
use missiles::Missiles;
use tracks::Tracks;

/// Sequence number and tick when a standing order was sent for a body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct StandingStamp {
    seq: u32,
    tick: u32,
}

/// Tracks when each controlled body last sent a standing move or attack order,
/// so repeated orders that are no longer being carried out can be re-sent at bounded intervals.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct StandingClock {
    bodies: Vec<(Option<EntityId>, Option<StandingStamp>)>,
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

    fn record(&mut self, seq: u32, tick: u32, order: &IssuedOrder) {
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
        *slot = Some(StandingStamp { seq, tick });
    }

    fn reject(&mut self, seq: u32) {
        for (_, entry) in &mut self.bodies {
            if entry.is_some_and(|stamp| stamp.seq == seq) {
                *entry = None;
            }
        }
    }

    fn sent_at(&self, unit: Option<EntityId>) -> Option<u32> {
        let key = self.normalize(unit);
        self.bodies
            .iter()
            .find(|(body, _)| *body == key)
            .and_then(|(_, entry)| entry.map(|stamp| stamp.tick))
    }
}

/// A [`ClientSession`] extended with bounded bot-tracking state.
///
/// Dereferences to [`ClientSession`] so core protocol, view, shop, and
/// admission reads work directly on `&BotSession`.
#[derive(Clone, Debug, PartialEq)]
pub struct BotSession {
    session: ClientSession,
    tracks: Tracks,
    memory: BodyMemory,
    missiles: Missiles,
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
                self.standing_sent
                    .record(seq, self.latest().index(), &command);
                self.item_uses
                    .record_sent(self.slot, seq, seen.index(), command, self.bodies);
                Ok(seq)
            }
            Err(SubmitError::Issue(IssueError::Refused(reason))) => {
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
        self.standing_sent
            .record(seq, self.latest().index(), &command);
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
        let mut bot = Self {
            session,
            tracks: Tracks::default(),
            memory: BodyMemory::default(),
            missiles: Missiles::default(),
            item_uses: ItemUses::default(),
            standing_sent: StandingClock::default(),
        };
        let mut folded_events = false;
        if let Some(prev) = bot.session.previous_arc().cloned() {
            bot.fold_tracking(&prev.view, false);
            if !prev.events.is_empty() {
                bot.tracks.fold_events(prev.tick.index(), &prev.events);
                folded_events = true;
            }
        }
        if let Some(current) = bot.session.current_arc().cloned() {
            let viewer_changed = bot
                .session
                .previous()
                .is_some_and(|prev| prev.viewer != current.view.viewer);
            bot.fold_tracking(&current.view, viewer_changed);
            if !current.events.is_empty() {
                bot.tracks
                    .fold_events(current.tick.index(), &current.events);
                folded_events = true;
            }
        }
        if folded_events {
            bot.tracks.refresh_activities(
                map_of(bot.session.statics().metadata().map),
                bot.session.statics().metadata().tick_rate,
            );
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
            other => {
                let ingested = self.session.ingest(other, obs)?;
                if let Ingested::Rejected { seq, reason } = ingested {
                    self.item_uses.reject(seq, reason);
                    self.standing_sent.reject(seq);
                }
                Ok(ingested)
            }
        }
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
        let tracks = &self.tracks;
        let mut changed = false;
        let ingested =
            self.session
                .ingest_shared_tick_checked(record, obs, |validated, viewer_changed| {
                    changed = viewer_changed;
                    if !viewer_changed {
                        validate_position_deltas(
                            tracks.all().iter().map(|t| (t.id, t.unit.pos)),
                            validated,
                        )?;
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
        let tracks = &self.tracks;
        let mut changed = false;
        let ingested =
            self.session
                .ingest_spectate_checked(record, obs, |validated, viewer_changed| {
                    changed = viewer_changed;
                    if !viewer_changed {
                        validate_position_deltas(
                            tracks.all().iter().map(|t| (t.id, t.unit.pos)),
                            validated,
                        )?;
                    }
                    Ok(())
                })?;
        self.fold_ingested_tick(&ingested, changed);
        Ok(ingested)
    }

    /// Folds an immutable in-process team projection.
    pub fn ingest_shared_team_view(
        &mut self,
        shared: &SharedTeamView,
    ) -> Result<Ingested, SessionError> {
        let tracks = &self.tracks;
        let mut changed = false;
        let ingested =
            self.session
                .ingest_shared_team_view_checked(shared, |validated, viewer_changed| {
                    changed = viewer_changed;
                    if !viewer_changed {
                        validate_position_deltas(
                            tracks.all().iter().map(|t| (t.id, t.unit.pos)),
                            validated,
                        )?;
                    }
                    Ok(())
                })?;
        self.fold_ingested_tick(&ingested, changed);
        Ok(ingested)
    }

    fn fold_ingested_tick(&mut self, ingested: &Ingested, viewer_changed: bool) {
        if let Some(current) = self.session.current_arc().cloned() {
            match ingested {
                Ingested::Tick { .. } => {
                    self.fold_tracking(&current.view, viewer_changed);
                    self.tracks
                        .fold_events(current.tick.index(), &current.events);
                    self.tracks.refresh_activities(
                        map_of(self.session.statics().metadata().map),
                        self.session.statics().metadata().tick_rate,
                    );
                }
                Ingested::Paused { .. } if viewer_changed => {
                    self.fold_tracking(&current.view, true);
                    self.tracks.refresh_activities(
                        map_of(self.session.statics().metadata().map),
                        self.session.statics().metadata().tick_rate,
                    );
                }
                _ => {}
            }
        }
    }

    /// Rolls back an order the server refused.
    pub fn ingest_rejection(&mut self, seq: u32, reason: RejectReason) -> Ingested {
        self.item_uses.reject(seq, reason);
        self.standing_sent.reject(seq);
        self.session.ingest_rejection(seq, reason)
    }

    /// Tick when `unit`'s current standing move or attack was last sent, if tracked.
    pub(crate) fn standing_sent_at(&self, unit: Option<EntityId>) -> Option<u32> {
        self.standing_sent.sent_at(unit)
    }

    fn owner(&self) -> Option<Owner> {
        self.session.slot().map(|slot| Owner {
            slot,
            team: self.session.team(),
        })
    }

    fn item_bodies(&self) -> [Option<EntityId>; 2] {
        [
            self.session.own_player().and_then(|player| player.unit),
            self.session.own_courier().map(|unit| unit.id),
        ]
    }

    fn fold_tracking(&mut self, view: &WorldView, viewer_changed: bool) {
        if viewer_changed {
            self.tracks = Tracks::default();
            self.memory = BodyMemory::default();
            self.missiles = Missiles::default();
        }
        let map = map_of(self.session.statics().metadata().map);
        let rate = self.session.statics().metadata().tick_rate;
        for skipped in &view.skipped_ticks {
            self.tracks
                .fold_events(skipped.tick.index(), &skipped.events);
            self.tracks.refresh_activities(map, rate);
        }
        let owner = self.owner();
        let viewer = owner.map_or(view.viewer, |o| Some(o.team));
        let forget_after = self.session.options().forget_after_ticks;
        self.tracks.fold_snapshot(view, owner, viewer, forget_after);
        self.tracks.refresh_activities(map, rate);
        self.memory.fold(view);
        self.missiles
            .fold(view.tick.index(), &view.projectiles, &view.loot);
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

    /// Refusal of each body's latest unqueued item request, correlated by its sequence.
    pub fn item_use_refusals(&self) -> [Option<ItemUseRefusal>; 2] {
        self.item_uses.refusals()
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
        let view = self.session.current()?;
        if let Some(unit) = view.unit(id) {
            return Some((unit, 0));
        }
        if let Some(track) = self.tracks.get(id) {
            return Some((
                &track.unit,
                view.tick.index().saturating_sub(track.last_seen_tick),
            ));
        }
        let held = self.memory.get(id)?;
        Some((&held.unit, view.tick.index().saturating_sub(held.tick)))
    }

    /// The body a seat last stood in, whether or not it still stands.
    pub fn body_of(&self, slot: SlotId) -> Option<EntityId> {
        let view = self.session.current()?;
        view.player(slot)
            .and_then(|player| player.unit)
            .or_else(|| self.memory.hero_of(slot))
    }

    /// The courier a seat last had, whether or not it stands.
    pub fn courier_of(&self, slot: SlotId) -> Option<EntityId> {
        let view = self.session.current()?;
        view.units
            .iter()
            .find(|unit| unit.kind == UnitKind::Courier && unit.owner == Some(slot))
            .map(|unit| unit.id)
            .or_else(|| self.memory.courier_of(slot))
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

    /// Boss lair respawn status inferred from public deaths and team evidence.
    pub fn lair_status(&self, index: u8, viewer: Option<Team>) -> Option<crate::lair::LairStatus> {
        crate::lair::lair_status(&self.session, index, viewer)
    }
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
        Target, Ticks, UnitActionView, Vec2,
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
}
