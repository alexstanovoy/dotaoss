//! Host-agnostic deterministic match machine.
//!
//! [`Match`] wraps the ECS world, order delay line, per-side handle alias tables,
//! chat rate limiter, and recycled projection buffers into one host-independent
//! state machine that can be stepped synchronously on native or `wasm32` targets.

use core::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use dotaoss_core::Catalogue;
use dotaoss_core::admission::Verdict;
pub use dotaoss_core::projection::{
    ProjectionKey, ProjectorState, Side, SideRecord, SpectatorRecord,
};
use dotaoss_proto::{
    Cheat, DraftedKit, EntityId, EventKind, Fixed, GameTick, Heard, Line, MapId, MatchInfo,
    MatchRules, MatchStats, Order, PauseView, Pick, PlayerId, RejectReason, SayRefusal, SlotId,
    SlotOrder, Speaker, Team, Tick, TickMode, Vec2, WorkshopCastabilityView, WorldView,
};

use crate::chat::{SeatChat, SeatRates};
use crate::game::delay::AbilityOrderStamp;
use crate::game::perspective::{
    SideEventsScratch, seat_orders_into, side_events_into, side_orders_into, visible_events_into,
    write_side_view_into,
};
use crate::game::{
    Command, DelayLine, EconomyEvent, Event, Handles, HeroVisionAudit, MatchConfig,
    MatchConfigError, MatchSecrets, OrderDelay, OrderDelayError, ProjectScratch, RefusedOrder,
    SpawnModifier, World, prepare_recycled_view,
};

/// 64-bit deterministic hash of the authoritative simulation state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WorldHash(pub u64);

/// Process-local monotonic tag identifying which [`Match`] instance owns a recycled [`SideRecord`].
/// Never enters simulation state or hashes.
static NEXT_POOL_OWNER: AtomicU64 = AtomicU64::new(1);

fn next_pool_owner() -> u64 {
    NEXT_POOL_OWNER.fetch_add(1, Ordering::Relaxed)
}

/// Terminal match outcome once a winner is decided.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub winner: Option<Team>,
    pub tick: Tick,
    pub stats: MatchStats,
}

/// High-level lifecycle phase of a [`Match`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    PreGame,
    Playing,
    Paused { by: Option<SlotId> },
    Over(Outcome),
}

/// Sandbox / test-only overrides attached to a [`MatchSetup`].
#[derive(Clone, Debug, Default)]
pub struct Sandbox {
    pub cheats: bool,
    pub spawn_modifiers: Vec<SpawnModifier>,
    pub economy_events: Vec<EconomyEvent>,
    pub immortal_structures: bool,
    pub immortal_heroes: bool,
    pub death_limit_override: Option<u16>,
    pub fixed_respawn_override: Option<u32>,
    pub skip_fountain_linger: bool,
}

/// Hero draft / roster configuration for [`MatchSetup`].
#[derive(Clone, Debug)]
pub enum DraftSetup {
    /// Fixed pre-picked hero roster (spawns tick 0 directly in PreGame).
    Fixed(Vec<Pick>),
    /// Fixed Ability Draft kits paired with their hero picks.
    AbilityDraft {
        picks: Vec<Pick>,
        kits: Vec<DraftedKit>,
    },
}

/// Everything required to construct a deterministic [`Match`].
#[derive(Clone, Debug)]
pub struct MatchSetup {
    pub map: MapId,
    pub rules: MatchRules,
    pub mode: TickMode,
    pub ack_timeout_ticks: u32,
    pub draft: DraftSetup,
    pub delays: Vec<OrderDelay>,
    pub starting_gold_lost: Vec<(SlotId, i32)>,
    pub neutral_items: bool,
    pub catalogue: Catalogue,
    pub sandbox: Option<Sandbox>,
    pub chat: SeatChat,
}

impl MatchSetup {
    /// Build a [`MatchSetup`] from a legacy [`MatchConfig`] and per-seat order delays.
    pub fn from_config(cfg: &MatchConfig, delays: &[OrderDelay]) -> Self {
        let sandbox = (cfg.cheats
            || !cfg.spawn_modifiers.is_empty()
            || !cfg.economy_events.is_empty()
            || cfg.immortal_structures
            || cfg.immortal_heroes
            || cfg.death_limit_override.is_some()
            || cfg.fixed_respawn_override.is_some()
            || cfg.skip_fountain_linger)
            .then(|| Sandbox {
                cheats: cfg.cheats,
                spawn_modifiers: cfg.spawn_modifiers.clone(),
                economy_events: cfg.economy_events.clone(),
                immortal_structures: cfg.immortal_structures,
                immortal_heroes: cfg.immortal_heroes,
                death_limit_override: cfg.death_limit_override,
                fixed_respawn_override: cfg.fixed_respawn_override,
                skip_fountain_linger: cfg.skip_fountain_linger,
            });
        Self {
            map: cfg.map,
            rules: cfg.rules,
            mode: cfg.mode,
            ack_timeout_ticks: cfg.ack_timeout_ticks,
            draft: DraftSetup::Fixed(cfg.picks.clone()),
            delays: delays.to_vec(),
            starting_gold_lost: cfg.starting_gold_lost.clone(),
            neutral_items: cfg.neutral_items,
            catalogue: cfg.catalogue,
            sandbox,
            chat: SeatChat::Pings,
        }
    }

    /// Build an Ability Draft [`MatchSetup`] from a [`MatchConfig`], drafted kits, and delays.
    pub fn ability_draft(cfg: &MatchConfig, kits: &[DraftedKit], delays: &[OrderDelay]) -> Self {
        let mut setup = Self::from_config(cfg, delays);
        setup.draft = DraftSetup::AbilityDraft {
            picks: cfg.picks.clone(),
            kits: kits.to_vec(),
        };
        setup
    }

    fn to_config(&self, secrets: &MatchSecrets) -> MatchConfig {
        let picks = match &self.draft {
            DraftSetup::Fixed(picks) | DraftSetup::AbilityDraft { picks, .. } => picks.clone(),
        };
        let sandbox = self.sandbox.as_ref();
        MatchConfig {
            match_id: secrets.match_id,
            master_key: secrets.master_key,
            stream: secrets.stream,
            picks,
            map: self.map,
            rules: self.rules,
            mode: self.mode,
            ack_timeout_ticks: self.ack_timeout_ticks,
            cheats: sandbox.is_some_and(|s| s.cheats),
            spawn_modifiers: sandbox.map_or_else(Vec::new, |s| s.spawn_modifiers.clone()),
            immortal_structures: sandbox.is_some_and(|s| s.immortal_structures),
            immortal_heroes: sandbox.is_some_and(|s| s.immortal_heroes),
            neutral_items: self.neutral_items,
            starting_gold_lost: self.starting_gold_lost.clone(),
            economy_events: sandbox.map_or_else(Vec::new, |s| s.economy_events.clone()),
            catalogue: self.catalogue,
            death_limit_override: sandbox.and_then(|s| s.death_limit_override),
            fixed_respawn_override: sandbox.and_then(|s| s.fixed_respawn_override),
            skip_fountain_linger: sandbox.is_some_and(|s| s.skip_fountain_linger),
        }
    }
}

/// One input submitted by a seated player or bot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MatchCommand {
    /// Gameplay order targeting a unit (or the seat's own hero when `unit` is `None`).
    Unit {
        unit: Option<EntityId>,
        order: Order,
        queue: bool,
    },
    /// Chat or tactical ping line.
    Say(Line),
    /// Cheat command (requires `sandbox.cheats == true`).
    Cheat {
        unit: Option<EntityId>,
        cheat: Cheat,
    },
}

/// Host-originated connection and lifecycle facts fed into a [`Match`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostFact {
    Disconnected(SlotId),
    Reconnected(SlotId),
    Abandoned(SlotId),
    SetPause(Option<PauseView>),
}

/// Why [`Match::new`] refused a setup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SetupError {
    Config(MatchConfigError),
    Delay(OrderDelayError),
    AbilityDraft(String),
}

impl fmt::Display for SetupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Config(error) => fmt::Display::fmt(error, f),
            Self::Delay(error) => fmt::Display::fmt(error, f),
            Self::AbilityDraft(error) => f.write_str(error),
        }
    }
}

impl std::error::Error for SetupError {}

/// Why [`Match::submit`] refused an input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubmitError {
    MatchOver,
    NoSuchSeat(SlotId),
    Order(RejectReason),
    Chat(SayRefusal),
}

impl fmt::Display for SubmitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MatchOver => f.write_str("match is already over"),
            Self::NoSuchSeat(slot) => write!(f, "no seat with slot {}", slot.0),
            Self::Order(reason) => write!(f, "order refused: {reason:?}"),
            Self::Chat(reason) => write!(f, "chat refused: {reason:?}"),
        }
    }
}

impl std::error::Error for SubmitError {}

/// Error returned when a seat slot does not exist in the match.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoSuchSeat(pub SlotId);

impl fmt::Display for NoSuchSeat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "no seat with slot {}", self.0.0)
    }
}

impl std::error::Error for NoSuchSeat {}

/// Borrowed per-tick step report (zero allocations in steady state).
pub struct StepReport<'a> {
    pub tick: Tick,
    pub game: Option<GameTick>,
    pub rejected: &'a [RefusedOrder],
    pub heard: &'a [Heard],
    pub outcome: Option<Outcome>,
}

/// Read-only view of the current tick's authoritative gameplay sight.
#[derive(Clone, Copy)]
pub struct Sight<'a>(&'a World);

impl Sight<'_> {
    /// The simulation tick this sight snapshot corresponds to.
    #[inline]
    pub fn tick(&self) -> Tick {
        Tick::new(self.0.tick)
    }

    /// Whether `team` has ground vision of `at`.
    #[inline]
    pub fn lit(&self, team: Team, at: Vec2) -> bool {
        self.0.sight_reaches_point(team, at)
    }

    /// Whether `team` has true sight over a body of radius `bound` standing at `at`.
    #[inline]
    pub fn true_sight(&self, team: Team, at: Vec2, bound: Fixed) -> bool {
        self.0.true_sight_at(team, at, bound)
    }

    /// Whether `team` sees the wire entity `id`.
    #[inline]
    pub fn sees_unit(&self, team: Team, id: EntityId) -> bool {
        self.0.of_wire(id).is_some_and(|e| self.0.shows(team, e))
    }
}

/// Host-agnostic deterministic DotaOSS match state machine.
///
/// Owns the authoritative simulation [`World`], order [`DelayLine`], per-side alias
/// [`Handles`], chat rate limits, and recycled spectator/side projection buffers.
pub struct Match {
    pub(crate) world: Box<World>,
    info: MatchInfo,
    pool_owner: u64,
    line: DelayLine,
    handles: Handles,
    chat_mode: SeatChat,
    chat_rates: SeatRates,
    seats: Vec<(SlotId, Team)>,

    // Reusable per-tick step scratch & output buffers (zero steady-state allocations).
    released: Vec<(Command, Option<AbilityOrderStamp>)>,
    recorded_cmds: Vec<Command>,
    recorded_slot_orders: Vec<SlotOrder>,
    events: Vec<Event>,
    refused: Vec<RefusedOrder>,
    heard: Vec<Heard>,
    pending_heard: Vec<Heard>,

    // Reusable lazy projection caches & scratch buffers.
    projection: ProjectScratch,
    side_events_scratch: SideEventsScratch,
    spectator: SpectatorRecord,
    spectator_tick: Option<u32>,
    sides: [Arc<SideRecord>; 2],
    spare_sides: [Option<Arc<SideRecord>>; 2],
    side_ticks: [Option<u32>; 2],
    raw_castability: [WorkshopCastabilityView; 2],
    castability: [WorkshopCastabilityView; 2],
    castability_ticks: [Option<u32>; 2],
}

impl Clone for Match {
    fn clone(&self) -> Self {
        let pool_owner = next_pool_owner();
        let empty_cast = |team| WorkshopCastabilityView {
            tick: 0,
            team,
            units: Vec::new(),
        };
        Self {
            world: self.world.clone(),
            info: self.info.clone(),
            pool_owner,
            line: self.line.clone(),
            handles: self.handles.clone(),
            chat_mode: self.chat_mode,
            chat_rates: self.chat_rates.clone(),
            seats: self.seats.clone(),
            released: self.released.clone(),
            recorded_cmds: self.recorded_cmds.clone(),
            recorded_slot_orders: self.recorded_slot_orders.clone(),
            events: self.events.clone(),
            refused: self.refused.clone(),
            heard: self.heard.clone(),
            pending_heard: self.pending_heard.clone(),
            projection: ProjectScratch::default(),
            side_events_scratch: SideEventsScratch::default(),
            spectator: SpectatorRecord::default(),
            spectator_tick: None,
            sides: [
                Arc::new(SideRecord::with_pool_owner(pool_owner, Team::Radiant)),
                Arc::new(SideRecord::with_pool_owner(pool_owner, Team::Dire)),
            ],
            spare_sides: [None, None],
            side_ticks: [None, None],
            raw_castability: [empty_cast(Team::Radiant), empty_cast(Team::Dire)],
            castability: [empty_cast(Team::Radiant), empty_cast(Team::Dire)],
            castability_ticks: [None, None],
        }
    }
}

impl Match {
    /// Construct a new match at tick 0 without panicking on invalid configuration.
    pub fn new(setup: &MatchSetup, secrets: &MatchSecrets) -> Result<Self, SetupError> {
        let cfg = setup.to_config(secrets);
        let world = match &setup.draft {
            DraftSetup::Fixed(_) => {
                World::try_for_match(&cfg, cfg.rng()).map_err(SetupError::Config)?
            }
            DraftSetup::AbilityDraft { kits, .. } => {
                World::new_ability_draft(&cfg, kits).map_err(SetupError::Config)?
            }
        };
        Self::from_parts(&cfg, world, &setup.delays, setup.chat)
    }

    /// Construct a match directly from a [`MatchConfig`] without panicking on invalid configuration.
    pub fn from_config(
        cfg: &MatchConfig,
        delays: &[OrderDelay],
        chat: SeatChat,
    ) -> Result<Self, SetupError> {
        let world = World::try_for_match(cfg, cfg.rng()).map_err(SetupError::Config)?;
        Self::from_parts(cfg, world, delays, chat)
    }

    /// Construct an Ability Draft match from a [`MatchConfig`], resolving drafted kits and
    /// populating `cfg.picks` cleanly without panicking.
    pub fn from_ability_draft(
        cfg: &mut MatchConfig,
        delays: &[OrderDelay],
        chat: SeatChat,
    ) -> Result<Self, SetupError> {
        cfg.validate().map_err(SetupError::Config)?;
        let kits = crate::game::apply_auto_ability_draft(cfg)
            .map_err(|msg| SetupError::AbilityDraft(msg.to_owned()))?;
        Self::from_ability_draft_kits(cfg, &kits, delays, chat)
    }

    /// Construct an Ability Draft match from an explicit [`MatchConfig`] and drafted kits.
    pub(crate) fn from_ability_draft_kits(
        cfg: &MatchConfig,
        kits: &[DraftedKit],
        delays: &[OrderDelay],
        chat: SeatChat,
    ) -> Result<Self, SetupError> {
        cfg.validate().map_err(SetupError::Config)?;
        let world = World::new_ability_draft(cfg, kits).map_err(SetupError::Config)?;
        Self::from_parts(cfg, world, delays, chat)
    }

    fn from_parts(
        cfg: &MatchConfig,
        world: World,
        delays: &[OrderDelay],
        chat_mode: SeatChat,
    ) -> Result<Self, SetupError> {
        let line = DelayLine::new(cfg, delays).map_err(SetupError::Delay)?;
        let mut handles = Handles::new(cfg, &world);
        handles.learn_disguises(&world);
        let info = cfg.info();
        let pool_owner = next_pool_owner();
        let seats = cfg
            .picks
            .iter()
            .map(|pick| (pick.slot, pick.team))
            .collect();
        let empty_cast = |team| WorkshopCastabilityView {
            tick: 0,
            team,
            units: Vec::new(),
        };
        Ok(Self {
            world: Box::new(world),
            info,
            pool_owner,
            line,
            handles,
            chat_mode,
            chat_rates: SeatRates::default(),
            seats,
            released: Vec::new(),
            recorded_cmds: Vec::new(),
            recorded_slot_orders: Vec::new(),
            events: Vec::new(),
            refused: Vec::new(),
            heard: Vec::new(),
            pending_heard: Vec::new(),
            projection: ProjectScratch::default(),
            side_events_scratch: SideEventsScratch::default(),
            spectator: SpectatorRecord::default(),
            spectator_tick: None,
            sides: [
                Arc::new(SideRecord::with_pool_owner(pool_owner, Team::Radiant)),
                Arc::new(SideRecord::with_pool_owner(pool_owner, Team::Dire)),
            ],
            spare_sides: [None, None],
            side_ticks: [None, None],
            raw_castability: [empty_cast(Team::Radiant), empty_cast(Team::Dire)],
            castability: [empty_cast(Team::Radiant), empty_cast(Team::Dire)],
            castability_ticks: [None, None],
        })
    }

    /// Static match description published to participants in `MatchStart`.
    #[inline]
    pub fn info(&self) -> &MatchInfo {
        &self.info
    }

    /// Current simulation tick.
    #[inline]
    pub fn tick(&self) -> Tick {
        Tick::new(self.world.tick)
    }

    /// Current shifted simulation clock (raw ticks since tick 0 plus clock shift).
    #[inline]
    pub fn clock(&self) -> u32 {
        self.world.clock()
    }

    /// Game-clock tick at which the match horn sounds.
    #[inline]
    pub fn horn_tick(&self) -> u32 {
        self.world.schedule().horn
    }

    /// Current team and hero of a seat, if seated.
    pub fn seat_info(&self, seat: SlotId) -> Option<(Team, dotaoss_proto::HeroId)> {
        self.world.seat(seat).map(|s| (s.team, s.hero))
    }

    /// Cancel any delayed orders queued for `seat` (e.g. immediately upon `LeaveGame`).
    pub fn cancel_seat_orders(&mut self, seat: SlotId) {
        self.line.cancel_slot(seat);
    }

    /// Orders released on the most recent [`Self::step`].
    #[inline]
    pub fn last_taken_orders(&self) -> &[SlotOrder] {
        &self.recorded_slot_orders
    }

    /// Raw authoritative commands released on the most recent [`Self::step`].
    #[inline]
    pub(crate) fn last_commands(&self) -> &[Command] {
        &self.recorded_cmds
    }

    /// Orders refused during the most recent [`Self::step`].
    #[inline]
    pub fn last_refused(&self) -> &[RefusedOrder] {
        &self.refused
    }

    /// Full omniscient events (preserving `SceneAudience` for replay recording) from the most
    /// recent [`Self::step`], clamped to protocol batch limits.
    pub fn replay_events_into(&self, out: &mut Vec<EventKind>) {
        out.clear();
        out.extend(self.events.iter().map(Event::kind));
        crate::game::perspective::clamp_event_batch(out);
    }

    /// Current signed game tick relative to the horn.
    #[inline]
    pub fn game_tick(&self) -> GameTick {
        let horn = i64::from(self.world.schedule().horn);
        let now = i64::from(self.world.clock());
        GameTick::from_since_horn(
            (now - horn).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
        )
    }

    /// High-level lifecycle phase of the match.
    pub fn phase(&self) -> Phase {
        if let Some(outcome) = self.outcome() {
            return Phase::Over(outcome);
        }
        if let Some(pause) = self.world.pause {
            return Phase::Paused {
                by: pause.paused_by,
            };
        }
        if self.world.clock() < self.world.schedule().horn {
            Phase::PreGame
        } else {
            Phase::Playing
        }
    }

    /// Deterministic 64-bit hash of the authoritative simulation state.
    pub fn hash(&self) -> WorldHash {
        WorldHash(self.world.hash())
    }

    /// Authoritative match statistics snapshot.
    pub fn stats(&self) -> MatchStats {
        self.world.match_stats()
    }

    /// Winning side, if the match has ended.
    #[inline]
    pub fn victor(&self) -> Option<Team> {
        self.world.victor()
    }

    /// Terminal match outcome once decided.
    pub fn outcome(&self) -> Option<Outcome> {
        let winner = self.world.victor()?;
        Some(Outcome {
            winner: Some(winner),
            tick: self.tick(),
            stats: self.world.match_stats(),
        })
    }

    /// Independent 256-bit key seeding this match's per-side handle projectors.
    #[inline]
    pub const fn projection_key(&self) -> ProjectionKey {
        self.handles.key()
    }

    /// Read-only snapshots of both sides' handle alias projectors (`[Radiant, Dire]`).
    pub fn projector_states(&self) -> [ProjectorState; 2] {
        [
            ProjectorState::from_side_handles(
                Side::Radiant,
                self.handles.side_handles(Side::Radiant),
            ),
            ProjectorState::from_side_handles(Side::Dire, self.handles.side_handles(Side::Dire)),
        ]
    }

    /// Look up the team of a seated slot.
    pub fn seat_team(&self, seat: SlotId) -> Option<Team> {
        self.world.seat(seat).map(|held| held.team).or_else(|| {
            self.seats
                .iter()
                .find(|&&(slot, _)| slot == seat)
                .map(|&(_, team)| team)
        })
    }

    /// Whether `seat` is an occupied seat in this match.
    pub fn has_seat(&self, seat: SlotId) -> bool {
        self.seat_team(seat).is_some()
    }

    /// Current pause view reflected in snapshots, if paused.
    #[inline]
    pub fn pause(&self) -> Option<PauseView> {
        self.world.pause
    }

    /// Take and clear any pending `Order::DebugPause` request from the last tick.
    pub fn take_debug_pause_request(&mut self) -> Option<SlotId> {
        self.world.debug_pause_request.take()
    }

    /// Submit a player/bot command without connection identity.
    pub fn submit(
        &mut self,
        seat: SlotId,
        seq: u32,
        seen: Option<Tick>,
        cmd: MatchCommand,
    ) -> Result<(), SubmitError> {
        self.submit_from(seat, seq, seen, None, cmd)
    }

    /// Submit a player/bot command, recording the originating connection `PlayerId`
    /// for order settlement telemetry.
    pub fn submit_from(
        &mut self,
        seat: SlotId,
        seq: u32,
        seen: Option<Tick>,
        connection: Option<PlayerId>,
        cmd: MatchCommand,
    ) -> Result<(), SubmitError> {
        if self.world.victor().is_some() {
            return Err(SubmitError::MatchOver);
        }
        let Some(team) = self.seat_team(seat) else {
            return Err(SubmitError::NoSuchSeat(seat));
        };
        match cmd {
            MatchCommand::Unit { unit, order, queue } => {
                let (unit, order) = self.handles.heard(team, unit, order);
                let command = Command {
                    slot: seat,
                    unit,
                    order,
                    queue,
                    seq,
                };
                self.line
                    .give_from(&self.world, command, seen.map(Tick::index), connection)
                    .map_err(SubmitError::Order)
            }
            MatchCommand::Cheat { unit, cheat } => {
                let (unit, order) = self.handles.heard(team, unit, Order::Cheat { cheat });
                let command = Command {
                    slot: seat,
                    unit,
                    order,
                    queue: false,
                    seq,
                };
                self.line
                    .give_from(&self.world, command, seen.map(Tick::index), connection)
                    .map_err(SubmitError::Order)
            }
            MatchCommand::Say(line) => {
                let (canonical, _replay) = self
                    .chat_rates
                    .tactical(
                        self.chat_mode,
                        seat,
                        team,
                        &self.world,
                        &self.handles,
                        &line,
                    )
                    .map_err(SubmitError::Chat)?;
                self.pending_heard.push(Heard {
                    tick: Some(self.world.tick),
                    from: Speaker::Seat(seat),
                    line: canonical,
                });
                Ok(())
            }
        }
    }

    /// Admit a tactical ping line using the match's chat budget, returning `(team_line, replay_line)`.
    pub fn admit_tactical(
        &mut self,
        mode: SeatChat,
        seat: SlotId,
        team: Team,
        line: &Line,
    ) -> Result<(Line, Line), SayRefusal> {
        self.chat_rates
            .tactical(mode, seat, team, &self.world, &self.handles, line)
    }

    /// Admit a text chat line against the seat's text budget.
    pub fn admit_text(&mut self, seat: SlotId) -> Result<(), SayRefusal> {
        self.chat_rates.take_text(seat, self.world.tick)
    }

    /// Apply a host-level connection or lifecycle fact.
    pub fn host(&mut self, fact: HostFact) {
        match fact {
            HostFact::Disconnected(_) | HostFact::Reconnected(_) => {}
            HostFact::Abandoned(slot) => {
                self.line.cancel_slot(slot);
                self.world.abandon_seat(slot);
            }
            HostFact::SetPause(pause) => {
                self.world.pause = pause;
                // Invalidate cached views because `WorldView.pause` reflects `world.pause`.
                self.spectator_tick = None;
                self.side_ticks = [None, None];
            }
        }
    }

    /// Advance the match by one tick, reusing internal step and projection buffers
    /// (zero steady-state heap allocations in non-projectile ticks; bounded `ProjectileLaunched`
    /// event boxing remains until the wire/event layout cleanup).
    pub fn step(&mut self) -> StepReport<'_> {
        self.refused.clear();
        self.heard.clear();
        self.heard.append(&mut self.pending_heard);
        self.line.advance_into(
            &mut self.world,
            &mut self.refused,
            &mut self.released,
            &mut self.recorded_cmds,
            &mut self.events,
        );
        self.recorded_slot_orders.clear();
        self.recorded_slot_orders
            .extend(self.recorded_cmds.iter().map(Command::told));
        self.handles.learn_disguises(&self.world);
        self.spectator_tick = None;
        self.side_ticks = [None, None];
        self.castability_ticks = [None, None];

        let outcome = self.outcome();
        StepReport {
            tick: self.tick(),
            game: Some(self.game_tick()),
            rejected: &self.refused,
            heard: &self.heard,
            outcome,
        }
    }

    /// Side-effect-free admission probe against the exact current world state.
    pub fn check(&self, seat: SlotId, cmd: &MatchCommand) -> Result<Verdict, NoSuchSeat> {
        let Some(team) = self.seat_team(seat) else {
            return Err(NoSuchSeat(seat));
        };
        let (unit, order, queue) = match cmd {
            MatchCommand::Unit { unit, order, queue } => (*unit, *order, *queue),
            MatchCommand::Cheat { unit, cheat } => (*unit, Order::Cheat { cheat: *cheat }, false),
            MatchCommand::Say(_) => return Ok(Verdict::Legal),
        };
        let (unit, order) = self.handles.heard(team, unit, order);
        let resolved =
            match self
                .world
                .resolve_order_slots(seat, unit, dotaoss_core::order_on_map(order))
            {
                Ok(order) => order,
                Err(reason) => return Ok(Verdict::Illegal(reason)),
            };
        match self
            .world
            .check_incoming_order(seat, unit, &resolved, queue, false)
        {
            Ok(()) => Ok(Verdict::Legal),
            Err(reason) => Ok(Verdict::Illegal(reason)),
        }
    }

    /// Lazy, tick-stamped, buffer-reusing omniscient spectator/replay record for the current tick.
    pub fn record(&mut self) -> &SpectatorRecord {
        let tick = self.world.tick;
        if self.spectator_tick != Some(tick) {
            self.spectator.tick = Tick::new(tick);
            if !prepare_recycled_view(&mut self.spectator.view) {
                self.spectator.view = WorldView::default();
            }
            self.world
                .project_into(None, &mut self.spectator.view, &mut self.projection, None);
            self.spectator
                .view
                .order_delays
                .extend(self.line.delay_views(None));
            self.world.side_facts_into(
                &self.spectator.view,
                &mut self.projection,
                &mut self.spectator.side_facts,
            );
            visible_events_into(&self.events, None, &mut self.spectator.events);
            self.spectator.orders.clear();
            self.spectator
                .orders
                .extend_from_slice(&self.recorded_slot_orders);
            self.spectator_tick = Some(tick);
        }
        &self.spectator
    }

    /// Lazy, tick-stamped, zero-alloc fog-filtered side record for `team`.
    ///
    /// When callers clone the returned `Arc<SideRecord>`, pass it back to [`Self::recycle_side`]
    /// once finished so subsequent ticks reuse its inner `Vec` capacities with zero allocations.
    pub fn side(&mut self, team: Side) -> &Arc<SideRecord> {
        self.project_side(team, false).0
    }

    /// Project `team`'s fog-filtered side record and (when `observe_castability` is true) both
    /// the team-remapped bot castability view and the unremapped replay castability view in one pass.
    pub fn project_side(
        &mut self,
        team: Side,
        observe_castability: bool,
    ) -> (
        &Arc<SideRecord>,
        Option<&WorkshopCastabilityView>,
        Option<&WorkshopCastabilityView>,
    ) {
        let idx = team.index();
        let tick = self.world.tick;
        let need_side = self.side_ticks[idx] != Some(tick);
        let need_cast = observe_castability && self.castability_ticks[idx] != Some(tick);
        if need_side || need_cast {
            let mut replaced = false;
            if Arc::strong_count(&self.sides[idx]) > 1 {
                if let Some(spare) = self.spare_sides[idx].take()
                    && Arc::strong_count(&spare) == 1
                {
                    self.sides[idx] = spare;
                }
                replaced = true;
            }
            let record = Arc::make_mut(&mut self.sides[idx]);
            record.tag_pool_owner(self.pool_owner);
            record.tick = Tick::new(tick);
            record.team = team.team();
            if !prepare_recycled_view(&mut record.view) {
                record.view = WorldView::default();
            }
            write_side_view_into(
                &self.world,
                &self.line,
                &mut self.handles,
                team.team(),
                &mut record.view,
                &mut self.projection,
                observe_castability.then_some(&mut self.raw_castability[idx]),
            );
            if observe_castability {
                self.castability[idx].tick = self.raw_castability[idx].tick;
                self.castability[idx].team = self.raw_castability[idx].team;
                self.castability[idx].units.clear();
                self.castability[idx]
                    .units
                    .extend_from_slice(&self.raw_castability[idx].units);
                self.castability[idx].remap(|id| self.handles.name_of(team.team(), id));
                self.castability_ticks[idx] = Some(tick);
            }
            if need_side || replaced {
                side_events_into(
                    &self.events,
                    &mut self.handles,
                    team.team(),
                    tick,
                    &mut self.side_events_scratch,
                    &mut record.events,
                );
                let world = &self.world;
                let seats = &self.seats;
                side_orders_into(
                    &self.recorded_slot_orders,
                    |slot| {
                        world
                            .seat(slot)
                            .map(|held| held.team)
                            .or_else(|| seats.iter().find(|&&(s, _)| s == slot).map(|&(_, t)| t))
                    },
                    (&mut self.handles, team.team()),
                    tick,
                    &mut record.orders,
                );
                self.side_ticks[idx] = Some(tick);
            }
        }
        let has_cast = observe_castability && !self.raw_castability[idx].units.is_empty();
        (
            &self.sides[idx],
            has_cast.then_some(&self.castability[idx]),
            has_cast.then_some(&self.raw_castability[idx]),
        )
    }

    /// Swap a recycled `WorldView` buffer into `team`'s active `SideRecord` slot before
    /// projecting, invalidating that side's cached tick so the next projection writes into it.
    pub(crate) fn replace_side_view(&mut self, team: Side, view: WorldView) {
        let idx = team.index();
        if let Some(record) = Arc::get_mut(&mut self.sides[idx]) {
            record.view = view;
        } else {
            let mut fresh = SideRecord::with_pool_owner(self.pool_owner, team.team());
            fresh.view = view;
            self.sides[idx] = Arc::new(fresh);
        }
        self.side_ticks[idx] = None;
        self.castability_ticks[idx] = None;
    }

    /// Move the projected `WorldView` out of `team`'s active `SideRecord` slot without cloning,
    /// invalidating that side's cache so any later `side()` call projects afresh.
    pub(crate) fn take_side_view(&mut self, team: Side) -> WorldView {
        let idx = team.index();
        self.side_ticks[idx] = None;
        if let Some(record) = Arc::get_mut(&mut self.sides[idx]) {
            core::mem::take(&mut record.view)
        } else {
            self.sides[idx].view.clone()
        }
    }

    /// Project only `team`'s view (and optional castability) without running event/order handle
    /// renaming — used by [`crate::local::LocalMatch::restate`] after out-of-band world edits.
    pub(crate) fn project_side_view_only(
        &mut self,
        team: Side,
        mut view: WorldView,
    ) -> (WorldView, Option<WorkshopCastabilityView>) {
        let idx = team.index();
        if !prepare_recycled_view(&mut view) {
            view = WorldView::default();
        }
        write_side_view_into(
            &self.world,
            &self.line,
            &mut self.handles,
            team.team(),
            &mut view,
            &mut self.projection,
            Some(&mut self.raw_castability[idx]),
        );
        let workshop = (!self.raw_castability[idx].units.is_empty()).then(|| {
            let mut local = self.raw_castability[idx].clone();
            local.remap(|id| self.handles.name_of(team.team(), id));
            local
        });
        (view, workshop)
    }

    /// Project a non-playable team (`Team::Neutral` / `Team::Demo`) view and optional events.
    pub(crate) fn project_other_team(
        &mut self,
        team: Team,
        with_events: bool,
    ) -> (WorldView, Vec<EventKind>) {
        let mut view = WorldView::default();
        write_side_view_into(
            &self.world,
            &self.line,
            &mut self.handles,
            team,
            &mut view,
            &mut self.projection,
            None,
        );
        let mut events = Vec::new();
        if with_events {
            side_events_into(
                &self.events,
                &mut self.handles,
                team,
                self.world.tick,
                &mut self.side_events_scratch,
                &mut events,
            );
        }
        (view, events)
    }

    /// Re-learn disguises and invalidate cached tick projections after external world mutation.
    pub(crate) fn invalidate_projections(&mut self) {
        self.handles.learn_disguises(&self.world);
        self.spectator_tick = None;
        self.side_ticks = [None, None];
        self.castability_ticks = [None, None];
    }

    /// Side-projected handle `team` knows authoritative `world_id` by, once told of it.
    pub(crate) fn handle_of_wire(&self, team: Team, world_id: EntityId) -> Option<EntityId> {
        self.handles.name_of(team, world_id)
    }

    /// Authoritative wire [`EntityId`] named by `team`'s projected `handle`, while it still stands.
    pub(crate) fn wire_named(&self, team: Team, handle: EntityId) -> Option<EntityId> {
        let order = Order::Move {
            target: dotaoss_proto::Target::None,
        };
        let (named, _) = self.handles.heard(team, Some(handle), order);
        self.world.of_wire(named?).map(crate::game::wire_id)
    }

    /// Authoritative [`crate::game::Entity`] named by `team`'s projected `handle`, while it stands.
    #[cfg(any(test, feature = "unstable"))]
    pub(crate) fn entity_named(&self, team: Team, handle: EntityId) -> Option<crate::game::Entity> {
        let order = Order::Move {
            target: dotaoss_proto::Target::None,
        };
        let (named, _) = self.handles.heard(team, Some(handle), order);
        self.world.of_wire(named?)
    }

    #[cfg(test)]
    pub(crate) fn pooled_units(&self) -> usize {
        self.projection.pooled_units()
    }

    #[cfg(test)]
    pub(crate) fn give_and_advance_for_test(&mut self, cmd: Command, seen: u32) {
        self.line
            .give(&self.world, cmd, Some(seen))
            .expect("admitted test command");
        self.refused.clear();
        self.line.advance_into(
            &mut self.world,
            &mut self.refused,
            &mut self.released,
            &mut self.recorded_cmds,
            &mut self.events,
        );
        self.recorded_slot_orders.clear();
        self.recorded_slot_orders
            .extend(self.recorded_cmds.iter().map(Command::told));
        self.handles.learn_disguises(&self.world);
        self.spectator_tick = None;
        self.side_ticks = [None, None];
        self.castability_ticks = [None, None];
    }

    /// Return a cloned `Arc<SideRecord>` so future [`Self::side`] calls reuse its buffers.
    ///
    /// Foreign records (from another or cloned [`Match`]), still-shared `Arc`s, and oversized
    /// views are ignored cleanly.
    pub fn recycle_side(&mut self, mut record: Arc<SideRecord>) {
        if record.pool_owner() != self.pool_owner {
            return;
        }
        let Some(side) = Side::from_team(record.team) else {
            return;
        };
        let idx = side.index();
        if Arc::ptr_eq(&record, &self.sides[idx]) {
            drop(record);
            return;
        }
        if self.spare_sides[idx].is_none()
            && let Some(inner) = Arc::get_mut(&mut record)
            && prepare_recycled_view(&mut inner.view)
        {
            inner.events.clear();
            inner.orders.clear();
            self.spare_sides[idx] = Some(record);
        }
    }

    /// Orders of one specific seat taken on the current tick, translated into that side's names.
    pub fn seat_orders_into(&mut self, seat: SlotId, team: Side, out: &mut Vec<SlotOrder>) {
        seat_orders_into(
            &self.recorded_slot_orders,
            seat,
            (&mut self.handles, team.team()),
            self.world.tick,
            out,
        );
    }

    /// Current tick's authoritative gameplay sight.
    #[inline]
    pub fn sight(&self) -> Sight<'_> {
        Sight(&self.world)
    }

    /// Populate hero vision audit rows for the current tick.
    pub fn audit_hero_vision(&self, out: &mut Vec<HeroVisionAudit>) {
        self.world.audit_hero_vision(out);
    }

    /// Lazy workshop castability snapshot for `team` on the current tick, if any unit has entries.
    pub fn castability(&mut self, team: Side) -> Option<&WorkshopCastabilityView> {
        self.project_side(team, true).1
    }

    /// Catch-up neutral crafting events for a mid-match spectator (`None` = omniscient, `Some` = side),
    /// translated into the team's opaque handles when `viewing` is `Some`.
    pub fn neutral_crafting_catchup(&mut self, viewing: Option<Side>) -> Vec<EventKind> {
        let mut events = self
            .world
            .neutral_crafting_catchup_events(viewing.map(Side::team));
        if let Some(side) = viewing {
            self.handles
                .tell_events(side.team(), self.world.tick, &mut events);
        }
        events
    }

    /// Authoritative events emitted during the most recent [`Self::step`].
    #[inline]
    pub fn last_events(&self) -> &[Event] {
        &self.events
    }
}

#[cfg(test)]
mod tests {
    use dotaoss_core::{DOTA_ID, rules_for};
    use dotaoss_proto::{HeroId, MapId, RulePreset};

    use super::*;

    fn five_vs_five_picks() -> Vec<Pick> {
        let heroes = [
            HeroId::SHADOW_FIEND,
            HeroId::SVEN,
            HeroId::CRYSTAL_MAIDEN,
            HeroId::LINA,
            HeroId::AXE,
            HeroId::PUDGE,
            HeroId::QUEEN_OF_PAIN,
            HeroId::DRAGON_KNIGHT,
            HeroId::BANE,
            HeroId::ZEUS,
        ];
        heroes
            .into_iter()
            .enumerate()
            .map(|(i, hero)| Pick {
                slot: SlotId(i as u8),
                team: if i < 5 { Team::Radiant } else { Team::Dire },
                hero,
            })
            .collect()
    }

    #[test]
    fn match_new_returns_err_instead_of_panicking_on_refused_setup() {
        let mut rules = rules_for(DOTA_ID, RulePreset::HeroDemo);
        rules.needs_cheats = true;
        let setup = MatchSetup {
            map: MapId(99),
            rules,
            mode: TickMode::Lockstep,
            ack_timeout_ticks: 30,
            draft: DraftSetup::Fixed(five_vs_five_picks()),
            delays: Vec::new(),
            starting_gold_lost: Vec::new(),
            neutral_items: false,
            catalogue: Catalogue::FULL,
            sandbox: None,
            chat: SeatChat::Pings,
        };
        let secrets = MatchSecrets::from_seed(7);
        let err = Match::new(&setup, &secrets).err().expect("refused map id");
        assert!(
            matches!(
                err,
                SetupError::Config(MatchConfigError::UnsupportedMap { .. })
            ),
            "expected UnsupportedMap, got {err:?}"
        );
    }

    #[test]
    fn match_step_exposes_phase_sight_audit_and_recycled_projections() {
        let setup = MatchSetup {
            map: DOTA_ID,
            rules: rules_for(DOTA_ID, RulePreset::Default),
            mode: TickMode::Lockstep,
            ack_timeout_ticks: 30,
            draft: DraftSetup::Fixed(five_vs_five_picks()),
            delays: Vec::new(),
            starting_gold_lost: Vec::new(),
            neutral_items: true,
            catalogue: Catalogue::FULL,
            sandbox: None,
            chat: SeatChat::Pings,
        };
        let secrets = MatchSecrets::from_seed(42);
        let mut m = Match::new(&setup, &secrets).expect("valid 5v5 setup");
        assert_eq!(m.tick(), Tick::ZERO);
        assert_eq!(m.phase(), Phase::PreGame);
        let report = m.step();
        assert_eq!(report.tick, Tick::new(1));
        assert!(report.outcome.is_none());
        let rec = m.record();
        assert_eq!(rec.tick, Tick::new(1));
        assert!(!rec.view.units.is_empty());
        let rad = Arc::clone(m.side(Side::Radiant));
        let dire = Arc::clone(m.side(Side::Dire));
        assert_eq!(rad.team, Team::Radiant);
        assert_eq!(dire.team, Team::Dire);
        m.recycle_side(rad);
        m.recycle_side(dire);
        let mut audits = Vec::new();
        m.audit_hero_vision(&mut audits);
        assert_eq!(audits.len(), 10);
        let fountains = dotaoss_core::map_of(DOTA_ID).fountains;
        assert!(m.sight().lit(Team::Radiant, fountains[0]));
        assert!(!m.sight().lit(Team::Radiant, fountains[1]));
    }

    #[test]
    fn castability_after_side_clone_and_recycle_preserves_tick_events_and_orders() {
        use dotaoss_proto::ItemId;

        let setup = MatchSetup {
            map: DOTA_ID,
            rules: rules_for(DOTA_ID, RulePreset::Default),
            mode: TickMode::Lockstep,
            ack_timeout_ticks: 30,
            draft: DraftSetup::Fixed(five_vs_five_picks()),
            delays: Vec::new(),
            starting_gold_lost: Vec::new(),
            neutral_items: false,
            catalogue: Catalogue::FULL,
            sandbox: None,
            chat: SeatChat::Pings,
        };
        let mut m = Match::new(&setup, &MatchSecrets::from_seed(99)).expect("valid setup");

        // Tick 1: Radiant slot 0 buys an Iron Branch so tick 1 carries distinct orders & events.
        m.submit(
            SlotId(0),
            1,
            Some(m.tick()),
            MatchCommand::Unit {
                unit: None,
                order: Order::Buy {
                    item: ItemId::IRON_BRANCH,
                },
                queue: false,
            },
        )
        .expect("buy branch");
        let _ = m.step();
        let prev = Arc::clone(m.side(Side::Radiant));
        let prev_events = prev.events.clone();
        let prev_orders = prev.orders.clone();
        assert!(!prev_events.is_empty(), "tick 1 must produce events");
        assert!(!prev_orders.is_empty(), "tick 1 must produce orders");

        // Tick 2: Radiant slot 0 buys a Healing Salve so tick 2 has distinct orders & events.
        m.submit(
            SlotId(0),
            2,
            Some(m.tick()),
            MatchCommand::Unit {
                unit: None,
                order: Order::Buy {
                    item: ItemId::HEALING_SALVE,
                },
                queue: false,
            },
        )
        .expect("buy salve");
        let _ = m.step();
        let cur = Arc::clone(m.side(Side::Radiant));
        assert_ne!(
            cur.events, prev_events,
            "tick 2 events must differ from tick 1"
        );
        assert_ne!(
            cur.orders, prev_orders,
            "tick 2 orders must differ from tick 1"
        );

        // Recycle tick 1's Arc while tick 2's Arc is still held, then query castability(Radiant).
        // `project_side` swaps `prev` out of `spare_sides` and must rewrite events & orders too.
        m.recycle_side(prev);
        let _ = m.castability(Side::Radiant);
        let after = m.side(Side::Radiant);
        assert_eq!(after.tick, cur.tick);
        assert_eq!(after.view, cur.view);
        assert_eq!(
            after.events, cur.events,
            "castability() after spare swap must preserve tick 2 events"
        );
        assert_eq!(
            after.orders, cur.orders,
            "castability() after spare swap must preserve tick 2 orders"
        );
    }

    #[test]
    fn recycle_side_rejects_foreign_and_cloned_match_records() {
        let setup = MatchSetup {
            map: DOTA_ID,
            rules: rules_for(DOTA_ID, RulePreset::Default),
            mode: TickMode::Lockstep,
            ack_timeout_ticks: 30,
            draft: DraftSetup::Fixed(five_vs_five_picks()),
            delays: Vec::new(),
            starting_gold_lost: Vec::new(),
            neutral_items: false,
            catalogue: Catalogue::FULL,
            sandbox: None,
            chat: SeatChat::Pings,
        };
        let mut m1 = Match::new(&setup, &MatchSecrets::from_seed(1)).expect("m1");
        let mut m2 = Match::new(&setup, &MatchSecrets::from_seed(2)).expect("m2");
        let mut m3 = m1.clone();
        let _ = m1.step();
        let _ = m2.step();
        let _ = m3.step();

        let from_m2 = Arc::clone(m2.side(Side::Radiant));
        let from_m3 = Arc::clone(m3.side(Side::Radiant));
        // Step m2 and m3 again so strong_count on `from_m2`/`from_m3` drops to 1.
        let _ = m2.step();
        let _ = m2.side(Side::Radiant);
        let _ = m3.step();
        let _ = m3.side(Side::Radiant);
        // Drop m2/m3 so `from_m2`/`from_m3` are guaranteed unshared.
        drop(m2);
        drop(m3);

        m1.recycle_side(from_m2);
        assert!(
            m1.spare_sides[Side::Radiant.index()].is_none(),
            "foreign Match's SideRecord must be rejected"
        );
        m1.recycle_side(from_m3);
        assert!(
            m1.spare_sides[Side::Radiant.index()].is_none(),
            "cloned Match's SideRecord must be rejected"
        );

        // Same-match unshared SideRecord from an earlier tick IS admitted into spare_sides.
        let from_m1_t1 = Arc::clone(m1.side(Side::Radiant));
        let _ = m1.step();
        let _ = m1.side(Side::Radiant);
        assert_eq!(Arc::strong_count(&from_m1_t1), 1);
        m1.recycle_side(from_m1_t1);
        assert!(
            m1.spare_sides[Side::Radiant.index()].is_some(),
            "same-match unshared SideRecord must be admitted"
        );
    }

    #[test]
    fn match_and_local_match_agree_per_tick() {
        use crate::local::{LocalMatch, LocalMessage};
        use dotaoss_proto::{AbilitySlot, ItemId, OutgoingOrder, ReplayRecord, ServerMsg, Target};

        let picks = vec![
            Pick {
                slot: SlotId(0),
                team: Team::Radiant,
                hero: HeroId::SHADOW_FIEND,
            },
            Pick {
                slot: SlotId(1),
                team: Team::Dire,
                hero: HeroId::QUEEN_OF_PAIN,
            },
        ];
        let secrets = MatchSecrets::from_seed(0xC0DE_4242);
        let cfg = MatchConfig {
            match_id: secrets.match_id,
            master_key: secrets.master_key,
            stream: secrets.stream,
            picks,
            map: DOTA_ID,
            rules: rules_for(DOTA_ID, RulePreset::SoloMid),
            mode: TickMode::Lockstep,
            ack_timeout_ticks: 30,
            cheats: false,
            spawn_modifiers: Vec::new(),
            immortal_structures: false,
            immortal_heroes: false,
            neutral_items: true,
            starting_gold_lost: Vec::new(),
            economy_events: Vec::new(),
            catalogue: Catalogue::FULL,
            death_limit_override: None,
            fixed_respawn_override: None,
            skip_fountain_linger: false,
        };
        let delays = [OrderDelay { base: 2, jitter: 1 }, OrderDelay::NONE];

        let (mut local, opening) =
            LocalMatch::new_shared(&cfg, &delays, true).expect("local match");
        let mut machine =
            Match::from_config(&cfg, &delays, SeatChat::Pings).expect("match machine");

        let extract_stream = |stream: &[LocalMessage]| {
            let mut snap = None;
            let mut evts = None;
            let mut cast = None;
            for msg in stream {
                match msg {
                    LocalMessage::Snapshot(v) => snap = Some(v.as_ref().clone()),
                    LocalMessage::Events { events, .. } => evts = Some(events.clone()),
                    LocalMessage::Wire(w) => {
                        if let ServerMsg::WorkshopCastability(c) = w.as_ref() {
                            cast = Some(c.clone());
                        }
                    }
                }
            }
            (snap.expect("snapshot"), evts.expect("events"), cast)
        };

        let check_tick = |machine: &mut Match,
                          local: &mut LocalMatch,
                          streams: &[Vec<LocalMessage>],
                          expected_orders: Option<&[Command]>| {
            let tick = machine.tick().index();
            assert_eq!(tick, local.tick(), "tick index diverged");
            assert_eq!(
                machine.hash().0,
                local.hash(),
                "world hash diverged at tick {tick}"
            );

            if let Some(cmds) = expected_orders {
                let local_slot_orders: Vec<SlotOrder> = cmds.iter().map(Command::told).collect();
                assert_eq!(
                    machine.last_taken_orders(),
                    local_slot_orders.as_slice(),
                    "taken orders diverged at tick {tick}"
                );
            }

            let mut match_tape = Vec::new();
            match_tape.push(ReplayRecord::Orders {
                tick,
                orders: machine.last_taken_orders().to_vec(),
            });
            let (full_view, side_facts) = {
                let rec = machine.record();
                (rec.view.clone(), rec.side_facts.clone())
            };
            if !side_facts.is_empty() {
                match_tape.push(ReplayRecord::SideFacts(side_facts));
            }
            match_tape.push(ReplayRecord::Msg(ServerMsg::Snapshot { view: full_view }));

            let mut raw_casts = Vec::new();
            for (seat_idx, side) in [(0usize, Side::Radiant), (1usize, Side::Dire)] {
                let (local_view, local_events, local_cast) = extract_stream(&streams[seat_idx]);
                let (side_rec, bot_cast, raw_cast) = machine.project_side(side, true);
                assert_eq!(
                    side_rec.view, local_view,
                    "{side:?} side view diverged at tick {tick}"
                );
                assert_eq!(
                    side_rec.events, local_events,
                    "{side:?} side events diverged at tick {tick}"
                );
                assert_eq!(
                    bot_cast.cloned(),
                    local_cast,
                    "{side:?} castability diverged at tick {tick}"
                );
                if let Some(raw) = raw_cast {
                    raw_casts.push(raw.clone());
                }
            }
            for raw in raw_casts {
                match_tape.push(ReplayRecord::Msg(ServerMsg::WorkshopCastability(raw)));
            }
            let mut wire_events = Vec::new();
            machine.replay_events_into(&mut wire_events);
            if !wire_events.is_empty() {
                match_tape.push(ReplayRecord::Msg(ServerMsg::Events {
                    tick,
                    events: wire_events,
                }));
            }
            if let Some(outcome) = machine.outcome() {
                match_tape.push(ReplayRecord::Msg(ServerMsg::MatchOver {
                    winner: outcome.winner.expect("winner"),
                    stats: outcome.stats,
                }));
            }
            let local_tape = local.take_records();
            assert_eq!(
                match_tape, local_tape,
                "replay tape diverged at tick {tick}"
            );
        };

        // Tick 1 (LocalMatch::new_shared advances tick 0 -> 1 during construction).
        let _ = machine.step();
        check_tick(&mut machine, &mut local, &opening, None);

        // Drive past the SoloMid horn with real orders (buy, learn, move, attack-move).
        let target_ticks = machine.horn_tick() + 120;
        let mut seq = [0u32; 2];
        for step_idx in 2..=target_ticks {
            let mut rad_orders = Vec::new();
            let mut dire_orders = Vec::new();
            let seen = machine.tick().index();
            if step_idx == 2 {
                seq[0] += 1;
                rad_orders.push(OutgoingOrder {
                    seq: seq[0],
                    unit: None,
                    order: Order::Buy {
                        item: ItemId::IRON_BRANCH,
                    },
                    queue: false,
                    seen,
                });
                seq[1] += 1;
                dire_orders.push(OutgoingOrder {
                    seq: seq[1],
                    unit: None,
                    order: Order::Buy {
                        item: ItemId::FAERIE_FIRE,
                    },
                    queue: false,
                    seen,
                });
            } else if step_idx == 5 {
                seq[0] += 1;
                rad_orders.push(OutgoingOrder {
                    seq: seq[0],
                    unit: None,
                    order: Order::Learn {
                        slot: AbilitySlot(0),
                    },
                    queue: false,
                    seen,
                });
                seq[1] += 1;
                dire_orders.push(OutgoingOrder {
                    seq: seq[1],
                    unit: None,
                    order: Order::Learn {
                        slot: AbilitySlot(0),
                    },
                    queue: false,
                    seen,
                });
            } else if step_idx == 10 || step_idx == machine.horn_tick() + 30 {
                seq[0] += 1;
                rad_orders.push(OutgoingOrder {
                    seq: seq[0],
                    unit: None,
                    order: Order::Attack {
                        target: Target::Pos(Vec2::from_ints(-200, -200)),
                    },
                    queue: false,
                    seen,
                });
                seq[1] += 1;
                dire_orders.push(OutgoingOrder {
                    seq: seq[1],
                    unit: None,
                    order: Order::Attack {
                        target: Target::Pos(Vec2::from_ints(200, 200)),
                    },
                    queue: false,
                    seen,
                });
            } else if step_idx == 20 {
                seq[0] += 1;
                rad_orders.push(OutgoingOrder {
                    seq: seq[0],
                    unit: None,
                    order: Order::Move {
                        target: Target::Pos(Vec2::from_ints(-800, -800)),
                    },
                    queue: false,
                    seen,
                });
            }

            for (slot_idx, orders) in [(0u8, &rad_orders), (1u8, &dire_orders)] {
                for o in orders {
                    machine
                        .submit(
                            SlotId(slot_idx),
                            o.seq,
                            Some(Tick::new(o.seen)),
                            MatchCommand::Unit {
                                unit: o.unit,
                                order: o.order,
                                queue: o.queue,
                            },
                        )
                        .expect("match submit");
                }
            }
            let _ = machine.step();
            let local_step = local
                .step_shared(&[rad_orders.as_slice(), dire_orders.as_slice()], &[])
                .expect("local step");
            check_tick(
                &mut machine,
                &mut local,
                &local_step.streams,
                Some(&local_step.orders),
            );
            local.recycle_streams(local_step.streams);
        }
    }

    #[test]
    fn match_config_debug_redacts_master_key_and_stream() {
        let cfg = MatchConfig {
            match_id: 42,
            master_key: [0xAB; 32],
            stream: 0x1234_5678_9ABC_DEF0,
            picks: Vec::new(),
            map: DOTA_ID,
            rules: rules_for(DOTA_ID, RulePreset::Default),
            mode: TickMode::Lockstep,
            ack_timeout_ticks: 30,
            cheats: false,
            spawn_modifiers: Vec::new(),
            immortal_structures: false,
            immortal_heroes: false,
            neutral_items: false,
            starting_gold_lost: Vec::new(),
            economy_events: Vec::new(),
            catalogue: Catalogue::FULL,
            death_limit_override: None,
            fixed_respawn_override: None,
            skip_fountain_linger: false,
        };
        let rendered = format!("{cfg:?}");
        assert!(rendered.contains("master_key: \"[redacted]\""));
        assert!(rendered.contains("stream: \"[redacted]\""));
        assert!(
            !rendered.contains("171"),
            "master_key byte leaked: {rendered}"
        );
        assert!(
            !rendered.contains(&0x1234_5678_9ABC_DEF0_u64.to_string()),
            "stream secret leaked: {rendered}"
        );
    }

    #[test]
    fn world_sight_matches_core_vision_sight_compute_into() {
        use dotaoss_core::match_info::MatchGeometry;
        use dotaoss_core::vision::{Sight as CoreSight, SightCache, SightMap, VisionFrame};

        let setup = MatchSetup {
            map: DOTA_ID,
            rules: rules_for(DOTA_ID, RulePreset::Default),
            mode: TickMode::Lockstep,
            ack_timeout_ticks: 30,
            draft: DraftSetup::Fixed(five_vs_five_picks()),
            delays: Vec::new(),
            starting_gold_lost: Vec::new(),
            neutral_items: false,
            catalogue: Catalogue::FULL,
            sandbox: None,
            chat: SeatChat::Pings,
        };
        let mut m = Match::new(&setup, &MatchSecrets::from_seed(31337)).expect("match");
        let geometry = MatchGeometry::new(m.info()).expect("geometry");
        let sight_map = SightMap::from_geometry(&geometry).expect("sight map");
        let mut cache = SightCache::new();
        let mut core_sight = CoreSight::default();

        for _ in 0..30 {
            let _ = m.step();
        }
        let rec = m.record().clone();
        CoreSight::compute_into(
            &sight_map,
            rec.tick,
            &VisionFrame::from_view(&rec.view),
            &mut cache,
            &mut core_sight,
        )
        .expect("compute core sight");
        let world_sight = m.sight();
        let samples = [
            m.info().fountains[0],
            m.info().fountains[1],
            Vec2::from_ints(9216, 9216),
            Vec2::from_ints(7000, 7000),
            Vec2::from_ints(11500, 11500),
        ];
        for team in [Team::Radiant, Team::Dire] {
            for pt in samples {
                assert_eq!(
                    world_sight.lit(team, pt),
                    core_sight.lit(team, pt),
                    "lit mismatch for {team:?} at {pt:?}"
                );
                assert_eq!(
                    world_sight.true_sight(team, pt, Fixed::from_int(24)),
                    core_sight.true_sight(team, pt, Fixed::from_int(24)),
                    "true_sight mismatch for {team:?} at {pt:?}"
                );
            }
        }
    }

    #[test]
    fn live_match_side_matches_side_projector_byte_for_byte() {
        use dotaoss_core::match_info::MatchGeometry;
        use dotaoss_core::projection::SideProjector;
        use dotaoss_core::vision::{Sight as CoreSight, SightCache, SightMap, VisionFrame};

        let setup = MatchSetup {
            map: DOTA_ID,
            rules: rules_for(DOTA_ID, RulePreset::Default),
            mode: TickMode::Lockstep,
            ack_timeout_ticks: 30,
            draft: DraftSetup::Fixed(five_vs_five_picks()),
            delays: Vec::new(),
            starting_gold_lost: Vec::new(),
            neutral_items: false,
            catalogue: Catalogue::FULL,
            sandbox: None,
            chat: SeatChat::Pings,
        };
        let mut m = Match::new(&setup, &MatchSecrets::from_seed(9001)).expect("match");
        let info = m.info().clone();
        let key = m.projection_key();
        let geometry = MatchGeometry::new(&info).expect("geometry");
        let sight_map = SightMap::from_geometry(&geometry).expect("sight map");
        let mut cache = SightCache::new();
        let mut core_sight = CoreSight::default();

        let mut proj_none = [
            SideProjector::new(Side::Radiant, &info, key).expect("rad proj"),
            SideProjector::new(Side::Dire, &info, key).expect("dire proj"),
        ];
        let mut proj_some = [
            SideProjector::new(Side::Radiant, &info, key).expect("rad proj some"),
            SideProjector::new(Side::Dire, &info, key).expect("dire proj some"),
        ];
        let mut out_none = [
            SideRecord::empty(Team::Radiant),
            SideRecord::empty(Team::Dire),
        ];
        let mut out_some = [
            SideRecord::empty(Team::Radiant),
            SideRecord::empty(Team::Dire),
        ];

        // Tick 0 and 45 subsequent ticks (crossing hero movement + creep/tower sight).
        for step_idx in 0..=45u32 {
            if step_idx == 5 {
                m.submit(
                    SlotId(0),
                    1,
                    Some(m.tick()),
                    MatchCommand::Unit {
                        unit: None,
                        order: Order::Move {
                            target: dotaoss_proto::Target::Pos(Vec2::from_ints(9216, 9216)),
                        },
                        queue: false,
                    },
                )
                .expect("submit radiant move");
                m.submit(
                    SlotId(5),
                    1,
                    Some(m.tick()),
                    MatchCommand::Unit {
                        unit: None,
                        order: Order::Move {
                            target: dotaoss_proto::Target::Pos(Vec2::from_ints(9216, 9216)),
                        },
                        queue: false,
                    },
                )
                .expect("submit dire move");
            }
            let rec = m.record().clone();
            CoreSight::compute_into(
                &sight_map,
                rec.tick,
                &VisionFrame::from_view(&rec.view),
                &mut cache,
                &mut core_sight,
            )
            .expect("core sight");
            for side in Side::ALL {
                let idx = side.index();
                let live = Arc::clone(m.side(side));
                proj_none[idx]
                    .project_into(&rec, None, &mut out_none[idx])
                    .expect("project none");
                proj_some[idx]
                    .project_into(&rec, Some(&core_sight), &mut out_some[idx])
                    .expect("project some");
                assert_eq!(
                    out_none[idx], out_some[idx],
                    "sight:None vs sight:Some mismatch at tick {step_idx} for {side:?}"
                );
                assert_eq!(
                    dotaoss_proto::encode_frame_to_vec(&live.view).expect("encode live"),
                    dotaoss_proto::encode_frame_to_vec(&out_none[idx].view).expect("encode proj"),
                    "live Match::side vs SideProjector view mismatch at tick {step_idx} for {side:?}"
                );
                assert_eq!(
                    live.events, out_none[idx].events,
                    "live vs SideProjector events mismatch at tick {step_idx} for {side:?}"
                );
                assert_eq!(
                    live.orders, out_none[idx].orders,
                    "live vs SideProjector orders mismatch at tick {step_idx} for {side:?}"
                );
                m.recycle_side(live);
            }
            let _ = m.step();
        }
    }
}
