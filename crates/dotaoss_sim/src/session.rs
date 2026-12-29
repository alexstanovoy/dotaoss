//! Host-agnostic deterministic match machine.
//!
//! [`Match`] wraps the ECS world, order delay line, per-side handle alias tables,
//! chat rate limiter, and recycled projection buffers into one host-independent
//! state machine that can be stepped synchronously on native or `wasm32` targets.

use core::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use dotaoss_core::admission::Verdict;
pub use dotaoss_core::projection::{
    ProjectionKey, ProjectorState, Side, SideRecord, SpectatorRecord,
};
use dotaoss_core::{CaptainsModeDraft, Catalogue};
use dotaoss_proto::{
    AbilityDraftPool, Cheat, DraftedKit, EntityId, EventKind, Fixed, GameSpan, GameTick, Heard,
    HeroId, Line, MAX_SEATS, MapId, MatchInfo, MatchLeave, MatchRules, MatchStats, Order,
    PauseView, Pick, PickPhase, PlayerId, QueueMode, RejectReason, SayRefusal, SlotId, SlotOrder,
    Speaker, Team, Tick, TickMode, Vec2, WorkshopCastabilityView, WorldView,
};

use crate::chat::{SeatChat, SeatRates};
use crate::draft::{
    ActiveDraft, AdTimings, AllPickTimings, CmTimings, DraftAction, DraftComplete, DraftPhase,
    DraftSetupError, DraftSubmitError, MatchAction,
};
use crate::game::delay::ReleasedOrder;
use crate::game::perspective::{
    SideEventsScratch, seat_orders_into, side_events_into, side_orders_into, visible_events_into,
    write_side_view_into,
};
use crate::game::{
    Command, DelayLine, Drift, Drifts, EconomyEvent, Event, Handles, HeroVisionAudit, MatchConfig,
    MatchConfigError, MatchSecrets, OrderDelay, OrderDelayError, ProjectScratch, RefusedOrder,
    SpawnModifier, World, check_order_delays, prepare_recycled_view,
};
use crate::pause::{EARLY_PAUSE_BAN_TICKS, MatchPause};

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
    Draft(DraftPhase),
    Strategy { ticks_left: u32 },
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
    /// Fixed Ability Draft kits paired with their hero picks (spawns tick 0 directly in PreGame).
    FixedAbilityDraft {
        picks: Vec<Pick>,
        kits: Vec<DraftedKit>,
    },
    /// Tick-driven All Pick draft (75 s selection + 30 s late penalty + 30 s strategy).
    AllPick(AllPickTimings),
    /// Tick-driven Captains Mode draft (10 s captain + 14 bans + 10 picks + 130 s reserve + 60 s assign).
    CaptainsMode(CmTimings),
    /// Tick-driven Ability Draft (5-round snake draft, 7 s per turn + 30 s strategy).
    AbilityDraft(AdTimings),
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
    /// Optional unpaused disconnect grace window in simulation ticks before automatic abandon
    /// (e.g. `Some(DISCONNECT_ABANDON_TICKS)` for Dota's 5-minute abandon rule).
    pub disconnect_grace_ticks: Option<u32>,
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
            disconnect_grace_ticks: None,
        }
    }

    /// Build an Ability Draft [`MatchSetup`] from a [`MatchConfig`], drafted kits, and delays.
    pub fn ability_draft(cfg: &MatchConfig, kits: &[DraftedKit], delays: &[OrderDelay]) -> Self {
        let mut setup = Self::from_config(cfg, delays);
        setup.draft = DraftSetup::FixedAbilityDraft {
            picks: cfg.picks.clone(),
            kits: kits.to_vec(),
        };
        setup
    }

    fn to_config_with_picks(&self, secrets: &MatchSecrets, picks: Vec<Pick>) -> MatchConfig {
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
        queue: QueueMode,
    },
    /// Seat-level order (`Glyph`, `Buyback`, `Scan`, `EjectFromStash`).
    Seat(dotaoss_proto::SeatOrder),
    /// Interactive draft action (All Pick, Captains Mode, or Ability Draft).
    Draft(DraftAction),
    /// Match-level control action (pause, unpause, debug pause, permanent leave).
    Match(MatchAction),
    /// Chat or tactical ping line.
    Say(Line),
    /// Cheat command (requires `sandbox.cheats == true`).
    Cheat {
        unit: Option<EntityId>,
        cheat: Cheat,
    },
}

impl MatchCommand {
    /// Convert a [`dotaoss_proto::RecordedOrder`] into the corresponding [`MatchCommand`].
    pub fn from_recorded(order: dotaoss_proto::RecordedOrder) -> Self {
        match order {
            dotaoss_proto::RecordedOrder::Unit { unit, order, queue } => {
                Self::Unit { unit, order, queue }
            }
            dotaoss_proto::RecordedOrder::Seat(order) => Self::Seat(order),
            dotaoss_proto::RecordedOrder::Cheat { unit, cheat } => Self::Cheat {
                unit,
                cheat: *cheat,
            },
        }
    }
}

/// Host-originated connection and lifecycle facts fed into a [`Match`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostFact {
    Disconnected(SlotId),
    Reconnected(SlotId),
    Abandoned(SlotId),
}

/// Why [`Match::new`] refused a setup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SetupError {
    Config(MatchConfigError),
    Delay(OrderDelayError),
    Draft(DraftSetupError),
    AbilityDraft(String),
}

impl fmt::Display for SetupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Config(error) => fmt::Display::fmt(error, f),
            Self::Delay(error) => fmt::Display::fmt(error, f),
            Self::Draft(error) => fmt::Display::fmt(error, f),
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
    Draft(DraftSubmitError),
    Chat(SayRefusal),
}

impl fmt::Display for SubmitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MatchOver => f.write_str("match is already over"),
            Self::NoSuchSeat(slot) => write!(f, "no seat with slot {}", slot.index()),
            Self::Order(reason) => write!(f, "order refused: {reason:?}"),
            Self::Draft(error) => fmt::Display::fmt(error, f),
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
        write!(f, "no seat with slot {}", self.0.index())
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
pub struct Sight<'a>(Option<&'a World>);

impl Sight<'_> {
    /// The simulation tick this sight snapshot corresponds to.
    #[inline]
    pub fn tick(&self) -> Tick {
        Tick::new(self.0.map_or(0, |world| world.tick))
    }

    /// Whether `team` has ground vision of `at`.
    #[inline]
    pub fn lit(&self, team: Team, at: Vec2) -> bool {
        self.0
            .is_some_and(|world| world.sight_reaches_point(team, at))
    }

    /// Whether `team` has true sight over a body of radius `bound` standing at `at`.
    #[inline]
    pub fn true_sight(&self, team: Team, at: Vec2, bound: Fixed) -> bool {
        self.0
            .is_some_and(|world| world.true_sight_at(team, at, bound))
    }

    /// Whether `team` sees the wire entity `id`.
    #[inline]
    pub fn sees_unit(&self, team: Team, id: EntityId) -> bool {
        self.0
            .is_some_and(|world| world.of_wire(id).is_some_and(|e| world.shows_unit(team, e)))
    }
}

#[derive(Clone, Copy, Debug)]
struct SeatState {
    slot: SlotId,
    team: Team,
    dummy: bool,
    seated_at_start: bool,
    disconnected: bool,
    disconnected_ticks: u32,
    abandoned: bool,
}

#[derive(Clone, Debug)]
struct PendingWorld {
    base_cfg: MatchConfig,
    delays: Vec<OrderDelay>,
}

/// Host-agnostic deterministic DotaOSS match state machine.
///
/// Owns interactive Draft (All Pick, Captains Mode, Ability Draft), Strategy, host-tick Pause
/// and disconnect/abandon/forfeit rules, the authoritative simulation [`World`], order
/// [`DelayLine`], per-side alias [`Handles`], chat rate limits, and recycled projection buffers.
pub struct Match {
    kits: &'static crate::game::systems::kit_calls::KitCalls,
    pub(crate) world: Option<Box<World>>,
    host_tick: u32,
    horn_tick: u32,
    draft: Option<Box<ActiveDraft>>,
    pending_setup: Option<Box<PendingWorld>>,
    pause: MatchPause,
    disconnect_grace_ticks: Option<u32>,
    leaves: Vec<MatchLeave>,
    cancelled: bool,
    /// Drifts of the draft; those of the world are its own.
    drifts: Drifts,
    forfeit_winner: Option<(Team, SlotId)>,
    info: MatchInfo,
    projection_key: ProjectionKey,
    pool_owner: u64,
    line: Option<DelayLine>,
    handles: Option<Handles>,
    chat_mode: SeatChat,
    chat_rates: SeatRates,
    seats: Vec<SeatState>,

    // Reusable per-tick step scratch & output buffers (zero steady-state allocations).
    released: Vec<ReleasedOrder>,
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
        let mut cloned = Self::assemble(MatchParts {
            kits: self.kits,
            world: self.world.clone(),
            horn_tick: self.horn_tick,
            draft: self.draft.clone(),
            pending_setup: self.pending_setup.clone(),
            disconnect_grace_ticks: self.disconnect_grace_ticks,
            info: self.info.clone(),
            projection_key: self.projection_key,
            line: self.line.clone(),
            handles: self.handles.clone(),
            chat_mode: self.chat_mode,
            seats: self.seats.clone(),
        });
        cloned.host_tick = self.host_tick;
        cloned.pause = self.pause.clone();
        cloned.leaves = self.leaves.clone();
        cloned.cancelled = self.cancelled;
        cloned.drifts = self.drifts.clone();
        cloned.forfeit_winner = self.forfeit_winner;
        cloned.chat_rates = self.chat_rates.clone();
        cloned.released = self.released.clone();
        cloned.recorded_slot_orders = self.recorded_slot_orders.clone();
        cloned.events = self.events.clone();
        cloned.refused = self.refused.clone();
        cloned.heard = self.heard.clone();
        cloned.pending_heard = self.pending_heard.clone();
        cloned
    }
}

struct MatchParts {
    kits: &'static crate::game::systems::kit_calls::KitCalls,
    world: Option<Box<World>>,
    horn_tick: u32,
    draft: Option<Box<ActiveDraft>>,
    pending_setup: Option<Box<PendingWorld>>,
    disconnect_grace_ticks: Option<u32>,
    info: MatchInfo,
    projection_key: ProjectionKey,
    line: Option<DelayLine>,
    handles: Option<Handles>,
    chat_mode: SeatChat,
    seats: Vec<SeatState>,
}

impl Match {
    fn assemble(parts: MatchParts) -> Self {
        let pool_owner = next_pool_owner();
        let empty_cast = |team| WorkshopCastabilityView {
            tick: Tick::ZERO,
            team,
            units: Vec::new(),
        };
        Self {
            kits: parts.kits,
            world: parts.world,
            host_tick: 0,
            horn_tick: parts.horn_tick,
            draft: parts.draft,
            pending_setup: parts.pending_setup,
            pause: MatchPause::default(),
            disconnect_grace_ticks: parts.disconnect_grace_ticks,
            leaves: Vec::new(),
            cancelled: false,
            drifts: Drifts::default(),
            forfeit_winner: None,
            info: parts.info,
            projection_key: parts.projection_key,
            pool_owner,
            line: parts.line,
            handles: parts.handles,
            chat_mode: parts.chat_mode,
            chat_rates: SeatRates::default(),
            seats: parts.seats,
            released: Vec::new(),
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
        }
    }

    /// Construct a new match at host tick 0 without panicking on invalid configuration.
    pub fn new_with(
        kits: &'static crate::game::systems::kit_calls::KitCalls,
        setup: &MatchSetup,
        secrets: &MatchSecrets,
    ) -> Result<Self, SetupError> {
        Self::new_with_waiting(kits, setup, secrets, false)
    }

    /// Construct a new match whose interactive draft begins in `DraftPhase::Waiting`
    /// until the host invokes [`Self::begin_draft`] (used by network lobbies awaiting seats).
    pub fn new_waiting_with(
        kits: &'static crate::game::systems::kit_calls::KitCalls,
        setup: &MatchSetup,
        secrets: &MatchSecrets,
    ) -> Result<Self, SetupError> {
        Self::new_with_waiting(kits, setup, secrets, true)
    }

    fn new_with_waiting(
        kits: &'static crate::game::systems::kit_calls::KitCalls,
        setup: &MatchSetup,
        secrets: &MatchSecrets,
        waiting: bool,
    ) -> Result<Self, SetupError> {
        match &setup.draft {
            DraftSetup::Fixed(picks) => {
                let cfg = setup.to_config_with_picks(secrets, picks.clone());
                let world =
                    World::try_for_match(kits, &cfg, cfg.rng()).map_err(SetupError::Config)?;
                Self::from_parts(
                    kits,
                    &cfg,
                    world,
                    &setup.delays,
                    setup.chat,
                    setup.disconnect_grace_ticks,
                )
            }
            DraftSetup::FixedAbilityDraft {
                picks,
                kits: drafted,
            } => {
                let cfg = setup.to_config_with_picks(secrets, picks.clone());
                let world =
                    World::new_ability_draft(kits, &cfg, drafted).map_err(SetupError::Config)?;
                Self::from_parts(
                    kits,
                    &cfg,
                    world,
                    &setup.delays,
                    setup.chat,
                    setup.disconnect_grace_ticks,
                )
            }
            DraftSetup::AllPick(timings) => {
                let draft = ActiveDraft::new_all_pick(timings, secrets, waiting)
                    .map_err(SetupError::Draft)?;
                Self::from_draft(kits, setup, secrets, draft)
            }
            DraftSetup::CaptainsMode(timings) => {
                let draft = ActiveDraft::new_captains_mode(timings, secrets, waiting)
                    .map_err(SetupError::Draft)?;
                Self::from_draft(kits, setup, secrets, draft)
            }
            DraftSetup::AbilityDraft(timings) => {
                let draft = ActiveDraft::new_ability_draft(timings, secrets, waiting)
                    .map_err(SetupError::Draft)?;
                Self::from_draft(kits, setup, secrets, draft)
            }
        }
    }

    fn from_draft(
        kits: &'static crate::game::systems::kit_calls::KitCalls,
        setup: &MatchSetup,
        secrets: &MatchSecrets,
        draft: ActiveDraft,
    ) -> Result<Self, SetupError> {
        let placeholder_picks: Vec<Pick> = draft
            .seats()
            .iter()
            .map(|seat| Pick {
                slot: seat.slot,
                team: seat.team,
                hero: HeroId(0),
            })
            .collect();
        let base_cfg = setup.to_config_with_picks(secrets, placeholder_picks);
        base_cfg.validate().map_err(SetupError::Config)?;
        check_order_delays(&setup.delays, draft.seats().len()).map_err(SetupError::Delay)?;
        let info = base_cfg.info();
        let projection_key = base_cfg.projection_key();
        let horn_tick = base_cfg.effective_rules().pregame_ticks.count();
        let seats = draft
            .seats()
            .iter()
            .map(|seat| SeatState {
                slot: seat.slot,
                team: seat.team,
                dummy: seat.dummy,
                seated_at_start: true,
                disconnected: false,
                disconnected_ticks: 0,
                abandoned: false,
            })
            .collect();
        Ok(Self::assemble(MatchParts {
            kits,
            world: None,
            horn_tick,
            draft: Some(Box::new(draft)),
            pending_setup: Some(Box::new(PendingWorld {
                base_cfg,
                delays: setup.delays.clone(),
            })),
            disconnect_grace_ticks: setup.disconnect_grace_ticks,
            info,
            projection_key,
            line: None,
            handles: None,
            chat_mode: setup.chat,
            seats,
        }))
    }

    /// Construct a match directly from a [`MatchConfig`] without panicking on invalid configuration.
    pub fn from_config_with(
        kits: &'static crate::game::systems::kit_calls::KitCalls,
        cfg: &MatchConfig,
        delays: &[OrderDelay],
        chat: SeatChat,
    ) -> Result<Self, SetupError> {
        let world = World::try_for_match(kits, cfg, cfg.rng()).map_err(SetupError::Config)?;
        Self::from_parts(kits, cfg, world, delays, chat, None)
    }

    /// Construct an Ability Draft match from a [`MatchConfig`], resolving drafted kits and
    /// populating `cfg.picks` cleanly without panicking.
    pub fn from_ability_draft_with(
        kits: &'static crate::game::systems::kit_calls::KitCalls,
        cfg: &mut MatchConfig,
        delays: &[OrderDelay],
        chat: SeatChat,
    ) -> Result<Self, SetupError> {
        cfg.validate().map_err(SetupError::Config)?;
        let drafted = crate::game::apply_auto_ability_draft(cfg)
            .map_err(|msg| SetupError::AbilityDraft(msg.to_owned()))?;
        Self::from_ability_draft_kits_with(kits, cfg, &drafted, delays, chat)
    }

    /// Construct an Ability Draft match from an explicit [`MatchConfig`] and drafted kits.
    pub fn from_ability_draft_kits_with(
        kits: &'static crate::game::systems::kit_calls::KitCalls,
        cfg: &MatchConfig,
        drafted: &[DraftedKit],
        delays: &[OrderDelay],
        chat: SeatChat,
    ) -> Result<Self, SetupError> {
        cfg.validate().map_err(SetupError::Config)?;
        let world = World::new_ability_draft(kits, cfg, drafted).map_err(SetupError::Config)?;
        Self::from_parts(kits, cfg, world, delays, chat, None)
    }

    fn from_parts(
        kits: &'static crate::game::systems::kit_calls::KitCalls,
        cfg: &MatchConfig,
        world: World,
        delays: &[OrderDelay],
        chat_mode: SeatChat,
        disconnect_grace_ticks: Option<u32>,
    ) -> Result<Self, SetupError> {
        let line = DelayLine::new(cfg, delays).map_err(SetupError::Delay)?;
        let mut handles = Handles::new(cfg, &world);
        handles.learn_disguises(&world);
        let info = cfg.info();
        let projection_key = handles.key();
        let horn_tick = world.schedule().horn;
        let seats = cfg
            .picks
            .iter()
            .map(|pick| SeatState {
                slot: pick.slot,
                team: pick.team,
                dummy: false,
                seated_at_start: true,
                disconnected: false,
                disconnected_ticks: 0,
                abandoned: false,
            })
            .collect();
        Ok(Self::assemble(MatchParts {
            kits,
            world: Some(Box::new(world)),
            horn_tick,
            draft: None,
            pending_setup: None,
            disconnect_grace_ticks,
            info,
            projection_key,
            line: Some(line),
            handles: Some(handles),
            chat_mode,
            seats,
        }))
    }

    /// Stands the match up as a finished draft has it. One no match can be made of drifted: the match is cancelled.
    #[cfg(any(test, feature = "testing"))]
    pub fn test_drifts_mut(&mut self) -> &mut Drifts {
        &mut self.drifts
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn test_draft_mut(&mut self) -> Option<&mut ActiveDraft> {
        self.draft.as_deref_mut()
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn test_spare_side_is_some(&self, side: Side) -> bool {
        self.spare_sides[side.index()].is_some()
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn test_spawn_from_draft(&mut self, done: DraftComplete) -> bool {
        self.spawn_from_draft(done)
    }

    fn spawn_from_draft(&mut self, done: DraftComplete) -> bool {
        let Some(pending) = self.pending_setup.take() else {
            return false;
        };
        let spawned = self.set_up_from_draft(*pending, done);
        if let Err(drift) = spawned {
            self.cancelled = true;
            self.drifts.note(drift, self.host_tick);
        }
        spawned.is_ok()
    }

    fn set_up_from_draft(
        &mut self,
        pending: PendingWorld,
        done: DraftComplete,
    ) -> Result<(), Drift> {
        if done.picks.len() != self.seats.len() {
            return Err(Drift::new("a finished draft left a seat without its picks"));
        }
        let mut cfg = pending.base_cfg;
        cfg.picks = done.picks;
        for (slot, lost) in done.gold_lost {
            if let Some(entry) = cfg.starting_gold_lost.iter_mut().find(|(s, _)| *s == slot) {
                entry.1 = entry.1.saturating_add(lost);
            } else {
                cfg.starting_gold_lost.push((slot, lost));
            }
        }
        let world = match done.kits {
            Some(drafted) => World::new_ability_draft(self.kits, &cfg, &drafted),
            None => World::try_for_match(self.kits, &cfg, cfg.rng()),
        };
        let mut world = world.map_err(|error| {
            tracing::error!(%error, "a finished draft makes no match");
            Drift::new("the picks of a finished draft make no match")
        })?;
        for seat in &self.seats {
            if seat.abandoned {
                world.abandon_seat(seat.slot);
            }
        }
        let line = DelayLine::new(&cfg, &pending.delays).map_err(|error| {
            tracing::error!(%error, "a finished draft makes no match");
            Drift::new("the order delays of a finished draft fit no seats")
        })?;
        let mut handles = Handles::new(&cfg, &world);
        handles.learn_disguises(&world);
        self.horn_tick = world.schedule().horn;
        self.info.picks = cfg.picks;
        self.world = Some(Box::new(world));
        self.line = Some(line);
        self.handles = Some(handles);
        self.draft = None;
        self.spectator_tick = None;
        self.side_ticks = [None, None];
        self.castability_ticks = [None, None];
        Ok(())
    }

    /// Static match description published to participants in `MatchStart`.
    #[inline]
    pub fn info(&self) -> &MatchInfo {
        &self.info
    }

    /// Current host tick (always advances on every [`Self::step`], including Draft, Strategy, and Pause).
    #[inline]
    pub fn tick(&self) -> Tick {
        Tick::new(self.host_tick)
    }

    /// Current simulation tick (`None` during Draft / Strategy; frozen during Pause).
    #[inline]
    pub fn sim_tick(&self) -> Option<Tick> {
        self.world.as_ref().map(|world| Tick::new(world.tick))
    }

    /// Current shifted simulation clock (raw ticks since tick 0 plus clock shift; `0` before spawn).
    #[inline]
    pub fn clock(&self) -> u32 {
        self.world.as_ref().map_or(0, |world| world.clock())
    }

    /// Game-clock tick at which the match horn sounds.
    #[inline]
    pub fn horn_tick(&self) -> u32 {
        self.world
            .as_ref()
            .map_or(self.horn_tick, |world| world.schedule().horn)
    }

    /// Current draft phase, when the match is in an interactive draft.
    pub fn draft_phase(&self) -> Option<DraftPhase> {
        self.draft.as_ref().and_then(|draft| draft.draft_phase())
    }

    /// Whether the match is waiting for seats to connect before the draft clock begins.
    #[inline]
    pub fn draft_waiting(&self) -> bool {
        self.draft.as_deref().is_some_and(ActiveDraft::is_waiting)
    }

    /// Whether the draft/strategy finished and the world is ready to spawn at tick 0.
    #[inline]
    pub fn draft_pending_start(&self) -> bool {
        self.draft
            .as_deref()
            .is_some_and(ActiveDraft::is_pending_start)
    }

    /// Whether every seat in the active draft is a bot or dummy (skips Strategy phase).
    #[inline]
    pub fn draft_only_bots(&self) -> bool {
        self.draft.as_deref().is_some_and(ActiveDraft::is_only_bots)
    }

    /// Host ticks remaining until the next draft/strategy phase boundary, if any.
    pub fn draft_next_boundary_ticks(&self) -> Option<u32> {
        self.draft
            .as_deref()
            .and_then(ActiveDraft::ticks_until_next_boundary)
    }

    /// Current `(hero, ready)` state of `slot` during draft/strategy or after spawn.
    pub fn draft_seat_state(&self, slot: SlotId) -> Option<(Option<HeroId>, bool)> {
        if let Some(world) = self.world.as_deref() {
            return world.seat(slot).map(|s| (Some(s.hero), true));
        }
        self.draft
            .as_deref()
            .and_then(|draft| draft.seat_state(slot))
    }

    /// Transitions a waiting draft lobby into active drafting.
    pub fn begin_draft(&mut self) -> bool {
        self.draft
            .as_deref_mut()
            .is_some_and(ActiveDraft::begin_draft)
    }

    /// Forces `slot` onto `hero` (locked and ready) during an All Pick lobby.
    pub fn force_seat_hero(&mut self, slot: SlotId, hero: HeroId) {
        if let Some(draft) = self.draft.as_deref_mut() {
            draft.force_seat_hero(slot, hero);
        }
    }

    /// Releases a lobby seat whose holder disconnected (clears readiness and bot role; keeps hero).
    pub fn release_draft_seat(&mut self, slot: SlotId) {
        if let Some(draft) = self.draft.as_deref_mut() {
            draft.release_seat(slot);
        }
    }

    /// Updates whether `slot` is held by a bot during the lobby/draft phase.
    pub fn set_draft_seat_bot(&mut self, slot: SlotId, bot: bool) {
        if let Some(draft) = self.draft.as_deref_mut() {
            draft.set_seat_bot(slot, bot);
        }
    }

    /// Truncates a waiting All Pick lobby to the first `keep_len` seats (`seated_start`).
    pub fn close_draft_to_seated(&mut self, keep_len: usize) -> bool {
        let Some(draft) = self.draft.as_deref_mut() else {
            return false;
        };
        if !draft.truncate_seats(keep_len) {
            return false;
        }
        self.seats.truncate(keep_len);
        self.info.picks.truncate(keep_len);
        if let Some(pending) = self.pending_setup.as_deref_mut() {
            pending.base_cfg.picks.truncate(keep_len);
            pending.delays.truncate(keep_len);
        }
        true
    }

    /// Spawns tick 0 immediately if the draft/strategy has reached `PendingStart`. `false` when it has not, and when no
    /// match can be made of the draft, which cancels it ([`Self::is_cancelled`]).
    pub fn spawn_if_pending(&mut self) -> bool {
        let done = self
            .draft
            .as_deref_mut()
            .and_then(ActiveDraft::take_pending_start);
        done.is_some_and(|done| self.spawn_from_draft(done))
    }

    /// How often this match found an order, once checked, to be other than its check had said, and gave up what it was
    /// about to do. Each is a bug of the simulation and in the log as an error; a sound match counts none.
    pub fn drifts(&self) -> u64 {
        self.world
            .as_deref()
            .map_or(0, |world| world.drifts.count())
            + self.drifts.count()
    }

    /// [`Self::drifts`] by the kind of order that drifted, for a counter named [`DRIFT_COUNTER`](crate::DRIFT_COUNTER) with
    /// the label `order`: 27 values at most, `none` among them for what no order had a part in.
    pub fn drifts_by_order(&self) -> std::collections::BTreeMap<&'static str, u64> {
        let mut total = self.drifts.by_order().clone();
        if let Some(world) = self.world.as_deref() {
            for (order, count) in world.drifts.by_order() {
                let sum = total.entry(order).or_default();
                *sum = sum.saturating_add(*count);
            }
        }
        total
    }

    /// Whether the match was cancelled (e.g. a seat left during draft/strategy, or its draft made no match).
    #[inline]
    pub fn is_cancelled(&self) -> bool {
        self.cancelled
    }

    /// Wire [`PickPhase`] projection for `ServerMsg::LobbyState`.
    pub fn draft_pick_phase(&self) -> PickPhase {
        self.draft.as_deref().map_or(
            PickPhase::Tactical {
                left: GameSpan::ZERO,
            },
            ActiveDraft::draft_pick_phase,
        )
    }

    /// Structural hash of active draft state excluding running countdowns (for detecting
    /// state-changing submissions and phase/turn transitions without broadcasting every tick).
    pub fn draft_hash(&self) -> u64 {
        self.draft.as_deref().map_or(0, ActiveDraft::broadcast_hash)
    }

    /// Active or completed Captains Mode draft reference, when running Captains Mode.
    pub fn cm_draft(&self) -> Option<&CaptainsModeDraft> {
        self.draft.as_deref().and_then(ActiveDraft::cm_draft)
    }

    /// Clears a forced hero assignment on `slot` (rollback if lobby seating fails).
    pub fn clear_forced_seat(&mut self, slot: SlotId) {
        if let Some(draft) = self.draft.as_deref_mut() {
            draft.clear_forced_seat(slot);
        }
    }

    /// Advances an active draft or strategy countdown by one 30 Hz host tick without spawning
    /// tick 0 yet. Returns `true` once the match is ready for [`Self::spawn_if_pending`].
    pub fn step_draft_tick(&mut self) -> bool {
        if self.world.is_some() {
            return true;
        }
        let Some(draft) = self.draft.as_deref_mut() else {
            return false;
        };
        if !draft.is_waiting() {
            self.host_tick = self.host_tick.saturating_add(1);
            draft.step_to_pending();
        }
        draft.is_pending_start()
    }

    /// Forces the draft / strategy phase into `PendingStart` without spawning tick 0 yet.
    pub fn force_complete_to_pending(&mut self) -> bool {
        let Some(draft) = self.draft.as_deref_mut() else {
            return false;
        };
        draft.force_complete_to_pending();
        true
    }

    /// Active Ability Draft pool during an interactive Ability Draft, if any.
    pub fn ability_draft_pool(&self) -> Option<&AbilityDraftPool> {
        self.draft
            .as_ref()
            .and_then(|draft| draft.ability_draft_pool())
    }

    /// Permanent leaves recorded so far, in order of departure.
    #[inline]
    pub fn leaves(&self) -> &[MatchLeave] {
        &self.leaves
    }

    /// First leaver slot of the forfeiting team, if the match ended by team forfeit.
    #[inline]
    pub fn forfeit_leaver(&self) -> Option<SlotId> {
        self.forfeit_winner.map(|(_, slot)| slot)
    }

    fn team_all_abandoned(&self, team: Team) -> bool {
        let mut held = self
            .seats
            .iter()
            .filter(|seat| seat.seated_at_start && seat.team == team)
            .peekable();
        held.peek().is_some() && held.all(|seat| seat.abandoned)
    }

    /// Pending team forfeit `(winner, first_leaver_slot)` if every seated-at-start slot on
    /// exactly one side has abandoned, even before the closing simulation tick finishes.
    pub fn pending_forfeit(&self) -> Option<(Team, SlotId)> {
        self.world.as_ref()?;
        let (loser, winner) = match (
            self.team_all_abandoned(Team::Radiant),
            self.team_all_abandoned(Team::Dire),
        ) {
            (true, false) => (Team::Radiant, Team::Dire),
            (false, true) => (Team::Dire, Team::Radiant),
            _ => return None,
        };
        let leaver = self.leaves.iter().find(|left| {
            self.seats
                .iter()
                .any(|s| s.slot == left.slot && s.team == loser)
        })?;
        Some((winner, leaver.slot))
    }

    /// Configure per-seat host metadata (`seated_at_start`, `dummy`) for disconnect and forfeit rules.
    pub fn set_seat_flags(&mut self, slot: SlotId, seated_at_start: bool, dummy: bool) {
        if let Some(seat) = self.seats.iter_mut().find(|s| s.slot == slot) {
            seat.seated_at_start = seated_at_start;
            seat.dummy = dummy;
        }
    }

    /// Immediately pauses the match on behalf of `seat`, bypassing the early-pause ban.
    pub fn debug_pause(&mut self, seat: SlotId) -> Result<(), SubmitError> {
        if self.is_over() {
            return Err(SubmitError::MatchOver);
        }
        let Some(team) = self.seat_team(seat) else {
            return Err(SubmitError::NoSuchSeat(seat));
        };
        let abandoned = self
            .seats
            .iter()
            .find(|s| s.slot == seat)
            .is_some_and(|s| s.abandoned);
        self.start_debug_pause(seat, team, abandoned)
    }

    /// Immediately clears an active debug pause without waiting out the resume countdown.
    pub fn resume_debug_pause(&mut self) {
        if self.pause.clear_immediate() {
            if let Some(world) = self.world.as_deref_mut() {
                world.pause = None;
            }
            self.spectator_tick = None;
            self.side_ticks = [None, None];
        }
    }

    /// Clears the unpause lock on an active debug pause (`LocalMatch` debug-pause parity).
    pub(crate) fn clear_pause_lock(&mut self) {
        self.pause.clear_unpause_lock(u64::from(self.host_tick));
        self.sync_pause_view();
    }

    /// Remaining host ticks until an active resume countdown completes, if resuming.
    pub fn pause_ticks_until_resume(&self) -> Option<u32> {
        self.pause.ticks_until_resume(u64::from(self.host_tick))
    }

    /// Current team and hero of a seat, if seated and picked.
    pub fn seat_info(&self, seat: SlotId) -> Option<(Team, HeroId)> {
        if let Some(world) = self.world.as_deref() {
            return world.seat(seat).map(|s| (s.team, s.hero));
        }
        self.draft.as_ref().and_then(|draft| draft.seat_hero(seat))
    }

    /// Orders released on the most recent [`Self::step`]. Ability-slot orders
    /// use HUD/view slot numbering matching the projected bar on tick `T - 1`.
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

    /// Current signed game tick relative to the horn (`None` during Draft / Strategy).
    #[inline]
    pub fn game_tick(&self) -> Option<GameTick> {
        let world = self.world.as_deref()?;
        let horn = i64::from(world.schedule().horn);
        let now = i64::from(world.clock());
        Some(GameTick::from_since_horn(
            (now - horn).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
        ))
    }

    /// High-level lifecycle phase of the match.
    pub fn phase(&self) -> Phase {
        if let Some(outcome) = self.outcome() {
            return Phase::Over(outcome);
        }
        if let Some(draft) = self.draft.as_deref() {
            return match draft.draft_phase() {
                Some(phase) => Phase::Draft(phase),
                None => Phase::Strategy {
                    ticks_left: draft.strategy_ticks_left(),
                },
            };
        }
        let Some(world) = self.world.as_deref() else {
            return Phase::PreGame;
        };
        if let Some(pause) = world.pause {
            return Phase::Paused {
                by: pause.paused_by,
            };
        }
        if world.clock() < world.schedule().horn {
            Phase::PreGame
        } else {
            Phase::Playing
        }
    }

    /// Deterministic 64-bit hash of the authoritative simulation or draft state.
    pub fn hash(&self) -> WorldHash {
        if let Some(world) = self.world.as_deref() {
            return WorldHash(world.hash());
        }
        if let Some(draft) = self.draft.as_deref() {
            return WorldHash(draft.hash());
        }
        WorldHash(0)
    }

    /// Authoritative match statistics snapshot (including recorded leaves).
    pub fn stats(&self) -> MatchStats {
        let mut stats = self.world.as_deref().map_or_else(
            || MatchStats {
                duration: dotaoss_proto::Ticks::ZERO,
                slots: Vec::new(),
                leaves: Vec::new(),
            },
            World::match_stats,
        );
        if !self.leaves.is_empty() {
            stats.leaves = self.leaves.clone();
        }
        stats
    }

    /// Winning side, if the match has ended with a winner.
    #[inline]
    pub fn victor(&self) -> Option<Team> {
        self.world
            .as_deref()
            .and_then(World::victor)
            .or_else(|| self.forfeit_winner.map(|(team, _)| team))
    }

    #[inline]
    fn is_over(&self) -> bool {
        self.cancelled
            || self.forfeit_winner.is_some()
            || self.world.as_deref().is_some_and(|w| w.victor().is_some())
    }

    /// Terminal match outcome once decided (zero allocations while undecided).
    pub fn outcome(&self) -> Option<Outcome> {
        if self.cancelled {
            return Some(Outcome {
                winner: None,
                tick: self.tick(),
                stats: self.stats(),
            });
        }
        let winner = self.victor()?;
        Some(Outcome {
            winner: Some(winner),
            tick: self.tick(),
            stats: self.stats(),
        })
    }

    /// Independent 256-bit key seeding this match's per-side handle projectors.
    #[inline]
    pub const fn projection_key(&self) -> ProjectionKey {
        self.projection_key
    }

    /// Read-only snapshots of both sides' handle alias projectors (`[Radiant, Dire]`).
    pub fn projector_states(&self) -> [ProjectorState; 2] {
        let Some(handles) = self.handles.as_ref() else {
            return [
                ProjectorState::from_side_handles(
                    Side::Radiant,
                    &dotaoss_core::projection::SideHandles::new(
                        Team::Radiant,
                        self.projection_key,
                        0,
                    ),
                ),
                ProjectorState::from_side_handles(
                    Side::Dire,
                    &dotaoss_core::projection::SideHandles::new(Team::Dire, self.projection_key, 0),
                ),
            ];
        };
        [
            ProjectorState::from_side_handles(Side::Radiant, handles.side_handles(Side::Radiant)),
            ProjectorState::from_side_handles(Side::Dire, handles.side_handles(Side::Dire)),
        ]
    }

    /// Look up the team of a seated slot.
    pub fn seat_team(&self, seat: SlotId) -> Option<Team> {
        if let Some(world) = self.world.as_deref()
            && let Some(held) = world.seat(seat)
        {
            return Some(held.team);
        }
        self.seats.iter().find(|s| s.slot == seat).map(|s| s.team)
    }

    /// Whether `seat` is an occupied seat in this match.
    pub fn has_seat(&self, seat: SlotId) -> bool {
        self.seat_team(seat).is_some()
    }

    /// Current pause view reflected in snapshots, if paused.
    #[inline]
    pub fn pause(&self) -> Option<PauseView> {
        self.world.as_deref().and_then(|world| world.pause)
    }

    fn team_disconnected(&self, team: Team) -> bool {
        self.seats
            .iter()
            .any(|seat| seat.team == team && !seat.dummy && seat.disconnected && !seat.abandoned)
    }

    fn teams_disconnected(&self) -> [bool; 2] {
        [
            self.team_disconnected(Team::Radiant),
            self.team_disconnected(Team::Dire),
        ]
    }

    fn sync_pause_view(&mut self) {
        let team_dc = self.teams_disconnected();
        let next = self.pause.view(team_dc, u64::from(self.host_tick));
        if let Some(world) = self.world.as_deref_mut()
            && world.pause != next
        {
            world.pause = next;
            self.spectator_tick = None;
            self.side_ticks = [None, None];
        }
    }

    fn abandon_seat(&mut self, slot: SlotId) {
        let Some(idx) = self.seats.iter().position(|s| s.slot == slot) else {
            return;
        };
        if self.seats[idx].abandoned {
            return;
        }
        let team = self.seats[idx].team;
        self.seats[idx].abandoned = true;
        self.seats[idx].disconnected = false;
        let leave_tick = self.sim_tick().unwrap_or(Tick::ZERO);
        self.leaves.push(MatchLeave {
            slot,
            tick: leave_tick,
        });
        if self.world.is_none() {
            self.cancelled = true;
            self.draft = None;
            self.pending_setup = None;
            return;
        }
        if let Some(line) = self.line.as_mut() {
            line.cancel_slot(slot);
        }
        if let Some(world) = self.world.as_deref_mut() {
            world.abandon_seat(slot);
        }
        self.pause
            .sync_team_disconnect(team, self.team_disconnected(team));
        self.sync_pause_view();
    }

    fn update_forfeit(&mut self) {
        if let Some(winner) = self.pending_forfeit() {
            self.forfeit_winner = Some(winner);
        } else if self.world.is_some()
            && self.team_all_abandoned(Team::Radiant)
            && self.team_all_abandoned(Team::Dire)
        {
            self.cancelled = true;
        }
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
        if self.is_over() {
            return Err(SubmitError::MatchOver);
        }
        let Some(team) = self.seat_team(seat) else {
            return Err(SubmitError::NoSuchSeat(seat));
        };
        let abandoned = self
            .seats
            .iter()
            .find(|s| s.slot == seat)
            .is_some_and(|s| s.abandoned);
        match cmd {
            MatchCommand::Draft(action) => {
                if abandoned {
                    return Err(SubmitError::Draft(DraftSubmitError::NotApplicable));
                }
                let Some(draft) = self.draft.as_deref_mut() else {
                    return Err(SubmitError::Draft(DraftSubmitError::NotInDraft));
                };
                draft.submit(seat, action).map_err(SubmitError::Draft)
            }
            MatchCommand::Match(action) => self.submit_match_action(seat, team, abandoned, action),
            MatchCommand::Unit { unit, order, queue } => self.submit_world_order(
                abandoned,
                team,
                |handles, side| {
                    let heard = handles.heard(side, unit, order);
                    Command::unit(seat, heard.unit(), heard.order(), queue, seq)
                },
                seen,
                connection,
            ),
            MatchCommand::Seat(order) => self.submit_world_order(
                abandoned,
                team,
                |_, _| Command::seat(seat, order, seq),
                seen,
                connection,
            ),
            MatchCommand::Cheat { unit, cheat } => self.submit_world_order(
                abandoned,
                team,
                |handles, side| {
                    let heard = handles.heard_cheat(side, unit, cheat);
                    Command::cheat(seat, heard.unit(), heard.cheat(), seq)
                },
                seen,
                connection,
            ),
            MatchCommand::Say(line) => self.submit_say(seat, team, abandoned, &line),
        }
    }

    fn submit_world_order(
        &mut self,
        abandoned: bool,
        team: Team,
        build: impl FnOnce(&Handles, Side) -> Command,
        seen: Option<Tick>,
        connection: Option<PlayerId>,
    ) -> Result<(), SubmitError> {
        let (Some(world), Some(line), Some(handles)) = (
            self.world.as_deref(),
            self.line.as_mut(),
            self.handles.as_ref(),
        ) else {
            return Err(SubmitError::Order(RejectReason::NotReady));
        };
        if abandoned || self.pause.is_active() || world.pause.is_some() {
            return Err(SubmitError::Order(RejectReason::NotReady));
        }
        // Only a hero a cheat gave a third team has a seat of no side, and no player sits there.
        let side = Side::from_team(team).ok_or(SubmitError::Order(RejectReason::NotYourUnit))?;
        let command = build(handles, side);
        line.give_from(world, command, seen.map(Tick::index), connection)
            .map_err(SubmitError::Order)
    }

    /// Checks an explicit client-supplied `ability_layout_epoch` against the addressed unit's
    /// current ability bar epoch, rejecting stale presses on shifted contextual bars with
    /// [`RejectReason::EmptySlot`].
    ///
    /// Ownership is always checked before consulting the target unit's layout epoch so foreign
    /// units (including fogged enemies) return the exact same [`RejectReason::NotYourUnit`]
    /// regardless of the `layout` guess.
    pub fn check_ability_layout(
        &self,
        seat: SlotId,
        unit: Option<EntityId>,
        order: &Order,
        layout: Option<u32>,
    ) -> Result<(), RejectReason> {
        let Some(expected) = layout else {
            return Ok(());
        };
        if !matches!(
            order,
            Order::Cast { .. }
                | Order::Learn { .. }
                | Order::ToggleAuto { .. }
                | Order::ConsumeEdda { .. }
        ) {
            return Ok(());
        }
        let (Some(world), Some(handles)) = (self.world.as_deref(), self.handles.as_ref()) else {
            return Err(RejectReason::NotReady);
        };
        let abandoned = self
            .seats
            .iter()
            .find(|s| s.slot == seat)
            .is_some_and(|s| s.abandoned);
        if abandoned || self.pause.is_active() || world.pause.is_some() {
            return Err(RejectReason::NotReady);
        }
        let Some(team) = self.seat_team(seat) else {
            return Err(RejectReason::NotYourUnit);
        };
        let Some(side) = Side::from_team(team) else {
            return Err(RejectReason::NotYourUnit);
        };
        let heard = handles.heard(side, unit, *order);
        let entity = match heard.unit() {
            Some(id) => {
                if let Some(entity) = world.driven_by(seat, Some(id)) {
                    entity
                } else if world.for_dead_hero(seat, Some(id)) {
                    return Ok(());
                } else {
                    return Err(RejectReason::NotYourUnit);
                }
            }
            None => {
                let Some(entity) = world.seat(seat).and_then(|s| s.unit) else {
                    return Ok(());
                };
                entity
            }
        };
        let current = world
            .abilities
            .get(entity)
            .map_or(0, crate::game::AbilityBook::layout_epoch);
        if current == expected {
            Ok(())
        } else {
            Err(RejectReason::EmptySlot)
        }
    }

    fn submit_say(
        &mut self,
        seat: SlotId,
        team: Team,
        abandoned: bool,
        line: &Line,
    ) -> Result<(), SubmitError> {
        if abandoned {
            return Err(SubmitError::Chat(SayRefusal::NotAllowed));
        }
        let (Some(world), Some(handles)) = (self.world.as_deref(), self.handles.as_ref()) else {
            return Err(SubmitError::Order(RejectReason::NotReady));
        };
        let (canonical, _replay) = self
            .chat_rates
            .tactical(self.chat_mode, seat, team, world, handles, line)
            .map_err(SubmitError::Chat)?;
        self.pending_heard.push(Heard {
            tick: Some(Tick::new(world.tick)),
            from: Speaker::Seat(seat),
            line: canonical,
        });
        Ok(())
    }

    fn submit_match_action(
        &mut self,
        seat: SlotId,
        team: Team,
        abandoned: bool,
        action: MatchAction,
    ) -> Result<(), SubmitError> {
        match action {
            MatchAction::Leave => {
                self.abandon_seat(seat);
                Ok(())
            }
            MatchAction::Pause => self.start_pause(seat, team, abandoned),
            MatchAction::Unpause => self.request_unpause(team, abandoned),
            MatchAction::DebugPause => self.start_debug_pause(seat, team, abandoned),
        }
    }

    fn start_pause(
        &mut self,
        seat: SlotId,
        team: Team,
        abandoned: bool,
    ) -> Result<(), SubmitError> {
        if abandoned {
            return Err(SubmitError::Order(RejectReason::NotReady));
        }
        let Some(world) = self.world.as_deref() else {
            return Err(SubmitError::Order(RejectReason::NotReady));
        };
        let any_dc = self.team_disconnected(Team::Radiant) || self.team_disconnected(Team::Dire);
        let early_banned =
            !any_dc && world.clock() < world.schedule().horn.saturating_add(EARLY_PAUSE_BAN_TICKS);
        let sim_tick = world.tick;
        let host_tick = u64::from(self.host_tick);
        if !self
            .pause
            .start(seat, team, sim_tick, early_banned, host_tick)
        {
            return Err(SubmitError::Order(RejectReason::NotReady));
        }
        if self.team_disconnected(team) {
            self.pause.observe_disconnect(host_tick);
        }
        self.sync_pause_view();
        Ok(())
    }

    fn request_unpause(&mut self, team: Team, abandoned: bool) -> Result<(), SubmitError> {
        if abandoned || self.world.is_none() {
            return Err(SubmitError::Order(RejectReason::NotReady));
        }
        let Some(active_team) = self.pause.active_team() else {
            return Err(SubmitError::Order(RejectReason::NotReady));
        };
        let host_tick = u64::from(self.host_tick);
        let disconnected = self.team_disconnected(active_team);
        if !self.pause.request_resume(team, disconnected, host_tick) {
            return Err(SubmitError::Order(RejectReason::NotReady));
        }
        self.sync_pause_view();
        Ok(())
    }

    fn start_debug_pause(
        &mut self,
        seat: SlotId,
        team: Team,
        abandoned: bool,
    ) -> Result<(), SubmitError> {
        if abandoned || self.world.is_none() {
            return Err(SubmitError::Order(RejectReason::NotReady));
        }
        let host_tick = u64::from(self.host_tick);
        if !self.pause.start_debug(seat, team, host_tick) {
            return Err(SubmitError::Order(RejectReason::NotReady));
        }
        if self.team_disconnected(team) {
            self.pause.observe_disconnect(host_tick);
        }
        self.sync_pause_view();
        Ok(())
    }

    /// Admit a tactical ping line using the match's chat budget, returning `(team_line, replay_line)`.
    pub fn admit_tactical(
        &mut self,
        mode: SeatChat,
        seat: SlotId,
        team: Team,
        line: &Line,
    ) -> Result<(Line, Line), SayRefusal> {
        let (Some(world), Some(handles)) = (self.world.as_deref(), self.handles.as_ref()) else {
            return Err(SayRefusal::NotAllowed);
        };
        self.chat_rates
            .tactical(mode, seat, team, world, handles, line)
    }

    /// Admit a text chat line against the seat's text budget.
    pub fn admit_text(&mut self, seat: SlotId) -> Result<(), SayRefusal> {
        let tick = self.world.as_deref().map_or(0, |world| world.tick);
        self.chat_rates.take_text(seat, tick)
    }

    /// Apply a host-level connection or lifecycle fact.
    pub fn host(&mut self, fact: HostFact) {
        match fact {
            HostFact::Disconnected(slot) => {
                if let Some(seat) = self.seats.iter_mut().find(|s| s.slot == slot)
                    && !seat.abandoned
                {
                    let team = seat.team;
                    seat.disconnected = true;
                    if self.pause.active_team() == Some(team) && self.team_disconnected(team) {
                        self.pause.observe_disconnect(u64::from(self.host_tick));
                    }
                    self.sync_pause_view();
                }
            }
            HostFact::Reconnected(slot) => {
                if let Some(seat) = self.seats.iter_mut().find(|s| s.slot == slot) {
                    let team = seat.team;
                    seat.disconnected = false;
                    self.pause
                        .sync_team_disconnect(team, self.team_disconnected(team));
                    self.sync_pause_view();
                }
            }
            HostFact::Abandoned(slot) => {
                self.abandon_seat(slot);
            }
        }
    }

    /// Advance the match by one host tick, reusing internal step and projection buffers
    /// (zero steady-state heap allocations in Draft, Strategy, Paused, and non-projectile Playing ticks).
    pub fn step(&mut self) -> StepReport<'_> {
        self.refused.clear();
        self.heard.clear();
        if !self.pending_heard.is_empty() {
            self.heard.append(&mut self.pending_heard);
        }
        if !self.is_over() {
            self.host_tick = self.host_tick.saturating_add(1);
            if self.draft.is_some() {
                self.step_draft();
            } else if self.pause.is_active() {
                self.step_paused();
            } else {
                self.step_world();
            }
        }
        let outcome = self.outcome();
        StepReport {
            tick: self.tick(),
            game: self.game_tick(),
            rejected: &self.refused,
            heard: &self.heard,
            outcome,
        }
    }

    fn step_draft(&mut self) {
        self.recorded_slot_orders.clear();
        self.events.clear();
        let finished = self.draft.as_deref_mut().and_then(ActiveDraft::step);
        if let Some(done) = finished {
            self.spawn_from_draft(done);
        }
    }

    fn step_paused(&mut self) {
        self.recorded_slot_orders.clear();
        self.events.clear();
        let team_dc = self.teams_disconnected();
        let next_view = self.pause.advance(team_dc, u64::from(self.host_tick));
        if let Some(world) = self.world.as_deref_mut()
            && world.pause != next_view
        {
            world.pause = next_view;
            self.spectator_tick = None;
            self.side_ticks = [None, None];
        }
        if !self.leaves.is_empty() {
            self.update_forfeit();
        }
    }

    fn step_world(&mut self) {
        let (Some(world), Some(line), Some(handles)) = (
            self.world.as_deref_mut(),
            self.line.as_mut(),
            self.handles.as_mut(),
        ) else {
            return;
        };
        line.advance_into(
            world,
            &mut self.refused,
            &mut self.released,
            &mut self.recorded_slot_orders,
            &mut self.events,
        );
        handles.learn_disguises(world);
        self.spectator_tick = None;
        self.side_ticks = [None, None];
        self.castability_ticks = [None, None];

        self.advance_disconnect_grace();
        if !self.leaves.is_empty() {
            self.update_forfeit();
        }
    }

    fn advance_disconnect_grace(&mut self) {
        let Some(grace) = self.disconnect_grace_ticks else {
            return;
        };
        let mut timed_out = [SlotId::of::<0>(); MAX_SEATS];
        let mut count = 0usize;
        for seat in &mut self.seats {
            if seat.disconnected && !seat.abandoned && !seat.dummy {
                seat.disconnected_ticks = seat.disconnected_ticks.saturating_add(1);
                if seat.disconnected_ticks >= grace && count < MAX_SEATS {
                    timed_out[count] = seat.slot;
                    count += 1;
                }
            }
        }
        for &slot in &timed_out[..count] {
            self.abandon_seat(slot);
        }
    }

    /// Side-effect-free admission probe against the exact current world state.
    pub fn check(&self, seat: SlotId, cmd: &MatchCommand) -> Result<Verdict, NoSuchSeat> {
        let Some(team) = self.seat_team(seat) else {
            return Err(NoSuchSeat(seat));
        };
        if matches!(
            cmd,
            MatchCommand::Draft(_) | MatchCommand::Match(_) | MatchCommand::Say(_)
        ) {
            return Ok(Verdict::Legal);
        }
        let (Some(world), Some(handles)) = (self.world.as_deref(), self.handles.as_ref()) else {
            return Ok(Verdict::Illegal(RejectReason::NotReady));
        };
        if self.pause.is_active() || world.pause.is_some() {
            return Ok(Verdict::Illegal(RejectReason::NotReady));
        }
        let Some(side) = Side::from_team(team) else {
            return Ok(Verdict::Illegal(RejectReason::NotYourUnit));
        };
        let (unit, order, queue) = match cmd {
            MatchCommand::Unit { unit, order, queue } => {
                let heard = handles.heard(side, *unit, *order);
                let order = crate::game::WorldOrder::from_hud(heard.order());
                (heard.unit(), order, *queue)
            }
            MatchCommand::Seat(order) => {
                (None, crate::game::WorldOrder::Seat(*order), QueueMode::Now)
            }
            MatchCommand::Cheat { unit, cheat } => {
                let heard = handles.heard_cheat(side, *unit, *cheat);
                let cheat = crate::game::WorldOrder::Cheat(Box::new(heard.cheat()));
                (heard.unit(), cheat, QueueMode::Now)
            }
            MatchCommand::Draft(_) | MatchCommand::Match(_) | MatchCommand::Say(_) => {
                return Ok(Verdict::Legal);
            }
        };
        let resolved = match world.resolve_order_slots(seat, unit, order.on_map()) {
            Ok(order) => order,
            Err(reason) => return Ok(Verdict::Illegal(reason)),
        };
        let command = Command {
            slot: seat,
            unit,
            order: resolved,
            queue,
            seq: 0,
        };
        match world.check_incoming_order(&command, false) {
            Ok(()) => Ok(Verdict::Legal),
            Err(reason) => Ok(Verdict::Illegal(reason)),
        }
    }

    /// Lazy, tick-stamped, buffer-reusing omniscient spectator/replay record for the current tick.
    pub fn record(&mut self) -> &SpectatorRecord {
        let (Some(world), Some(line)) = (self.world.as_deref(), self.line.as_ref()) else {
            return &self.spectator;
        };
        let tick = world.tick;
        if self.spectator_tick != Some(tick) {
            self.spectator.tick = Tick::new(tick);
            if !prepare_recycled_view(&mut self.spectator.view) {
                self.spectator.view = WorldView::default();
            }
            world.project_into(None, &mut self.spectator.view, &mut self.projection, None);
            sync_player_connected(&self.seats, &mut self.spectator.view.players);
            self.spectator
                .view
                .order_delays
                .extend(line.delay_views(None));
            world.side_facts_into(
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
        let (Some(world), Some(line), Some(handles)) = (
            self.world.as_deref(),
            self.line.as_ref(),
            self.handles.as_mut(),
        ) else {
            return (&self.sides[idx], None, None);
        };
        let tick = world.tick;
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
                world,
                line,
                handles,
                team.team(),
                &mut record.view,
                &mut self.projection,
                observe_castability.then_some(&mut self.raw_castability[idx]),
            );
            sync_player_connected(&self.seats, &mut record.view.players);
            if observe_castability {
                self.castability[idx].tick = self.raw_castability[idx].tick;
                self.castability[idx].team = self.raw_castability[idx].team;
                self.castability[idx].units.clear();
                self.castability[idx]
                    .units
                    .extend_from_slice(&self.raw_castability[idx].units);
                self.castability[idx].remap(|id| handles.name_of(team.team(), id));
                self.castability_ticks[idx] = Some(tick);
            }
            if need_side || replaced {
                side_events_into(
                    &self.events,
                    handles,
                    team.team(),
                    tick,
                    &mut self.side_events_scratch,
                    &mut record.events,
                );
                let seats = &self.seats;
                side_orders_into(
                    &self.recorded_slot_orders,
                    |slot| {
                        world
                            .seat(slot)
                            .map(|held| held.team)
                            .or_else(|| seats.iter().find(|s| s.slot == slot).map(|s| s.team))
                    },
                    (handles, team.team()),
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
        let (Some(world), Some(line), Some(handles)) = (
            self.world.as_deref(),
            self.line.as_ref(),
            self.handles.as_mut(),
        ) else {
            return (view, None);
        };
        if !prepare_recycled_view(&mut view) {
            view = WorldView::default();
        }
        write_side_view_into(
            world,
            line,
            handles,
            team.team(),
            &mut view,
            &mut self.projection,
            Some(&mut self.raw_castability[idx]),
        );
        sync_player_connected(&self.seats, &mut view.players);
        let workshop = (!self.raw_castability[idx].units.is_empty()).then(|| {
            let mut local = self.raw_castability[idx].clone();
            local.remap(|id| handles.name_of(team.team(), id));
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
        let (Some(world), Some(line), Some(handles)) = (
            self.world.as_deref(),
            self.line.as_ref(),
            self.handles.as_mut(),
        ) else {
            return (view, Vec::new());
        };
        write_side_view_into(
            world,
            line,
            handles,
            team,
            &mut view,
            &mut self.projection,
            None,
        );
        let mut events = Vec::new();
        if with_events {
            side_events_into(
                &self.events,
                handles,
                team,
                world.tick,
                &mut self.side_events_scratch,
                &mut events,
            );
        }
        (view, events)
    }

    /// Re-learn disguises and invalidate cached tick projections after external world mutation.
    pub(crate) fn invalidate_projections(&mut self) {
        if let (Some(world), Some(handles)) = (self.world.as_deref(), self.handles.as_mut()) {
            handles.learn_disguises(world);
        }
        self.spectator_tick = None;
        self.side_ticks = [None, None];
        self.castability_ticks = [None, None];
    }

    /// Test-only projection cache invalidation after `test_world_mut` edits.
    #[cfg(feature = "testing")]
    pub fn test_invalidate_projections(&mut self) {
        self.invalidate_projections();
    }

    /// Whether a cheat toggles persistent match-level or seat-level cheat state that would outlive
    /// a one-shot setup batch on a cheat-free match.
    pub(crate) const fn is_persistent_cheat_switch(cheat: dotaoss_proto::Cheat) -> bool {
        matches!(
            cheat,
            dotaoss_proto::Cheat::Wtf { .. }
                | dotaoss_proto::Cheat::AllVision { .. }
                | dotaoss_proto::Cheat::CreepSpawning { .. }
                | dotaoss_proto::Cheat::Invulnerable { .. }
                | dotaoss_proto::Cheat::DemoTowers { .. }
                | dotaoss_proto::Cheat::DemoCreeps { .. }
        )
    }

    /// Validates and applies a batch of privileged setup cheats atomically, then advances one
    /// trusted tick while preserving tick events for replay recording.
    pub(crate) fn apply_setup_cheats(
        &mut self,
        cheats: &[(SlotId, dotaoss_proto::Cheat)],
    ) -> Result<(), crate::local::SetupCheatError> {
        use crate::local::SetupCheatError;

        if self.is_over() {
            return Err(SetupCheatError::MatchOver);
        }
        let Some(world) = self.world.as_deref_mut() else {
            return Err(SetupCheatError::Paused);
        };
        if self.pause.is_active() || world.pause.is_some() {
            return Err(SetupCheatError::Paused);
        }
        let prev_cheats = world.cheats;
        if !prev_cheats
            && let Some((index, _)) = cheats
                .iter()
                .enumerate()
                .find(|&(_, &(_, cheat))| Self::is_persistent_cheat_switch(cheat))
        {
            return Err(SetupCheatError::Rejected {
                index,
                reason: RejectReason::NoCheats,
            });
        }
        match cheats {
            [] => {
                self.events.clear();
            }
            &[(slot, cheat)] => {
                let hero = world
                    .seats
                    .iter()
                    .find(|seat| seat.slot == slot)
                    .and_then(|seat| seat.unit);
                world.cheats = true;
                let check = world.check_cheat(slot, hero, &cheat);
                if let Err(reason) = check {
                    world.cheats = prev_cheats;
                    return Err(SetupCheatError::Rejected { index: 0, reason });
                }
                self.events.clear();
                world.cheat(slot, hero, cheat, &mut self.events);
                world.cheats = prev_cheats;
            }
            batch => {
                // Stage multi-cheat batches on a clone so any rejection leaves the live world
                // completely untouched while supporting sequential cheat dependencies.
                let mut staged = world.clone();
                let mut staged_events = Vec::new();
                staged.cheats = true;
                for (index, &(slot, cheat)) in batch.iter().enumerate() {
                    let hero = staged
                        .seats
                        .iter()
                        .find(|seat| seat.slot == slot)
                        .and_then(|seat| seat.unit);
                    if let Err(reason) = staged.check_cheat(slot, hero, &cheat) {
                        return Err(SetupCheatError::Rejected { index, reason });
                    }
                    staged.cheat(slot, hero, cheat, &mut staged_events);
                }
                staged.cheats = prev_cheats;
                *world = staged;
                self.events = staged_events;
            }
        }
        self.refused.clear();
        self.heard.clear();
        self.recorded_slot_orders.clear();
        self.host_tick = self.host_tick.saturating_add(1);
        if world.begin_commands(&mut self.events) {
            world.tick_world_into(&mut self.events);
        } else {
            self.events.append(&mut world.events);
        }
        self.invalidate_projections();
        Ok(())
    }

    /// Side-projected handle `team` knows authoritative `world_id` by, once told of it.
    pub(crate) fn handle_of_wire(&self, team: Team, world_id: EntityId) -> Option<EntityId> {
        self.handles.as_ref()?.name_of(team, world_id)
    }

    /// Authoritative wire [`EntityId`] named by `team`'s projected `handle`, while it still stands.
    pub(crate) fn wire_named(&self, team: Team, handle: EntityId) -> Option<EntityId> {
        let order = Order::Move {
            target: dotaoss_proto::NavTarget::None,
        };
        let side = Side::from_team(team)?;
        let named = self
            .handles
            .as_ref()?
            .heard(side, Some(handle), order)
            .unit();
        self.world
            .as_deref()?
            .of_wire(named?)
            .map(crate::game::wire_id)
    }

    /// Authoritative [`crate::game::Entity`] named by `team`'s projected `handle`, while it stands.
    #[cfg(any(
        test,
        feature = "testing",
        feature = "unstable",
        feature = "test-support"
    ))]
    pub fn entity_named(&self, team: Team, handle: EntityId) -> Option<crate::game::Entity> {
        let order = Order::Move {
            target: dotaoss_proto::NavTarget::None,
        };
        let side = Side::from_team(team)?;
        let named = self
            .handles
            .as_ref()?
            .heard(side, Some(handle), order)
            .unit();
        self.world.as_deref()?.of_wire(named?)
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn test_world(&self) -> &World {
        self.world.as_deref().expect("world spawned")
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn test_world_mut(&mut self) -> &mut World {
        self.world.as_deref_mut().expect("world spawned")
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn pooled_units(&self) -> usize {
        self.projection.pooled_units()
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn give_and_advance_for_test(&mut self, cmd: Command, seen: u32) {
        let world = self.world.as_deref_mut().expect("world spawned");
        let line = self.line.as_mut().expect("delay line initialized");
        let handles = self.handles.as_mut().expect("handles initialized");
        line.give(world, cmd, Some(seen))
            .expect("admitted test command");
        self.refused.clear();
        line.advance_into(
            world,
            &mut self.refused,
            &mut self.released,
            &mut self.recorded_slot_orders,
            &mut self.events,
        );
        self.host_tick = self.host_tick.saturating_add(1);
        handles.learn_disguises(world);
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
        let (Some(world), Some(handles)) = (self.world.as_deref(), self.handles.as_mut()) else {
            out.clear();
            return;
        };
        seat_orders_into(
            &self.recorded_slot_orders,
            seat,
            (handles, team.team()),
            world.tick,
            out,
        );
    }

    /// Current tick's authoritative gameplay sight.
    #[inline]
    pub fn sight(&self) -> Sight<'_> {
        Sight(self.world.as_deref())
    }

    /// Populate hero vision audit rows for the current tick.
    pub fn audit_hero_vision(&self, out: &mut Vec<HeroVisionAudit>) {
        if let Some(world) = self.world.as_deref() {
            world.audit_hero_vision(out);
        } else {
            out.clear();
        }
    }

    /// Lazy workshop castability snapshot for `team` on the current tick, if any unit has entries.
    pub fn castability(&mut self, team: Side) -> Option<&WorkshopCastabilityView> {
        self.project_side(team, true).1
    }

    /// Authoritative events emitted during the most recent [`Self::step`].
    #[inline]
    pub fn last_events(&self) -> &[Event] {
        &self.events
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn extra_ordinary_sights_for_test(&self) -> Vec<dotaoss_core::vision::ExtraSight> {
        self.world
            .as_deref()
            .map_or_else(Vec::new, World::extra_ordinary_sights_for_test)
    }
}

fn sync_player_connected(seats: &[SeatState], players: &mut [dotaoss_proto::PlayerView]) {
    for player in players {
        if let Some(seat) = seats.iter().find(|s| s.slot == player.slot) {
            player.connected = !seat.abandoned && !seat.disconnected;
        }
    }
}
