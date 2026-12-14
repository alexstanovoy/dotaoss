//! Host-agnostic deterministic match machine.
//!
//! [`Match`] wraps the ECS world, order delay line, per-side handle alias tables,
//! chat rate limiter, and recycled projection buffers into one host-independent
//! state machine that can be stepped synchronously on native or `wasm32` targets.

use core::fmt;
use std::sync::Arc;

use dotaoss_core::Catalogue;
use dotaoss_core::admission::Verdict;
use dotaoss_proto::{
    Cheat, DraftedKit, EntityId, EventKind, Fixed, GameTick, Heard, Line, MapId, MatchInfo,
    MatchRules, MatchStats, Order, PauseView, Pick, PlayerId, RejectReason, SayRefusal, SideFacts,
    SlotId, SlotOrder, Speaker, Team, Tick, TickMode, Vec2, WorkshopCastabilityView, WorldView,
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

/// Playable team side (`Radiant` or `Dire`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    Radiant,
    Dire,
}

impl Side {
    /// Both playable sides in canonical `[Radiant, Dire]` order.
    pub const ALL: [Side; 2] = [Side::Radiant, Side::Dire];

    /// Dense `0..2` index (`Radiant = 0`, `Dire = 1`).
    #[inline]
    pub const fn index(self) -> usize {
        match self {
            Side::Radiant => 0,
            Side::Dire => 1,
        }
    }

    /// Corresponding protocol [`Team`].
    #[inline]
    pub const fn team(self) -> Team {
        match self {
            Side::Radiant => Team::Radiant,
            Side::Dire => Team::Dire,
        }
    }

    /// Convert a playable [`Team`] into a [`Side`].
    #[inline]
    pub const fn from_team(team: Team) -> Option<Self> {
        match team {
            Team::Radiant => Some(Side::Radiant),
            Team::Dire => Some(Side::Dire),
            Team::Neutral | Team::Demo => None,
        }
    }

    /// The opposing playable side.
    #[inline]
    pub const fn enemy(self) -> Self {
        match self {
            Side::Radiant => Side::Dire,
            Side::Dire => Side::Radiant,
        }
    }
}

impl From<Side> for Team {
    #[inline]
    fn from(side: Side) -> Self {
        side.team()
    }
}

/// 64-bit deterministic hash of the authoritative simulation state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WorldHash(pub u64);

/// Independent 256-bit key for side projection handle aliasing (redacted [`fmt::Debug`]).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ProjectionKey([u8; 32]);

impl ProjectionKey {
    /// Construct a projection key from raw bytes.
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// Raw key bytes.
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl fmt::Debug for ProjectionKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ProjectionKey([redacted])")
    }
}

/// Read-only counters describing one side's alias projector state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProjectorState {
    pub team: Side,
    pub next_handle: u32,
    pub known_handles: usize,
    pub disguised_heroes: usize,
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

/// Complete omniscient tick record for spectators and replay writers, reused in place.
#[derive(Clone, Debug, Default)]
pub struct SpectatorRecord {
    pub tick: Tick,
    pub view: WorldView,
    pub side_facts: SideFacts,
    pub events: Vec<EventKind>,
    pub orders: Vec<SlotOrder>,
}

/// Fog-filtered, handle-aliased tick record for one side, recycled via `Arc`.
#[derive(Clone, Debug)]
pub struct SideRecord {
    pub tick: Tick,
    pub team: Team,
    pub view: WorldView,
    pub events: Vec<EventKind>,
    pub orders: Vec<SlotOrder>,
}

impl SideRecord {
    fn empty(team: Team) -> Self {
        Self {
            tick: Tick::ZERO,
            team,
            view: WorldView::default(),
            events: Vec::new(),
            orders: Vec::new(),
        }
    }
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
#[derive(Clone)]
pub struct Match {
    pub(crate) world: Box<World>,
    info: MatchInfo,
    projection_key: ProjectionKey,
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
        Self::from_parts(
            &cfg,
            world,
            &setup.delays,
            setup.chat,
            ProjectionKey::from_bytes(secrets.projection_key_bytes()),
        )
    }

    /// Construct a match directly from a [`MatchConfig`] without panicking on invalid configuration.
    pub fn from_config(
        cfg: &MatchConfig,
        delays: &[OrderDelay],
        chat: SeatChat,
    ) -> Result<Self, SetupError> {
        let world = World::try_for_match(cfg, cfg.rng()).map_err(SetupError::Config)?;
        let secrets = MatchSecrets::of_key(cfg.master_key);
        Self::from_parts(
            cfg,
            world,
            delays,
            chat,
            ProjectionKey::from_bytes(secrets.projection_key_bytes()),
        )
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
        let world = World::new_ability_draft(cfg, &kits).map_err(SetupError::Config)?;
        let secrets = MatchSecrets::of_key(cfg.master_key);
        Self::from_parts(
            cfg,
            world,
            delays,
            chat,
            ProjectionKey::from_bytes(secrets.projection_key_bytes()),
        )
    }

    fn from_parts(
        cfg: &MatchConfig,
        world: World,
        delays: &[OrderDelay],
        chat_mode: SeatChat,
        projection_key: ProjectionKey,
    ) -> Result<Self, SetupError> {
        let line = DelayLine::new(cfg, delays).map_err(SetupError::Delay)?;
        let mut handles = Handles::new(cfg, &world);
        handles.learn_disguises(&world);
        let info = cfg.info();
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
            projection_key,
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
                Arc::new(SideRecord::empty(Team::Radiant)),
                Arc::new(SideRecord::empty(Team::Dire)),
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

    /// Independent projection key derived on a dedicated RNG stream.
    #[inline]
    pub fn projection_key(&self) -> ProjectionKey {
        self.projection_key
    }

    /// Read-only snapshots of both sides' handle alias projectors (`[Radiant, Dire]`).
    pub fn projector_states(&self) -> [ProjectorState; 2] {
        let snaps = self.handles.side_snapshots();
        [
            ProjectorState {
                team: Side::Radiant,
                next_handle: snaps[0].1,
                known_handles: snaps[0].2,
                disguised_heroes: snaps[0].3,
            },
            ProjectorState {
                team: Side::Dire,
                next_handle: snaps[1].1,
                known_handles: snaps[1].2,
                disguised_heroes: snaps[1].3,
            },
        ]
    }

    /// Look up the team of a seated slot.
    pub fn seat_team(&self, seat: SlotId) -> Option<Team> {
        self.seats
            .iter()
            .find(|&&(slot, _)| slot == seat)
            .map(|&(_, team)| team)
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

    /// Advance the match by one tick, reusing all internal buffers (0 steady-state heap allocations).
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

    /// Lazy, tick-stamped, zero-alloc omniscient spectator/replay record for the current tick.
    pub fn record(&mut self) -> &SpectatorRecord {
        let tick = self.world.tick;
        if self.spectator_tick != Some(tick) {
            self.spectator.tick = Tick::new(tick);
            prepare_recycled_view(&mut self.spectator.view);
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
            if Arc::strong_count(&self.sides[idx]) > 1
                && let Some(spare) = self.spare_sides[idx].take()
                && Arc::strong_count(&spare) == 1
            {
                self.sides[idx] = spare;
            }
            let record = Arc::make_mut(&mut self.sides[idx]);
            record.tick = Tick::new(tick);
            record.team = team.team();
            prepare_recycled_view(&mut record.view);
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
            if need_side {
                side_events_into(
                    &self.events,
                    &mut self.handles,
                    team.team(),
                    tick,
                    &mut self.side_events_scratch,
                    &mut record.events,
                );
                let seats = &self.seats;
                side_orders_into(
                    &self.recorded_slot_orders,
                    |slot| seats.iter().find(|&&(s, _)| s == slot).map(|&(_, t)| t),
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

    /// Return a cloned `Arc<SideRecord>` so future [`Self::side`] calls reuse its buffers.
    pub fn recycle_side(&mut self, record: Arc<SideRecord>) {
        let Some(side) = Side::from_team(record.team) else {
            return;
        };
        let idx = side.index();
        if Arc::ptr_eq(&record, &self.sides[idx]) {
            drop(record);
            return;
        }
        if Arc::strong_count(&record) == 1 && self.spare_sides[idx].is_none() {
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
}
