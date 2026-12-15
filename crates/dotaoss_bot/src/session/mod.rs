//! Bot-oriented tracking session wrapping [`dotaoss_client::ClientSession`].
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
    EntityId, EventKind, HeroId, MatchInfo, Order, OutgoingOrder, PlayerId, RejectReason,
    ServerMsg, SlotId, Talents, Team, Tick, UnitKind, UnitView, WorldView,
};

use dotaoss_client::{
    ClientSession, IngestError, Ingested, IssueError, IssuedOrder, MatchStatic, Observer,
    ReadySeat, Seated, SessionError, SessionOptions, SharedTeamView, SubmitError,
};

pub use activity::{Activity, ActivityClock, ActivityPhase, ActivityProfile, CurrentActivity};
pub use damage::{DamageSource, RecentDamage};
pub use dotaoss_client::{DEFAULT_FORGET_AFTER_TICKS, INSTANT_MOVE_DISTANCE, ObservedEvent};
pub use item_uses::ItemUseRefusal;
pub use missiles::{LootTrack, MissileTrack};
pub use tracks::{
    AbilityCastObservation, AttackLaunchObservation, DamageObservation, DeathObservation,
    EntityTrack, HealObservation, ItemUseObservation, ManaRestorationObservation,
    PossibleAttackLanded, VelocityEstimate,
};

use item_uses::ItemUses;
use memory::BodyMemory;
use missiles::Missiles;
use tracks::{Owner, Tracks, pair_tracked};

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
    item_uses: &'a mut ItemUses,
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
        let seq = self.seat.issue(command, seen, enqueue)?;
        self.record_item_use(seq, seen, command);
        Ok(seq)
    }

    /// Transactional order submission without client-side admission refusal or pending-window cap.
    pub fn issue_unchecked<E>(
        &mut self,
        command: IssuedOrder,
        seen: Tick,
        enqueue: impl FnOnce(&OutgoingOrder) -> Result<(), E>,
    ) -> Result<u32, SubmitError<E>> {
        let seq = self.seat.issue_unchecked(command, seen, enqueue)?;
        self.record_item_use(seq, seen, command);
        Ok(seq)
    }

    fn record_item_use(&mut self, seq: u32, seen: Tick, order: IssuedOrder) {
        if matches!(order.order, Order::Use { .. }) && !order.waits() {
            self.item_uses.bind(self.bodies);
            if let Some(source) = order.unit.or(self.bodies[0]) {
                self.item_uses.record(seq, seen.index(), order, source);
            }
        }
    }
}

impl BotSession {
    /// Wraps an existing [`ClientSession`], seeding tracking caches from its retained snapshots and recent events.
    pub fn new(session: ClientSession) -> Self {
        let mut bot = Self {
            session,
            tracks: Tracks::default(),
            memory: BodyMemory::default(),
            missiles: Missiles::default(),
            item_uses: ItemUses::default(),
        };
        if let Some(prev) = bot.session.previous().cloned() {
            bot.fold_tracking(&prev, false);
        }
        if let Some(view) = bot.session.current_arc().cloned() {
            let viewer_changed = bot
                .session
                .previous()
                .is_some_and(|prev| prev.viewer != view.viewer);
            bot.fold_tracking(&view, viewer_changed);
        }
        let recent = bot.session.recent_events();
        if !recent.is_empty() {
            let mut cursor = 0;
            while cursor < recent.len() {
                let tick = recent[cursor].tick;
                let mut end = cursor + 1;
                while end < recent.len() && recent[end].tick == tick {
                    end += 1;
                }
                let kinds: Vec<EventKind> = recent
                    .range(cursor..end)
                    .map(|event| event.kind.clone())
                    .collect();
                bot.tracks.fold_events(tick, &kinds);
                cursor = end;
            }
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

    /// Mutable access to the underlying core protocol session.
    #[inline]
    pub const fn session_mut(&mut self) -> &mut ClientSession {
        &mut self.session
    }

    /// Unwraps the underlying core protocol session.
    #[inline]
    pub fn into_session(self) -> ClientSession {
        self.session
    }

    /// Rebinds this session after a reconnect, clearing item-use correlation when the connection changed.
    pub fn bind_connection(&mut self, player: PlayerId) {
        if self.session.bind_connection(player) {
            self.item_uses = ItemUses::default();
        }
    }

    /// Under [`dotaoss_client::AckPolicy::AfterTurn`], the tick to acknowledge now.
    pub fn end_turn(&mut self) -> Option<u32> {
        self.session.end_turn()
    }

    /// Picks the match up again on a fresh connection.
    pub fn resume(&mut self) -> Result<Vec<OutgoingOrder>, SessionError> {
        self.session.resume()
    }

    /// Borrows this seat for transactional order admission and issuance.
    pub fn seated(&mut self) -> Result<ReadyBotSeat<'_>, IssueError> {
        let bodies = self.item_bodies();
        let seat = self.session.seated()?;
        Ok(ReadyBotSeat {
            seat,
            item_uses: &mut self.item_uses,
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
            ServerMsg::Snapshot { view } => self.ingest_snapshot(view, obs),
            ServerMsg::Events { tick, events } => self.ingest_events(tick, &events, obs),
            other => {
                let ingested = self.session.ingest(other, obs)?;
                if let Ingested::Rejected { seq, reason } = ingested {
                    self.item_uses.reject(seq, reason);
                }
                Ok(ingested)
            }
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

    /// Folds a shared [`Arc<WorldView>`] snapshot in.
    pub fn ingest_shared_snapshot<O: Observer>(
        &mut self,
        view: Arc<WorldView>,
        obs: &mut O,
    ) -> Result<Ingested, IngestError<O::Error>> {
        let prev_viewer = self.session.current().map(|cur| cur.viewer);
        let viewer_changed = prev_viewer.is_some_and(|pv| pv != view.viewer);
        if !O::MODIFIES_VIEW {
            if !viewer_changed {
                check_position_deltas(self.tracks.all(), &view)?;
            }
            let ingested = self.session.ingest_shared_snapshot(view, obs)?;
            if let Some(current) = self.session.current_arc().cloned() {
                self.fold_tracking(&current, viewer_changed);
            }
            return Ok(ingested);
        }
        let mut staged = self.session.clone();
        let ingested = staged.ingest_shared_snapshot(view, obs)?;
        if let Some(current) = staged.current_arc().cloned() {
            let changed = prev_viewer.is_some_and(|pv| pv != current.viewer);
            if !changed {
                check_position_deltas(self.tracks.all(), &current)?;
            }
            self.session = staged;
            self.fold_tracking(&current, changed);
        } else {
            self.session = staged;
        }
        Ok(ingested)
    }

    /// Folds an immutable in-process team projection.
    pub fn ingest_shared_team_view(
        &mut self,
        shared: &SharedTeamView,
    ) -> Result<Ingested, SessionError> {
        let prev_viewer = self.session.current().map(|cur| cur.viewer);
        let ingested = self.session.ingest_shared_team_view(shared)?;
        if let Some(current) = self.session.current_arc().cloned() {
            let viewer_changed = prev_viewer.is_some_and(|pv| pv != current.viewer);
            self.fold_tracking(&current, viewer_changed);
        }
        Ok(ingested)
    }

    /// Folds one tick's events in.
    pub fn ingest_events<O: Observer>(
        &mut self,
        tick: u32,
        events: &[EventKind],
        obs: &mut O,
    ) -> Result<Ingested, IngestError<O::Error>> {
        let ingested = self.session.ingest_events(tick, events, obs)?;
        self.tracks.fold_events(tick, events);
        self.tracks.refresh_activities(
            map_of(self.session.statics().metadata().map),
            self.session.statics().metadata().tick_rate,
        );
        Ok(ingested)
    }

    /// Rolls back an order the server refused.
    pub fn ingest_rejection(&mut self, seq: u32, reason: RejectReason) -> Ingested {
        self.item_uses.reject(seq, reason);
        self.session.ingest_rejection(seq, reason)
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
            self.tracks.fold_events(skipped.tick, &skipped.events);
            self.tracks.refresh_activities(map, rate);
        }
        let owner = self.owner();
        let viewer = owner.map_or(view.viewer, |o| Some(o.team));
        let forget_after = self.session.options().forget_after_ticks;
        self.tracks.fold_snapshot(view, owner, viewer, forget_after);
        self.tracks.refresh_activities(map, rate);
        self.memory.fold(view);
        self.missiles.fold(view.tick, &view.projectiles, &view.loot);
        self.item_uses.bind(self.item_bodies());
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
            return Some((&track.unit, view.tick.saturating_sub(track.last_seen_tick)));
        }
        let held = self.memory.get(id)?;
        Some((&held.unit, view.tick.saturating_sub(held.tick)))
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

fn check_position_deltas(entities: &[EntityTrack], view: &WorldView) -> Result<(), SessionError> {
    for (_, unit, tracked) in pair_tracked(entities, &view.units) {
        if let Some(entity) = tracked {
            let previous = entity.unit.pos;
            if unit.pos.x.checked_sub(previous.x).is_none()
                || unit.pos.y.checked_sub(previous.y).is_none()
            {
                return Err(SessionError::PositionDeltaOverflow(unit.id));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::lasthit::{HitRange, next_hit_raised};
    use crate::pseudo_queue::PseudoQueue;
    use dotaoss_core::admission::{UnknownReason, Verdict};
    use dotaoss_proto::{
        Angle, Attributes, CastView, Fixed, GlyphView, ItemId, ItemSlot, ItemView, MapId,
        ObjectiveSet, OrderDelayView, OrderSettlement, Pick, PlayerView, RuneSet, StatusFlags,
        Target, TickMode, Vec2,
    };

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
            catalogue: dotaoss_core::Catalogue::FULL.items(),
            rules: dotaoss_proto::MatchRules {
                pregame_ticks: 0,
                shop_range: 0,
                objectives: ObjectiveSet::NONE,
                runes: RuneSet::NONE,
                universal_shop: false,
                ..dotaoss_core::rules_for(MapId(0), dotaoss_proto::RulePreset::SoloMid)
            },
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

    fn spectator() -> BotSession {
        BotSession::spectator(
            MatchStatic::new(&test_match_info()).unwrap(),
            SessionOptions::default(),
        )
    }

    fn full_view(units: Vec<UnitView>) -> WorldView {
        let mut view = view_at(1, units);
        view.viewer = None;
        view.players[0].unit = view
            .units
            .iter()
            .find(|u| u.kind == UnitKind::Hero)
            .map(|u| u.id);
        view
    }

    #[test]
    fn a_seat_is_known_by_the_last_body_it_stood_in() {
        let mut session = spectator();
        for (idx, start, end) in [(1, 10, 60), (2, 600, 601)] {
            let hero = unit_row(idx, UnitKind::Hero, 600);
            let id = hero.id;
            session
                .ingest_snapshot(
                    WorldView {
                        tick: start,
                        ..full_view(vec![hero])
                    },
                    &mut (),
                )
                .unwrap();
            session
                .ingest_snapshot(
                    WorldView {
                        tick: end,
                        ..full_view(vec![])
                    },
                    &mut (),
                )
                .unwrap();
            assert_eq!(session.body_of(SlotId(0)), Some(id));
            assert_eq!(session.body_of(SlotId(1)), None);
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
        let mut snapshot = full_view(units);
        let ids: Vec<_> = snapshot.units.iter().map(|body| body.id).collect();
        snapshot.players[0].unit = None;
        session.ingest_snapshot(snapshot, &mut ()).unwrap();
        session
            .ingest_snapshot(
                WorldView {
                    tick: 2000,
                    ..full_view(vec![])
                },
                &mut (),
            )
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
            BotSession::seat(statics, SlotId(0), None, SessionOptions::default()).unwrap();
        let mut hero = unit_row(1, UnitKind::Hero, 600);
        hero.items = vec![Some(ItemView {
            alternate_action: None,
            expires_in: None,
            level: 1,
            id: ItemId::PHASE_BOOTS,
            charges: None,
            cooldown_left: 0,
            mute_left: 0,
            mode: None,
            mana_cost: 0,
            range: 0,
            aim: Some(dotaoss_proto::Aim::Own),
            owner: SlotId(0),
            selling: Some(false),
            dispenser: None,
            locked: Some(false),
            disassembly: None,
            rune: None,
            sell_price: None,
        })];
        player
            .ingest_snapshot(view_at(50, vec![hero.clone()]), &mut ())
            .unwrap();
        player.ingest_events(50, &[], &mut ()).unwrap();
        let seq = player
            .seated()
            .unwrap()
            .issue(
                IssuedOrder::hero(Order::Use {
                    slot: ItemSlot(0),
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
        let refusal = player.item_use_refusals()[0].expect("recorded item use refusal");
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
            .ingest_snapshot(view_at(1, vec![hero.clone()]), &mut ())
            .expect("initial");
        // Unit leaves sight at tick 2, then returns at tick 3 with overflowing delta.
        let mut unseen = view_at(2, vec![]);
        unseen.players[0].unit = None;
        session.ingest_snapshot(unseen, &mut ()).expect("unseen");
        let next = view_at(3, vec![hero.clone()]);
        assert!(matches!(
            session.ingest_snapshot(next, &mut MoveOutsideMap),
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
        hero.statuses.bits |= StatusFlags::CASTING;
        hero.cast = Some(CastView {
            ability: Some(dotaoss_proto::AbilityId::MEAT_HOOK),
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
        let mut pq = PseudoQueue::default();
        pq.observe(Some(&hero), None);
        pq.give(1, first, 1, &hero);
        pq.give(2, explicit, 2, &hero);
        assert_eq!(pq.owed_for(None), pq.owed_for(Some(hero.id)));
        assert!(pq.waits(2));
    }

    #[test]
    fn candidate_table_observes_pending_orders_from_session() {
        let statics = MatchStatic::new(&test_match_info()).expect("statics");
        let mut session =
            BotSession::seat(statics, SlotId(0), None, SessionOptions::default()).expect("seat");
        session.bind_connection(PlayerId(7));
        let mut hero = unit_row(1, UnitKind::Hero, 600);
        hero.pos = session.map().fountains[0];
        let mut view = view_at(1, vec![hero]);
        view.glyphs.push(GlyphView {
            team: Team::Radiant,
            active_for: 0,
            ready_after: Some(0),
            charges: Some(1),
        });
        view.order_delays.push(OrderDelayView {
            slot: SlotId(0),
            ticks: 0,
            settled: Some(OrderSettlement {
                connection: None,
                sequence: 0,
                seen: None,
                tick: 1,
            }),
        });
        session.ingest_snapshot(view, &mut ()).expect("snap 1");
        session.ingest_events(1, &[], &mut ()).expect("events 1");
        session
            .seated()
            .expect("seated")
            .issue(IssuedOrder::hero(Order::Glyph), Tick::new(1), |_| {
                Ok::<_, ()>(())
            })
            .expect("issue glyph");
        let table = crate::candidate_table::SeatCandidateTable::from_session(&session)
            .expect("candidate table with pending glyph");
        assert_eq!(
            table.seat_actions().glyph,
            Verdict::Unknown(UnknownReason::QueueState),
            "SeatCandidateTable must observe PendingOrders via session.admission_facts()"
        );
    }

    #[test]
    fn next_hit_matches_server_and_handles_extreme_damage() {
        let boots = || ItemView {
            alternate_action: None,
            expires_in: None,
            level: 1,
            id: ItemId::BOOTS,
            charges: None,
            cooldown_left: 0,
            mute_left: 0,
            mode: None,
            mana_cost: 0,
            range: 0,
            aim: None,
            owner: SlotId(0),
            selling: Some(false),
            dispenser: None,
            locked: Some(false),
            disassembly: None,
            rune: None,
            sell_price: None,
        };
        let blade = |mute_left| ItemView {
            id: ItemId::QUELLING_BLADE,
            mute_left,
            ..boots()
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
}
